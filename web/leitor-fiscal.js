// Leitor fiscal no navegador do funcionário.
//
// Faz no aparelho, sem custo: QR Code e texto de PDF (Rust/WebAssembly),
// página de PDF em imagem (pdf.js) e OCR em português (tesseract.js, o
// Tesseract compilado para WebAssembly). Só a consulta à página oficial do
// QR Code passa pela função da Netlify, porque o navegador não pode chamar o
// site da SEFAZ diretamente.
//
// Valores em dinheiro andam sempre como texto decimal ("246.02"), nunca como
// número de ponto flutuante.

const BUCKET = "documentos-fiscais";
const EXT = { pdf: "pdf", png: "png", jpeg: "jpg", webp: "webp" };
const LADO_MAXIMO = 2200;
const MAX_PAGINAS_PDF = 3;

/** "1.234,56", "R$ 1234,56" ou "1234.56" → "1234.56" (texto), ou null. */
export function paraDecimal(texto) {
  if (texto == null) return null;
  let s = String(texto).replace(/R\$/gi, "").replace(/\s/g, "");
  if (!s) return null;
  if (s.includes(",")) s = s.replace(/\./g, "").replace(",", ".");
  if (!/^\d+(\.\d{1,2})?$/.test(s)) return null;
  const [int, frac = ""] = s.split(".");
  return `${BigInt(int).toString()}.${(frac + "00").slice(0, 2)}`;
}

/** "1234.5" → "1.234,50" (só texto, sem float). */
export function formatarBRL(decimal) {
  if (decimal == null || decimal === "") return "";
  const d = paraDecimal(String(decimal).replace(".", ",")) ?? paraDecimal(decimal);
  if (!d) return "";
  const [int, frac] = d.split(".");
  return `${int.replace(/\B(?=(\d{3})+(?!\d))/g, ".")},${frac}`;
}

/** "38.500" → "38,5" (quantidade, sem float). */
export function formatarQtd(decimal) {
  if (decimal == null || decimal === "") return "";
  let [int, frac = ""] = String(decimal).split(".");
  frac = frac.replace(/0+$/, "");
  return frac ? `${int},${frac}` : int;
}

// Cupom térmico fotografado: amplia até ~2000 px, passa para cinza e estica o
// contraste (2% nas pontas). O Tesseract lê muito melhor assim.
function prepararOcr(c, opcoes = {}) {
  const { escala = null, esticar = true } = opcoes;
  const k = escala ?? Math.min(3, Math.max(1, 2000 / c.width));
  const o = document.createElement("canvas");
  o.width = Math.round(c.width * k); o.height = Math.round(c.height * k);
  const x = o.getContext("2d", { willReadFrequently: true });
  x.imageSmoothingQuality = "high";
  x.drawImage(c, 0, 0, o.width, o.height);
  const img = x.getImageData(0, 0, o.width, o.height), d = img.data, h = new Uint32Array(256);
  for (let i = 0; i < d.length; i += 4) { const g = (d[i] * 299 + d[i + 1] * 587 + d[i + 2] * 114) / 1000 | 0; d[i] = g; h[g]++; }
  const corte = (d.length / 4) / 50; let lo = 0, hi = 255, a = 0;
  while (lo < 255 && a + h[lo] <= corte) a += h[lo++];
  a = 0; while (hi > 0 && a + h[hi] <= corte) a += h[hi--];
  if (!esticar) { lo = 0; hi = 255; }
  const esc = hi > lo ? 255 / (hi - lo) : 1;
  for (let i = 0; i < d.length; i += 4) { const v = Math.max(0, Math.min(255, (d[i] - lo) * esc)); d[i] = d[i + 1] = d[i + 2] = v; }
  x.putImageData(img, 0, 0);
  return o;
}

function canvasDe(largura, altura) {
  const c = document.createElement("canvas");
  const k = Math.min(1, LADO_MAXIMO / Math.max(largura, altura));
  c.width = Math.max(1, Math.round(largura * k));
  c.height = Math.max(1, Math.round(altura * k));
  return c;
}

