// DANFE NFC-e (cupom de 80 mm) da nota confirmada na SEFAZ.
//
// Segue as divisões do Manual de Especificações Técnicas do DANFE NFC-e e QR
// Code: emitente, identificação do documento, itens, totais e pagamento,
// consulta pela chave, consumidor, número/série/emissão e protocolo, QR Code e
// tributos. Os dados vêm da página pública oficial da SEFAZ (não da foto) e o
// QR Code é o original da nota, então quem escanear cai na mesma consulta.
// Uma linha no rodapé registra que a via saiu da consulta pública.

const base = new URL(".", import.meta.url);
const _scripts = {};
function script(caminho, global) {
  if (window[global]) return Promise.resolve(window[global]);
  _scripts[caminho] ??= new Promise((ok, falha) => {
    const s = document.createElement("script");
    s.src = new URL(caminho, base).href;
    s.onload = () => (window[global] ? ok(window[global]) : falha(new Error(`${caminho} não carregou`)));
    s.onerror = () => falha(new Error(`não consegui carregar ${caminho}`));
    document.head.appendChild(s);
  });
  return _scripts[caminho];
}

const FORMAS = { dinheiro: "Dinheiro", cartao_credito: "Cartão de Crédito", cartao_debito: "Cartão de Débito", pix: "PIX", vale_refeicao: "Vale Refeição", vale_alimentacao: "Vale Alimentação", transferencia: "Transferência bancária", boleto: "Boleto Bancário", outros: "Outros" };
// Endereço de "Consulte pela Chave de Acesso em", por código da UF (cUF da chave).
const CONSULTA_UF = {
  "41": "http://www.fazenda.pr.gov.br/nfce/consulta",
  "50": "http://www.dfe.ms.gov.br/nfce/consulta",
  "35": "https://www.nfce.fazenda.sp.gov.br/consulta",
  "43": "www.sefaz.rs.gov.br/nfce/consulta",
  "42": "https://sat.sef.sc.gov.br/nfce/consulta",
  "33": "www.fazenda.rj.gov.br/nfce/consulta",
  "53": "www.fazenda.df.gov.br/nfce/consulta",
  "52": "www.sefaz.go.gov.br/nfce/consulta",
  "51": "http://www.sefaz.mt.gov.br/nfce/consultanfce",
  "31": "https://portalsped.fazenda.mg.gov.br/portalnfce",
};

function brl(d) {
  if (d == null || d === "") return "0,00";
  const [i, f = ""] = String(d).split(".");
  const neg = i.startsWith("-");
  const int = (neg ? i.slice(1) : i).replace(/\B(?=(\d{3})+(?!\d))/g, ".");
  return `${neg ? "-" : ""}${int},${(f + "00").slice(0, 2)}`;
}
function num(d, casas = 3) {
  if (d == null) return "";
  const [i, f = ""] = String(d).split(".");
  const ff = f.replace(/0+$/, "");
  return ff ? `${i},${ff.slice(0, casas)}` : i;
}
const centavos = (d) => {
  const [i, f = ""] = String(d ?? "0").split(".");
  return BigInt(i.replace("-", "") || "0") * 100n + BigInt((f + "00").slice(0, 2)) * (i.startsWith("-") ? -1n : 1n);
};
const deCentavos = (c) => `${c / 100n}.${String(c % 100n).padStart(2, "0")}`;
function cnpjFmt(c) {
  const v = String(c || "");
  if (v.length === 14) return `${v.slice(0, 2)}.${v.slice(2, 5)}.${v.slice(5, 8)}/${v.slice(8, 12)}-${v.slice(12)}`;
  if (v.length === 11) return `${v.slice(0, 3)}.${v.slice(3, 6)}.${v.slice(6, 9)}-${v.slice(9)}`;
  return v;
}
function dataHora(s) {
  const m = String(s || "").match(/^(\d{4})-(\d{2})-(\d{2})(?:T(\d{2}):(\d{2})(?::(\d{2}))?)?/);
  if (!m) return String(s || "");
  return `${m[3]}/${m[2]}/${m[1]}${m[4] ? ` ${m[4]}:${m[5]}:${m[6] || "00"}` : ""}`;
}
const limpar = (s) => String(s || "").replace(/^[\s\uFEFF\u200B-\u200D\u2060]+|[\s\uFEFF\u200B-\u200D\u2060]+$/g, "");

