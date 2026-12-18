import init, { detectar_formato, texto_pdf, ler_qr_rgba, consolidar, url_autorizada, validar_chave, ler_qr_quadro } from "./pkg/fiscal_wasm.js";
await init();
const W = { detectar_formato, texto_pdf, ler_qr_rgba, consolidar, url_autorizada, validar_chave, ler_qr_quadro };
// Demonstração local do leitor fiscal: tudo roda neste computador.
// Não usa Supabase nem consulta a SEFAZ; a duplicidade é controlada no próprio navegador.
const $ = (s) => document.querySelector(s);
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);
const LADO = 2200;
const FORMAS = { dinheiro: "Dinheiro", cartao_credito: "Cartão de crédito", cartao_debito: "Cartão de débito", pix: "PIX", vale_refeicao: "Vale-refeição", vale_alimentacao: "Vale-alimentação", transferencia: "Transferência", boleto: "Boleto", outros: "Outros" };
const CATEGORIAS = ["Alimentação", "Hospedagem", "Combustível", "Pedágio", "Estacionamento", "Táxi / app", "Material de escritório", "Outros"];
const TIPOS_LEIAUTE = { danfe_nfe: "DANFE (NF-e)", danfe_nfce: "DANFE NFC-e (cupom)", danfe_nfce_contingencia: "DANFE NFC-e em contingência", danfse_nacional: "DANFSe nacional", nfse_municipal: "NFS-e municipal", pagina_consulta_oficial: "Página de consulta oficial", nao_fiscal: "Recibo não fiscal", desconhecido: "Não identificado" };
const ORIGEM = { texto_nativo: "texto do PDF", ocr: "OCR", qr_code: "QR Code", chave_acesso: "chave de acesso", oficial: "página oficial", usuario: "digitado" };

function paraDecimal(t) {
  if (t == null) return null;
  let s = String(t).replace(/R\$/gi, "").replace(/\s/g, "");
  if (!s) return null;
  if (s.includes(",")) s = s.replace(/\./g, "").replace(",", ".");
  if (!/^\d+(\.\d{1,2})?$/.test(s)) return null;
  const [i, f = ""] = s.split(".");
  return `${BigInt(i).toString()}.${(f + "00").slice(0, 2)}`;
}
function brl(d) {
  if (d == null || d === "") return "";
  const x = paraDecimal(String(d).replace(".", ","));
  if (!x) return "";
  const [i, f] = x.split(".");
  return `${i.replace(/\B(?=(\d{3})+(?!\d))/g, ".")},${f}`;
}
function qtd(d) {
  if (d == null || d === "") return "";
  let [i, f = ""] = String(d).split(".");
  f = f.replace(/0+$/, "");
  return f ? `${i},${f}` : i;
}

const store = {
  ler() { try { return JSON.parse(localStorage.getItem("leitor-fiscal-demo") || "[]"); } catch { return this.mem || []; } },
  gravar(l) { this.mem = l; try { localStorage.setItem("leitor-fiscal-demo", JSON.stringify(l)); } catch {} },
};
function duplicado(chave, sha) {
  const l = store.ler();
  const x = l.find((i) => (chave && i.chave === chave) || i.sha256 === sha);
  if (!x) return null;
  return x.chave === chave && chave ? `Esta nota (mesma chave de acesso) já foi lançada em ${x.quando}.` : `Este mesmo arquivo já foi lançado em ${x.quando}.`;
}