// Leitor de QR mais forte (WeChat/OpenCV, ~2,5 MB), num Worker: só é baixado
// quando o leitor rápido não acha um QR de nota. Aguenta foto torta, borrada e amassada.
let _wechat = null, _wid = 0;
const _pend = new Map();
function qrForte(canvas) {
  try {
    if (!_wechat) {
      _wechat = new Worker(new URL("./vendor/qr-wechat/worker.js", import.meta.url), { type: "module" });
      _wechat.onmessage = (e) => { const p = _pend.get(e.data.id); if (p) { _pend.delete(e.data.id); p(e.data.textos || []); if (e.data.erro) console.warn("leitor de QR forte:", e.data.erro); } };
      _wechat.onerror = (e) => { console.warn("leitor de QR forte indisponível", e.message); _pend.forEach((p) => p([])); _pend.clear(); };
    }
    const img = canvas.getContext("2d", { willReadFrequently: true }).getImageData(0, 0, canvas.width, canvas.height);
    const id = ++_wid;
    return new Promise((ok) => {
      _pend.set(id, ok);
      setTimeout(() => { if (_pend.delete(id)) ok([]); }, 20000);
      _wechat.postMessage({ id, data: img.data, width: img.width, height: img.height }, [img.data.buffer]);
    });
  } catch (e) {
    console.warn("leitor de QR forte indisponível", e);
    return Promise.resolve([]);
  }
}
const ehQrFiscal = (c) => /[?&]p=|chNFe=|\d{44}/.test(c);
async function qrDoCanvas(wasm, canvas) {
  const ctx = canvas.getContext("2d", { willReadFrequently: true });
  const img = ctx.getImageData(0, 0, canvas.width, canvas.height);
  let r = [];
  try {
    r = JSON.parse(wasm.ler_qr_rgba(img.data, canvas.width, canvas.height));
  } catch {}
  return r.some(ehQrFiscal) ? r : r.concat(await qrForte(canvas));
}