function urlConsulta(r, textos) {
  for (const t of textos || []) {
    const m = String(t.texto || "").match(/consulte\s+pela\s+chave\s+de\s+acesso\s+em:?\s*\n?\s*((?:https?:\/\/)?[a-z0-9.\-]+\.gov\.br\/[^\s|]*)/i);
    if (m) return m[1].replace(/[.,;]+$/, "");
  }
  const uf = r.chave?.valor?.slice(0, 2);
  if (CONSULTA_UF[uf]) return CONSULTA_UF[uf];
  try { const u = new URL(r.oficial?.url || r.url_consulta); return `${u.protocol}//${u.host}`; } catch { return ""; }
}

/**
 * Gera o DANFE NFC-e da nota confirmada na SEFAZ.
 * @param {object} r resultado de `consolidar` com a consulta "encontrado"
 * @param {{textos?: Array, consultadoEm?: Date}} extra
 * @returns {Promise<{blob: Blob, nome: string}>}
 */
export async function gerarDanfeNfce(r, extra = {}) {
  const o = r.oficial;
  if (!o) throw new Error("a nota ainda não foi confirmada na SEFAZ");
  if (r.tipo !== "NFC-e") throw new Error("DANFE disponível só para NFC-e");
  const qrConteudo = limpar(r.qr_codes?.find((q) => q.url)?.conteudo);
  if (!qrConteudo) throw new Error("sem o QR Code original da nota");
  const [jspdf, qrcode] = await Promise.all([script("./vendor/jspdf/jspdf.umd.min.js", "jspdf"), script("./vendor/qrcode/qrcode.js", "qrcode")]);
  const d = o.dados;
  const consulta = urlConsulta(r, extra.textos);

  // Desenha numa página alta para medir; depois redesenha na altura certa.
  const desenhar = (pdf) => {
    const L = 4, R = 76, C = 40, W = R - L;
    let y = 6;
    const t = (txt, x, { tam = 7.5, negrito = false, alinhar = "left", larg = W, fonte = "helvetica" } = {}) => {
      pdf.setFont(fonte, negrito ? "bold" : "normal");
      pdf.setFontSize(tam);
      const ls = pdf.splitTextToSize(String(txt ?? ""), larg);
      pdf.text(ls, x, y, { align: alinhar });
      return ls.length * tam * 0.38;
    };
    const tracejado = () => {
      pdf.setLineDashPattern([0.8, 0.6], 0); pdf.setLineWidth(0.15); pdf.setDrawColor(0);
      pdf.line(L, y, R, y); pdf.setLineDashPattern([], 0); y += 3.2;
    };
    const par = (esq, dir, op = {}) => { t(esq, L, op); t(dir, R, { ...op, alinhar: "right" }); y += (op.tam || 7.5) * 0.38 + 0.9; };
    pdf.setTextColor(0);

    // Divisão I: emitente
    y += t(d.fornecedor?.valor, C, { tam: 8.5, negrito: true, alinhar: "center" }) + 0.6;
    y += t(`CNPJ: ${cnpjFmt(d.cnpj?.valor)}${o.inscricao_estadual ? `  IE: ${o.inscricao_estadual}` : ""}`, C, { alinhar: "center" }) + 0.4;
    if (o.endereco) y += t(o.endereco, C, { alinhar: "center" }) + 0.4;
    y += 0.8;
    // Divisão II: identificação
    y += t("Documento Auxiliar da Nota Fiscal de Consumidor Eletrônica", C, { tam: 7.5, negrito: true, alinhar: "center" }) + 0.6;
    tracejado();

    // Divisão III: itens
    t("Código", L, { tam: 6.5, negrito: true }); t("Descrição", L + 13, { tam: 6.5, negrito: true }); y += 2.8;
    t("Qtde", L + 20, { tam: 6.5, negrito: true, alinhar: "right" }); t("UN", L + 23, { tam: 6.5, negrito: true });
    t("Vl Unit", L + 50, { tam: 6.5, negrito: true, alinhar: "right" }); t("Vl Total", R, { tam: 6.5, negrito: true, alinhar: "right" });
    y += 3.2;
    for (const it of d.itens || []) {
      t(it.codigo || "", L, { tam: 7 });
      y += t(it.descricao, L + 13, { tam: 7, larg: W - 13 }) + 0.3;
      t(num(it.quantidade), L + 20, { tam: 7, alinhar: "right" }); t(it.unidade || "", L + 23, { tam: 7 });
      t(`x ${brl(it.valor_unitario)}`, L + 50, { tam: 7, alinhar: "right" }); t(brl(it.valor_total), R, { tam: 7, alinhar: "right" });
      y += 3.6;
    }
    tracejado();

    // Divisão IV: totais e pagamento
    const totalItens = (d.itens || []).reduce((s, i) => s + centavos(i.valor_total), 0n);
    const desconto = centavos(d.desconto?.valor);
    const aPagar = centavos(d.valor_total?.valor);
    par("Qtde. total de itens", String(d.itens?.length || 0));
    par("Valor total R$", brl(deCentavos(totalItens > 0n ? totalItens : aPagar + desconto)));
    if (desconto > 0n) par("Desconto R$", brl(deCentavos(desconto)));
    par("Valor a Pagar R$", brl(d.valor_total?.valor), { tam: 8.5, negrito: true });
    y += 0.6;
    par("FORMA PAGAMENTO", "VALOR PAGO R$", { tam: 7, negrito: true });
    let pago = 0n;
    for (const p of d.pagamentos || []) { par(FORMAS[p.forma] || "Outros", brl(p.valor ?? d.valor_total?.valor)); pago += centavos(p.valor ?? d.valor_total?.valor); }
    if (pago > aPagar) par("Troco R$", brl(deCentavos(pago - aPagar)));
    tracejado();

    // Divisão V: consulta pela chave
    y += t("Consulte pela Chave de Acesso em", C, { tam: 7, negrito: true, alinhar: "center" }) + 0.3;
    if (consulta) y += t(consulta, C, { tam: 7, alinhar: "center" }) + 0.4;
    y += t(r.chave.valor.replace(/(.{4})/g, "$1 ").trim(), C, { tam: 5.9, negrito: true, alinhar: "center", fonte: "courier", larg: W + 4 }) + 0.6;
    tracejado();

    // Divisão VI: consumidor
    y += t(o.consumidor ? `CONSUMIDOR ${o.consumidor}` : "CONSUMIDOR NÃO IDENTIFICADO", C, { tam: 7, negrito: true, alinhar: "center" }) + 0.6;
    tracejado();

    // Divisão VII: identificação e protocolo
    const nnf = String(d.numero?.valor ?? "").padStart(9, "0");
    const serie = String(d.serie?.valor ?? "").padStart(3, "0");
    y += t(`NFC-e nº ${nnf}  Série ${serie}  ${dataHora(d.data_emissao?.valor)}`, C, { tam: 7.2, negrito: true, alinhar: "center" }) + 0.5;
    if (o.protocolo) y += t(`Protocolo de Autorização: ${o.protocolo}`, C, { tam: 7, alinhar: "center" }) + 0.3;
    if (o.autorizado_em) y += t(`Data de Autorização: ${o.autorizado_em}`, C, { tam: 7, alinhar: "center" }) + 0.3;
    y += 1.5;

    // Divisão VIII: QR Code original da nota
    const qr = qrcode(0, "M");
    qr.addData(qrConteudo, "Byte");
    qr.make();
    const n = qr.getModuleCount(), lado = 32, m = lado / n, x0 = C - lado / 2;
    pdf.setFillColor(0);
    for (let i = 0; i < n; i++) for (let j = 0; j < n; j++) if (qr.isDark(i, j)) pdf.rect(x0 + j * m, y + i * m, m + 0.01, m + 0.01, "F");
    y += lado + 4;

    // Divisão IX: tributos
    if (o.tributos != null) { y += t(`Tributos Totais Incidentes (Lei Federal 12.741/2012): R$ ${brl(o.tributos)}`, C, { tam: 6.5, alinhar: "center" }) + 0.5; }
    y += 1.5;
    pdf.setTextColor(90);
    y += t(`Via obtida na consulta pública da SEFAZ em ${(extra.consultadoEm || new Date()).toLocaleString("pt-BR")}`, C, { tam: 5.5, alinhar: "center" });
    pdf.setTextColor(0);
    return y + 5;
  };

  const medida = new jspdf.jsPDF({ unit: "mm", format: [80, 2000] });
  const altura = Math.max(120, Math.ceil(desenhar(medida)));
  const pdf = new jspdf.jsPDF({ unit: "mm", format: [80, altura] });
  desenhar(pdf);
  pdf.setProperties({ title: `DANFE NFC-e ${d.numero?.valor ?? ""} ${d.fornecedor?.valor ?? ""}`.trim(), subject: `Chave ${r.chave.valor}` });
  return { blob: pdf.output("blob"), nome: `DANFE-NFCe-${r.chave.valor}.pdf` };
}