function canvasDe(w, h) {
  const c = document.createElement("canvas");
  const k = Math.min(1, LADO / Math.max(w, h));
  c.width = Math.max(1, Math.round(w * k));
  c.height = Math.max(1, Math.round(h * k));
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
async function qrDe(c) {
  const img = c.getContext("2d", { willReadFrequently: true }).getImageData(0, 0, c.width, c.height);
  let r = [];
  try { r = JSON.parse(W.ler_qr_rgba(img.data, c.width, c.height)); } catch {}
  return r.some(ehQrFiscal) ? r : r.concat(await qrForte(c));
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
let worker = null;
async function ocr(c, prog, opcoes) {
  if (!worker) { prog("Preparando o OCR em português (só na primeira vez, baixa uns 15 MB)…"); worker = await Tesseract.createWorker("por"); await worker.setParameters({ tessedit_pageseg_mode: "4" }); }
  const alvo = prepararOcr(c, opcoes);
  const { data } = await worker.recognize(alvo);
  return { texto: data.text || "", confianca: Math.max(0, Math.min(100, Math.round(data.confidence || 0))) };
}

// Consulta pela função da Netlify publicada junto com esta página. Aberta
// direto do computador (file://) ou sem a função, a consulta fica indisponível.
let ultimaConsultaEm = null;
async function consultar(url, chave) {
  ultimaConsultaEm = new Date();
  if (location.protocol === "file:") return { resultado: "indisponivel", detalhe: "página aberta direto do computador; publique na Netlify com a função consulta-fiscal" };
  try {
    const resp = await fetch("/.netlify/functions/consulta-fiscal", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ url, chave }) });
    if (resp.status === 404) return { resultado: "indisponivel", detalhe: "a função consulta-fiscal ainda não foi publicada neste site" };
    const j = await resp.json().catch(() => ({}));
    if (!resp.ok) return { resultado: "indisponivel", detalhe: j.erro || `HTTP ${resp.status}` };
    return j.consulta || { resultado: "indisponivel", detalhe: "resposta inesperada da função" };
  } catch {
    return { resultado: "indisponivel", detalhe: "sem conexão com a função de consulta" };
  }
}

async function analisar(file, prog, qrsExtra = []) {
  const bytes = new Uint8Array(await file.arrayBuffer());
  const info = JSON.parse(W.detectar_formato(bytes));
  const textos = [], qrs = new Set(qrsExtra);
  let canvasImagem = null;
  let previa = null;
  if (info.formato === "pdf") {
    prog("Lendo o texto do PDF…");
    const tp = JSON.parse(W.texto_pdf(bytes));
    tp.paginas.filter((p) => p.texto_util).forEach((p) => textos.push({ origem: "texto_nativo", texto: p.texto, confianca: 100, pagina: p.numero }));
    const precisaOcr = tp.paginas.every((p) => !p.texto_util);
    const doc = await pdfjsLib.getDocument({ data: bytes.slice() }).promise;
    for (let n = 1; n <= Math.min(doc.numPages, 3); n++) {
      prog(`Procurando QR Code na página ${n}…`);
      const page = await doc.getPage(n);
      const v1 = page.getViewport({ scale: 1 });
      const esc1 = Math.min(3, 2000 / Math.max(v1.width, v1.height));
      const vp = page.getViewport({ scale: esc1 });
      const c = canvasDe(vp.width, vp.height);
      const ctx = c.getContext("2d", { willReadFrequently: true });
      ctx.fillStyle = "#fff"; ctx.fillRect(0, 0, c.width, c.height);
      await page.render({ canvasContext: ctx, viewport: page.getViewport({ scale: esc1 * (c.width / vp.width) }) }).promise;
      if (n === 1) previa = c.toDataURL("image/jpeg", 0.8);
      (await qrDe(c)).forEach((q) => qrs.add(q));
      if (precisaOcr) { prog(`Reconhecendo o texto da página ${n} (OCR)…`); const t = await ocr(c, prog); textos.push({ origem: "ocr", texto: t.texto, confianca: t.confianca, pagina: n }); }
    }
  } else {
    prog("Abrindo a imagem…");
    const bmp = await createImageBitmap(file);
    const c = canvasDe(bmp.width, bmp.height);
    c.getContext("2d", { willReadFrequently: true }).drawImage(bmp, 0, 0, c.width, c.height);
    previa = c.toDataURL("image/jpeg", 0.8);
    prog("Procurando QR Code…");
    (await qrDe(c)).forEach((q) => qrs.add(q));
    prog("Reconhecendo o texto (OCR)…");
    const t = await ocr(c, prog);
    textos.push({ origem: "ocr", texto: t.texto, confianca: t.confianca, pagina: null });
    canvasImagem = c;
  }
  const entrada = { arquivo: { nome: file.name, formato: info.formato, tamanho: info.tamanho, sha256: info.sha256 }, textos, qr_conteudos: [...qrs], duplicado: false, duplicado_detalhe: null,
    consulta: null };
  let r = JSON.parse(W.consolidar(JSON.stringify(entrada)));
  if (!r.chave && canvasImagem) {
    // Foto sem QR legível: o OCR em outro tamanho às vezes acerta a linha da chave.
    // Só a chave validada é aproveitada; o resto do texto fica o da 1ª leitura.
    for (const opcoes of [{ escala: 1.25, esticar: false }, { escala: 1, esticar: false }, { escala: 1.5, esticar: true }]) {
      prog("Procurando a chave de acesso em outra leitura…");
      const t = await ocr(canvasImagem, prog, opcoes);
      const rr = JSON.parse(W.consolidar(JSON.stringify({ ...entrada, textos: [...textos, { origem: "ocr", texto: t.texto, confianca: t.confianca, pagina: null }] })));
      if (rr.chave) { textos.push({ origem: "ocr", texto: `Chave de acesso: ${rr.chave.valor}`, confianca: t.confianca, pagina: null }); r = JSON.parse(W.consolidar(JSON.stringify(entrada))); break; }
    }
  }
  const dup = duplicado(r.chave?.valor, info.sha256);
  entrada.duplicado = !!dup; entrada.duplicado_detalhe = dup;
  if (r.url_consulta && !dup) {
    prog("Consultando a página oficial…");
    entrada.consulta = await consultar(r.url_consulta, r.chave?.valor ?? null);
  }
  r = JSON.parse(W.consolidar(JSON.stringify(entrada)));
  return { r, info, previa, textos, entrada, consultadoEm: ultimaConsultaEm, nomeArquivo: file.name };
}