/** Cria o leitor. `deps`: { supabase, wasm, Tesseract, pdfjsLib, urlFuncao }. */
export function criarLeitor(deps) {
  const { supabase, wasm, Tesseract, pdfjsLib, urlFuncao } = deps;
  let worker = null;

  async function ocr(canvas, progresso, opcoes) {
    if (!worker) {
      progresso("Preparando o OCR em português (só na primeira vez)…");
      worker = await Tesseract.createWorker("por");
      // psm 4: uma coluna de texto com linhas de tamanhos variados (cupom).
      await worker.setParameters({ tessedit_pageseg_mode: "4" });
    }
    const { data } = await worker.recognize(prepararOcr(canvas, opcoes));
    return { texto: data.text || "", confianca: Math.max(0, Math.min(100, Math.round(data.confidence || 0))) };
  }

  // Foto sem QR legível e chave mal lida: o OCR em outro tamanho, sem esticar o
  // contraste, às vezes acerta a linha da chave. Só a chave validada (dígito
  // verificador) é aproveitada; o resto do texto continua o da 1ª leitura.
  async function chaveEmOutraLeitura(canvas, entrada, progresso) {
    for (const opcoes of [{ escala: 1.25, esticar: false }, { escala: 1, esticar: false }, { escala: 1.5, esticar: true }]) {
      progresso("Procurando a chave de acesso em outra leitura…");
      const t = await ocr(canvas, progresso, opcoes);
      const teste = { ...entrada, textos: [...entrada.textos, { origem: "ocr", texto: t.texto, confianca: t.confianca, pagina: null }], consulta: null };
      const r = JSON.parse(wasm.consolidar(JSON.stringify(teste)));
      if (r.chave) return { origem: "ocr", texto: `Chave de acesso: ${r.chave.valor}`, confianca: t.confianca, pagina: null };
    }
    return null;
  }

  async function duplicidade(chave, sha256) {
    const { data, error } = await supabase.rpc("documento_ja_lancado", { p_chave: chave, p_sha256: sha256 });
    if (error) throw new Error("Não foi possível verificar se a nota já foi lançada: " + error.message);
    return data || { duplicado: false };
  }

  /** DANFE oficial: a função danfe-oficial imprime a página da SEFAZ em PDF. */
  async function danfeDaSefaz(url, chave) {
    const { data } = await supabase.auth.getSession();
    const resp = await fetch(urlFuncao.replace(/consulta-fiscal\/?$/, "danfe-oficial"), {
      method: "POST",
      headers: { "content-type": "application/json", authorization: `Bearer ${data?.session?.access_token}` },
      body: JSON.stringify({ url, chave }),
    });
    if (!resp.ok || !(resp.headers.get("content-type") || "").includes("pdf")) {
      const j = await resp.json().catch(() => ({}));
      throw new Error(j.erro || `HTTP ${resp.status}`);
    }
    return await resp.blob();
  }

  async function consultarOficial(url, chave) {
    try {
      const { data } = await supabase.auth.getSession();
      const token = data?.session?.access_token;
      const resp = await fetch(urlFuncao, {
        method: "POST",
        headers: { "content-type": "application/json", authorization: `Bearer ${token}` },
        body: JSON.stringify({ url, chave }),
      });
      const j = await resp.json().catch(() => ({}));
      if (!resp.ok) return { consulta: { resultado: "indisponivel", detalhe: j.erro || `HTTP ${resp.status}` }, confirmacao: null };
      return { consulta: j.consulta, confirmacao: j.confirmacao || null };
    } catch {
      return { consulta: { resultado: "indisponivel", detalhe: "sem conexão com a função de consulta" }, confirmacao: null };
    }
  }

  /** Lê um arquivo e devolve { resultado, arquivo, confirmacao }. */
  async function analisar(file, progresso = () => {}) {
    const bytes = new Uint8Array(await file.arrayBuffer());
    let info;
    try {
      info = JSON.parse(wasm.detectar_formato(bytes));
    } catch (e) {
      throw new Error(String(e?.message || e));
    }
    const { data: u } = await supabase.auth.getUser();
    if (!u?.user) throw new Error("Faça login para anexar notas.");
    const caminho = `${u.user.id}/${info.sha256}.${EXT[info.formato]}`;

    // 1. Guarda o original exatamente como veio (o bucket não deixa alterar nem apagar).
    progresso("Guardando o arquivo original…");
    const dupArquivo = await duplicidade(null, info.sha256);
    if (!dupArquivo.duplicado) {
      const up = await supabase.storage.from(BUCKET).upload(caminho, file, { contentType: info.mime, upsert: false });
      if (up.error && !/exist|duplicate/i.test(up.error.message)) throw new Error("Não consegui guardar o arquivo: " + up.error.message);
    }

    // 2. Texto, QR Code e OCR.
    const textos = [];
    const qrs = new Set();
    let canvasImagem = null;
    if (info.formato === "pdf") {
      progresso("Lendo o texto do PDF…");
      const tp = JSON.parse(wasm.texto_pdf(bytes));
      for (const p of tp.paginas.filter((p) => p.texto_util)) textos.push({ origem: "texto_nativo", texto: p.texto, confianca: 100, pagina: p.numero });
      const precisaOcr = tp.paginas.every((p) => !p.texto_util);
      const doc = await pdfjsLib.getDocument({ data: bytes.slice() }).promise;
      for (let n = 1; n <= Math.min(doc.numPages, MAX_PAGINAS_PDF); n++) {
        progresso(`Procurando QR Code na página ${n}…`);
        const page = await doc.getPage(n);
        const v1 = page.getViewport({ scale: 1 });
        const vp = page.getViewport({ scale: Math.min(3, 2000 / Math.max(v1.width, v1.height)) });
        const c = canvasDe(vp.width, vp.height);
        const ctx = c.getContext("2d", { willReadFrequently: true });
        ctx.fillStyle = "#fff";
        ctx.fillRect(0, 0, c.width, c.height);
        await page.render({ canvasContext: ctx, viewport: page.getViewport({ scale: vp.scale * (c.width / vp.width) }) }).promise;
        (await qrDoCanvas(wasm, c)).forEach((q) => qrs.add(q));
        if (precisaOcr) {
          progresso(`Reconhecendo o texto da página ${n} (OCR)…`);
          const t = await ocr(c, progresso);
          textos.push({ origem: "ocr", texto: t.texto, confianca: t.confianca, pagina: n });
        }
      }
    } else {
      progresso("Abrindo a imagem…");
      const bmp = await createImageBitmap(file);
      const c = canvasDe(bmp.width, bmp.height);
      c.getContext("2d", { willReadFrequently: true }).drawImage(bmp, 0, 0, c.width, c.height);
      progresso("Procurando QR Code…");
      (await qrDoCanvas(wasm, c)).forEach((q) => qrs.add(q));
      progresso("Reconhecendo o texto (OCR)…");
      const t = await ocr(c, progresso);
      textos.push({ origem: "ocr", texto: t.texto, confianca: t.confianca, pagina: null });
      canvasImagem = c;
    }

    const entrada = {
      arquivo: { nome: file.name, formato: info.formato, tamanho: info.tamanho, sha256: info.sha256 },
      textos,
      qr_conteudos: [...qrs],
      consulta: null,
      duplicado: false,
      duplicado_detalhe: null,
    };
    let r = JSON.parse(wasm.consolidar(JSON.stringify(entrada)));
    if (!r.chave && canvasImagem) {
      const k = await chaveEmOutraLeitura(canvasImagem, entrada, progresso);
      if (k) {
        textos.push(k);
        r = JSON.parse(wasm.consolidar(JSON.stringify(entrada)));
      }
    }

    // 3. Duplicidade pela chave de acesso.
    const dup = await duplicidade(r.chave?.valor ?? null, info.sha256);
    entrada.duplicado = !!dup.duplicado;
    entrada.duplicado_detalhe = dup.detalhe ?? null;

    // 4. Consulta oficial (só URL de domínio fiscal; CAPTCHA não é contornado).
    let confirmacao = null;
    if (!entrada.duplicado && r.url_consulta && wasm.url_autorizada(r.url_consulta)) {
      progresso("Consultando a página oficial…");
      const c = await consultarOficial(r.url_consulta, r.chave?.valor ?? null);
      entrada.consulta = c.consulta;
      confirmacao = c.confirmacao;
    }
    r = JSON.parse(wasm.consolidar(JSON.stringify(entrada)));
    if (r.status !== "confirmado_sefaz") confirmacao = null;

    // 5. Nota confirmada: DANFE oficial (o "Imprimir" da página da SEFAZ), guardado ao lado do original.
    let danfe = null, danfeErro = null;
    if (r.consulta?.resultado === "encontrado") {
      progresso("Gerando o DANFE oficial na SEFAZ…");
      try {
        const blob = await danfeDaSefaz(r.oficial?.url || r.url_consulta, r.chave?.valor ?? null);
        const caminhoPdf = `${u.user.id}/danfe/${info.sha256}.pdf`;
        const up = await supabase.storage.from(BUCKET).upload(caminhoPdf, blob, { contentType: "application/pdf", upsert: false });
        if (up.error && !/exist|duplicate/i.test(up.error.message)) throw new Error("não consegui guardar o DANFE: " + up.error.message);
        danfe = { caminho: caminhoPdf, nome: `DANFE-${r.chave?.valor || info.sha256}.pdf`, blob };
      } catch (e) {
        danfeErro = e?.message || String(e);
      }
    }
    progresso("");
    return { resultado: r, arquivo: { ...info, nome: file.name, caminho }, confirmacao, danfe, danfeErro };
  }

  /**
   * DANFE oficial: PDF salvo pelo "Imprimir" da página da SEFAZ. Confere chave
   * e valor com a nota confirmada e guarda ao lado do original.
   */
  async function anexarDanfeOficial(analise, file) {
    const { conferirDanfeOficial } = await import("./danfe-oficial.js");
    const bytes = new Uint8Array(await file.arrayBuffer());
    const c = conferirDanfeOficial(wasm, bytes, analise.resultado);
    if (!c.ok) throw new Error(c.motivo);
    const { data: u } = await supabase.auth.getUser();
    if (!u?.user) throw new Error("Faça login para anexar o DANFE.");
    const caminhoPdf = `${u.user.id}/danfe/${analise.arquivo.sha256}.pdf`;
    const up = await supabase.storage.from(BUCKET).upload(caminhoPdf, file, { contentType: "application/pdf", upsert: false });
    if (up.error && !/exist|duplicate/i.test(up.error.message)) throw new Error("Não consegui guardar o DANFE: " + up.error.message);
    analise.danfe = { caminho: caminhoPdf, nome: file.name };
    return analise.danfe;
  }

  /** Link temporário para abrir o original guardado. */
  async function linkOriginal(caminho) {
    const { data } = await supabase.storage.from(BUCKET).createSignedUrl(caminho, 600);
    return data?.signedUrl || null;
  }

  /**
   * Grava documento, itens e lançamento. `campos` vem do formulário:
   * { descricao, categoria, fornecedor, cnpj, data, valor, desconto, forma_pagamento, pago_com_dinheiro_proprio, viagem_id, observacao }
   */
  async function salvar(analise, campos) {
    const r = analise.resultado;
    if (r.bloqueado) throw new Error("Esta nota já foi lançada e não pode ser lançada de novo.");
    const valor = paraDecimal(campos.valor);
    if (!valor || valor === "0.00") throw new Error("Informe o valor da nota.");
    if (!campos.data) throw new Error("Informe a data da nota.");
    let status = r.status;
    let confirmacao = analise.confirmacao;
    // Se o funcionário mudou o valor confirmado, deixa de ser "confirmado".
    if (confirmacao && confirmacao.valor_total !== valor) {
      status = "revisao_manual";
      confirmacao = null;
    }
    const d = r.dados;
    const doc = {
      arquivo_caminho: analise.arquivo.caminho,
      arquivo_nome: analise.arquivo.nome,
      arquivo_mime: analise.arquivo.mime,
      arquivo_tamanho: analise.arquivo.tamanho,
      arquivo_sha256: analise.arquivo.sha256,
      danfe_caminho: analise.danfe?.caminho ?? null,
      tipo: r.tipo,
      leiaute: r.leiaute,
      chave_acesso: r.chave?.valor ?? null,
      status,
      cnpj_emitente: campos.cnpj ? String(campos.cnpj).replace(/[^0-9A-Za-z]/g, "").toUpperCase() : null,
      fornecedor: campos.fornecedor || null,
      numero: d.numero?.valor ?? null,
      serie: d.serie?.valor ?? null,
      data_emissao: d.data_emissao?.valor ?? campos.data,
      valor_total: valor,
      desconto: paraDecimal(campos.desconto),
      forma_pagamento: campos.forma_pagamento || null,
      situacao_oficial: confirmacao ? confirmacao.situacao || null : null,
      url_consulta: r.url_consulta,
      confirmacao,
      resultado: r,
    };
    const ins = await supabase.from("documentos_fiscais").insert(doc).select("id").single();
    if (ins.error) {
      if (ins.error.code === "23505") throw new Error("Esta nota já foi lançada (mesma chave de acesso ou mesmo arquivo).");
      throw new Error("Não consegui salvar o documento: " + ins.error.message);
    }
    const id = ins.data.id;
    if (d.itens?.length) {
      const itens = d.itens.map((it, i) => ({
        documento_id: id,
        ordem: i + 1,
        descricao: it.descricao,
        codigo: it.codigo,
        quantidade: it.quantidade,
        unidade: it.unidade,
        valor_unitario: it.valor_unitario,
        valor_total: it.valor_total,
      }));
      const e = await supabase.from("documento_itens").insert(itens);
      if (e.error) console.warn("itens não gravados:", e.error.message);
    }
    const lanc = await supabase
      .from("lancamentos_financeiros")
      .insert({
        documento_id: id,
        viagem_id: campos.viagem_id || null,
        descricao: campos.descricao,
        categoria: campos.categoria,
        fornecedor: campos.fornecedor || null,
        cnpj: doc.cnpj_emitente,
        data: campos.data,
        valor,
        desconto: paraDecimal(campos.desconto),
        forma_pagamento: campos.forma_pagamento || null,
        pago_com_dinheiro_proprio: !!campos.pago_com_dinheiro_proprio,
        status_documento: status,
        observacao: campos.observacao || null,
      })
      .select("id")
      .single();
    if (lanc.error) throw new Error("Documento salvo, mas o lançamento falhou: " + lanc.error.message);
    return { documento_id: id, lancamento_id: lanc.data.id, status };
  }

  return { analisar, salvar, linkOriginal, anexarDanfeOficial };
}