let atual = null;
function mostrar(a, file) {
  const r = a.r, l = r.lancamento, d = r.dados;
  $("#status").className = `status s-${r.status}`;
  $("#status").innerHTML = `<div class="st-top"><b>${esc(r.status_descricao)}</b><span class="pill">${esc(r.tipo || "tipo não identificado")}</span><span class="pill">${esc(TIPOS_LEIAUTE[r.leiaute] || r.leiaute)}</span></div>
    <ul>${r.motivos.map((m) => `<li>${esc(m)}</li>`).join("")}</ul>`;
  const ch = r.chave;
  $("#chave").innerHTML = ch
    ? `<div><span class="lab">Chave de acesso (válida)</span><b class="mono">${esc(ch.valor.replace(/(.{4})/g, "$1 ").trim())}</b></div>
       <div class="kv"><span>UF ${esc(ch.campos.uf || "—")}</span><span>Modelo ${esc(ch.campos.modelo || "NFS-e")}</span><span>Série ${esc(ch.campos.serie ?? "—")}</span><span>Nº ${esc(ch.campos.numero)}</span><span>${esc(String(ch.campos.mes).padStart(2, "0"))}/${esc(ch.campos.ano)}</span></div>`
    : `<div><span class="lab">Chave de acesso</span><b>não encontrada na foto</b></div>
       <div class="digitar"><input id="f_chave" inputmode="numeric" autocomplete="off" placeholder="Digite os 44 números da chave ou cole o link do QR Code"><button type="button" id="usarChave">Usar chave</button></div>
       <div class="small muted" id="chaveMsg"></div>`;
  if (!ch) {
    $("#usarChave").onclick = async () => {
      const bruto = $("#f_chave").value.trim();
      if (/^https?:\/\//i.test(bruto)) {
        // Link do QR Code (ex.: copiado da câmera do celular).
        a.entrada.qr_conteudos = [...new Set([...a.entrada.qr_conteudos, bruto])];
        let r2 = JSON.parse(W.consolidar(JSON.stringify(a.entrada)));
        if (!r2.url_consulta) { $("#chaveMsg").textContent = "Esse link não é de uma SEFAZ oficial."; return; }
        const dup = duplicado(r2.chave?.valor, a.info.sha256);
        a.entrada.duplicado = !!dup; a.entrada.duplicado_detalhe = dup;
        if (!dup) { $("#chaveMsg").textContent = "Consultando a página oficial…"; a.entrada.consulta = await consultar(r2.url_consulta, r2.chave?.valor ?? null); a.consultadoEm = ultimaConsultaEm; }
        a.r = JSON.parse(W.consolidar(JSON.stringify(a.entrada)));
        mostrar(a, file);
        return;
      }
      const v = bruto.replace(/\D/g, "");
      try { W.validar_chave(v); } catch (e) {
        $("#chaveMsg").textContent = v.length !== 44 ? `A chave tem 44 números; você digitou ${v.length}.` : "Essa chave não confere (dígito verificador). Revise os números.";
        return;
      }
      const dup = duplicado(v, a.info.sha256);
      a.entrada.textos = a.entrada.textos.filter((t) => t.origem !== "usuario").concat({ origem: "usuario", texto: `Chave de acesso: ${v}`, confianca: 100, pagina: null });
      a.entrada.duplicado = !!dup; a.entrada.duplicado_detalhe = dup;
      a.r = JSON.parse(W.consolidar(JSON.stringify(a.entrada)));
      mostrar(a, file);
    };
  }
  $("#qr").innerHTML = r.qr_codes.length
    ? `<span class="lab">QR Code lido</span><span class="mono small">${esc(r.qr_codes[0].conteudo.slice(0, 90))}${r.qr_codes[0].conteudo.length > 90 ? "…" : ""}</span>${r.url_consulta ? `<span class="small ok">Endereço oficial autorizado: ${esc(new URL(r.url_consulta).host)}</span>` : ""}`
    : `<span class="lab">QR Code</span><span class="small muted">não encontrado na imagem</span>`;
  $("#prev").src = a.previa || "";
  const campo = (c) => (c ? ` <span class="orig">${esc(ORIGEM[c.origem] || c.origem)} · ${c.confianca}%</span>` : "");
  $("#f_desc").value = l.descricao || "";
  $("#f_forn").value = l.fornecedor || ""; $("#o_forn").innerHTML = campo(d.fornecedor);
  $("#f_cnpj").value = l.cnpj || ""; $("#o_cnpj").innerHTML = campo(d.cnpj);
  $("#f_data").value = l.data || ""; $("#o_data").innerHTML = campo(d.data_emissao);
  $("#f_valor").value = brl(l.valor); $("#o_valor").innerHTML = campo(d.valor_total);
  $("#f_descv").value = l.desconto && !/^0(\.0+)?$/.test(l.desconto) ? brl(l.desconto) : "";
  $("#f_pag").value = l.forma_pagamento || "";
  $("#f_cat").value = CATEGORIAS.includes(l.categoria) ? l.categoria : "Outros";
  $("#salvar").disabled = r.bloqueado;
  $("#salvar").textContent = r.bloqueado ? "Bloqueado: nota já lançada" : "Lançar despesa (demonstração)";
  $("#itens").innerHTML = d.itens.length
    ? `<table><thead><tr><th>Item</th><th class="r">Qtd</th><th class="r">Unitário</th><th class="r">Total</th></tr></thead><tbody>${d.itens.map((i) => `<tr><td>${esc(i.descricao)}</td><td class="r">${esc(qtd(i.quantidade))} ${esc(i.unidade || "")}</td><td class="r">${esc(brl(i.valor_unitario))}</td><td class="r">${esc(brl(i.valor_total))}</td></tr>`).join("")}</tbody></table>`
    : `<p class="muted small">Nenhum item identificado.</p>`;
  $("#avisos").innerHTML = r.avisos.length ? r.avisos.map((x) => `<div>• ${esc(x)}</div>`).join("") : "";
  $("#texto").textContent = a.textos.map((t) => `[${ORIGEM[t.origem]}${t.origem === "ocr" ? " " + t.confianca + "%" : ""}]\n${t.texto}`).join("\n\n");
  $("#json").textContent = JSON.stringify(r, null, 2);
  prepararPdf(a);
  $("#res").hidden = false;
  $("#res").scrollIntoView({ behavior: "smooth", block: "start" });
}

// DANFE oficial: a função danfe-oficial abre a página da SEFAZ e gera o PDF
// pelo "Imprimir" dela. Se não der, o quadro manual aparece como alternativa.
let danfeAtual = null;
async function baixarDanfeOficial(url, chave) {
  if (location.protocol === "file:") throw new Error("página aberta direto do computador");
  const resp = await fetch("/.netlify/functions/danfe-oficial", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ url, chave }) });
  if (resp.status === 404) throw new Error("a função danfe-oficial ainda não foi publicada");
  if (!resp.ok || !(resp.headers.get("content-type") || "").includes("pdf")) {
    const j = await resp.json().catch(() => ({}));
    throw new Error(j.erro || `HTTP ${resp.status}`);
  }
  return await resp.blob();
}
function botaoDanfe(blob, nome) {
  if (danfeAtual?.url) URL.revokeObjectURL(danfeAtual.url);
  danfeAtual = { blob, nome, url: URL.createObjectURL(blob) };
  const b = $("#pdf");
  b.hidden = false; b.disabled = false; b.textContent = "📄 Baixar DANFE oficial (SEFAZ)";
  b.onclick = () => { const l = Object.assign(document.createElement("a"), { href: danfeAtual.url, download: danfeAtual.nome }); document.body.appendChild(l); l.click(); l.remove(); };
}
async function prepararPdf(a) {
  const box = $("#danfeBox"), b = $("#pdf");
  box.hidden = true; b.hidden = true;
  const url = a.r.consulta?.resultado === "encontrado" ? a.r.oficial?.url || a.r.url_consulta : null;
  if (!url) return;
  if (a.danfe) return botaoDanfe(a.danfe, `DANFE-${a.r.chave?.valor || "nota"}.pdf`);
  b.hidden = false; b.disabled = true; b.textContent = "Gerando o DANFE oficial na SEFAZ…";
  try {
    const blob = await baixarDanfeOficial(url, a.r.chave?.valor ?? null);
    a.danfe = blob;
    botaoDanfe(blob, `DANFE-${a.r.chave?.valor || "nota"}.pdf`);
  } catch (e) {
    b.hidden = true;
    mostrarDanfeManual(a, url, "Não consegui gerar o DANFE sozinho (" + (e?.message || e) + "). Faça pelo site da SEFAZ:");
  }
}
function mostrarDanfeManual(a, url, aviso) {
  $("#danfeBox").hidden = false;
  $("#danfeAviso").textContent = aviso;
  $("#danfeAbrir").href = url;
  $("#danfeMsg").textContent = "";
  $("#danfeArquivo").value = "";
  $("#danfeArquivo").onchange = async (e) => {
    const f = e.target.files[0];
    if (!f) return;
    const { conferirDanfeOficial } = await import("./danfe-oficial.js");
    const c = conferirDanfeOficial(W, new Uint8Array(await f.arrayBuffer()), a.r);
    if (!c.ok) { $("#danfeMsg").textContent = "Não aceito: " + c.motivo + "."; e.target.value = ""; return; }
    a.danfe = f;
    $("#danfeMsg").textContent = `DANFE oficial anexado ✓ (${f.name}). Chave e valor conferem com a nota.`;
  };
}

function lista() {
  const l = store.ler();
  $("#lanc").innerHTML = l.length
    ? `<table><thead><tr><th>Quando</th><th>Fornecedor</th><th>Documento</th><th class="r">Valor</th><th>Status</th></tr></thead><tbody>${l.map((x) => `<tr><td>${esc(x.quando)}</td><td>${esc(x.fornecedor)}</td><td>${esc(x.tipo || "")} ${x.chave ? "· chave …" + esc(x.chave.slice(-8)) : ""}</td><td class="r">R$ ${esc(brl(x.valor))}</td><td><span class="pill s-${esc(x.status)}">${esc(x.status_descricao)}</span></td></tr>`).join("")}</tbody></table>`
    : `<p class="muted small">Nada lançado ainda.</p>`;
}

async function ler(file, qrsExtra = []) {
  $("#res").hidden = true; $("#msg").textContent = "";
  try { atual = await analisar(file, (t) => ($("#prog").textContent = t), qrsExtra); mostrar(atual, file); $("#prog").textContent = ""; }
  catch (e) { $("#prog").textContent = "Não consegui ler: " + (e?.message || e); }
  finally { $("#arquivo").value = ""; }
}

// Leitura ao vivo pela câmera, como a câmera do celular: vários quadros por
// segundo, cada um com uma variação de imagem diferente. Achado o QR Code, a
// pessoa fotografa o cupom inteiro; essa foto é o documento original anexado.
const camera = { stream: null, qr: null, rodando: false, variante: 0 };
async function abrirCamera() {
  if (!navigator.mediaDevices?.getUserMedia) { $("#prog").textContent = "Este navegador não dá acesso à câmera. Use Escolher arquivo."; return; }
  try {
    camera.stream = await navigator.mediaDevices.getUserMedia({ video: { facingMode: { ideal: "environment" }, width: { ideal: 1920 }, height: { ideal: 1080 } }, audio: false });
  } catch (e) {
    $("#prog").textContent = e?.name === "NotAllowedError" ? "A câmera foi bloqueada. Libere o acesso à câmera para este site nas configurações do navegador." : "Não consegui abrir a câmera: " + (e?.message || e);
    return;
  }
  camera.qr = null; camera.rodando = true;
  const v = $("#video"); v.srcObject = camera.stream; await v.play().catch(() => {});
  $("#camera").hidden = false; $("#mira").classList.remove("ok");
  $("#camMsg").textContent = "Aponte para o QR Code da nota";
  const c = document.createElement("canvas"), x = c.getContext("2d", { willReadFrequently: true });
  const passo = async () => {
    if (!camera.rodando) return;
    if (!camera.qr && v.videoWidth) {
      // Área central (onde fica a mira), no máximo 900 px.
      const lado = Math.min(v.videoWidth, v.videoHeight) * 0.85;
      const k = Math.min(1, 900 / lado);
      c.width = c.height = Math.round(lado * k);
      x.drawImage(v, (v.videoWidth - lado) / 2, (v.videoHeight - lado) / 2 - v.videoHeight * 0.08, lado, lado, 0, 0, c.width, c.height);
      const img = x.getImageData(0, 0, c.width, c.height);
      let achados = [];
      try { achados = JSON.parse(W.ler_qr_quadro(img.data, c.width, c.height, camera.variante++)); } catch {}
      if (!achados.some(ehQrFiscal) && camera.variante % 3 === 0) achados = achados.concat(await qrForte(c));
      if (!camera.rodando) return;
      const fiscal = achados.find(ehQrFiscal);
      if (fiscal) {
        camera.qr = fiscal;
        navigator.vibrate?.(80);
        $("#mira").classList.add("ok");
        $("#camMsg").textContent = "QR Code lido ✓ Agora enquadre o cupom inteiro e toque em Fotografar.";
      } else if (achados.length) {
        $("#camMsg").textContent = "Esse QR Code não é de nota fiscal. Aponte para o QR da nota.";
      }
    }
    setTimeout(passo, 120);
  };
  passo();
}
function fecharCamera() {
  camera.rodando = false;
  camera.stream?.getTracks().forEach((t) => t.stop());
  camera.stream = null;
  $("#camera").hidden = true;
}
async function fotografar() {
  const v = $("#video");
  if (!v.videoWidth) return;
  const c = document.createElement("canvas");
  c.width = v.videoWidth; c.height = v.videoHeight;
  c.getContext("2d").drawImage(v, 0, 0);
  const qr = camera.qr;
  fecharCamera();
  const blob = await new Promise((ok) => c.toBlob(ok, "image/jpeg", 0.92));
  const file = new File([blob], `nota-camera-${Date.now()}.jpg`, { type: "image/jpeg" });
  ler(file, qr ? [qr] : []);
}

export function iniciar() {
  $("#abrirCamera").onclick = abrirCamera;
  $("#fecharCamera").onclick = fecharCamera;
  $("#fotografar").onclick = fotografar;
  $("#f_pag").innerHTML = `<option value="">—</option>` + Object.entries(FORMAS).map(([k, v]) => `<option value="${k}">${v}</option>`).join("");
  $("#f_cat").innerHTML = CATEGORIAS.map((c) => `<option>${c}</option>`).join("");
  pdfjsLib.GlobalWorkerOptions.workerSrc = "https://cdn.jsdelivr.net/npm/pdfjs-dist@3.11.174/build/pdf.worker.min.js";
  const drop = $("#drop");
  ["dragenter", "dragover"].forEach((ev) => drop.addEventListener(ev, (e) => { e.preventDefault(); drop.classList.add("on"); }));
  ["dragleave", "drop"].forEach((ev) => drop.addEventListener(ev, (e) => { e.preventDefault(); drop.classList.remove("on"); }));
  drop.addEventListener("drop", (e) => e.dataTransfer.files[0] && ler(e.dataTransfer.files[0]));
  $("#arquivo").onchange = (e) => e.target.files[0] && ler(e.target.files[0]);
  $("#form").onsubmit = (e) => {
    e.preventDefault();
    if (!atual || atual.r.bloqueado) return;
    const valor = paraDecimal($("#f_valor").value);
    if (!valor || valor === "0.00") { $("#msg").textContent = "Informe o valor."; return; }
    const dup = duplicado(atual.r.chave?.valor, atual.info.sha256);
    if (dup) { $("#msg").textContent = dup; return; }
    const l = store.ler();
    l.unshift({ quando: new Date().toLocaleString("pt-BR"), fornecedor: $("#f_forn").value, valor, tipo: atual.r.tipo, chave: atual.r.chave?.valor || null, sha256: atual.info.sha256, status: atual.r.status, status_descricao: atual.r.status_descricao });
    store.gravar(l);
    $("#msg").textContent = "Lançado na demonstração. Tente anexar a mesma nota de novo: ela será bloqueada.";
    $("#salvar").disabled = true;
    lista();
  };
  $("#limpar").onclick = () => { store.gravar([]); lista(); };
  lista();
  $("#carregando").hidden = true;
  $("#app").hidden = false;
}

iniciar();
