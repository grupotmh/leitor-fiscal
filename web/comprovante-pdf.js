// PDF da nota consultada na SEFAZ.
//
// Montado com os dados que a página pública oficial mostrou (emitente, itens,
// totais, pagamento, chave, protocolo), mais quando e onde a consulta foi
// feita. É um comprovante da conferência para a prestação de contas: não é o
// DANFE e não substitui o documento fiscal, e o próprio PDF diz isso.

let _jspdf = null;
function carregarJsPdf() {
  if (window.jspdf?.jsPDF) return Promise.resolve(window.jspdf.jsPDF);
  _jspdf ??= new Promise((ok, falha) => {
    const s = document.createElement("script");
    s.src = new URL("./vendor/jspdf/jspdf.umd.min.js", import.meta.url).href;
    s.onload = () => (window.jspdf?.jsPDF ? ok(window.jspdf.jsPDF) : falha(new Error("jsPDF não carregou")));
    s.onerror = () => falha(new Error("não consegui carregar o gerador de PDF"));
    document.head.appendChild(s);
  });
  return _jspdf;
}

const FORMAS = { dinheiro: "Dinheiro", cartao_credito: "Cartão de crédito", cartao_debito: "Cartão de débito", pix: "PIX", vale_refeicao: "Vale-refeição", vale_alimentacao: "Vale-alimentação", transferencia: "Transferência", boleto: "Boleto", outros: "Outros" };
const TIPOS = { "NF-e": "NF-e (modelo 55)", "NFC-e": "NFC-e (modelo 65)", "NFS-e": "NFS-e" };

function brl(d) {
  if (d == null || d === "") return "";
  const [i, f = ""] = String(d).split(".");
  const neg = i.startsWith("-");
  const int = (neg ? i.slice(1) : i).replace(/\B(?=(\d{3})+(?!\d))/g, ".");
  return `${neg ? "-" : ""}${int},${(f + "00").slice(0, 2)}`;
}
function qtd(d) {
  if (d == null) return "";
  const [i, f = ""] = String(d).split(".");
  const ff = f.replace(/0+$/, "");
  return ff ? `${i},${ff}` : i;
}
function cnpjFmt(c) {
  const v = String(c || "");
  if (v.length === 14) return `${v.slice(0, 2)}.${v.slice(2, 5)}.${v.slice(5, 8)}/${v.slice(8, 12)}-${v.slice(12)}`;
  if (v.length === 11) return `${v.slice(0, 3)}.${v.slice(3, 6)}.${v.slice(6, 9)}-${v.slice(9)}`;
  return v;
}
function dataFmt(s) {
  if (!s) return "";
  const m = String(s).match(/^(\d{4})-(\d{2})-(\d{2})(?:T(\d{2}):(\d{2})(?::(\d{2}))?)?/);
  if (!m) return String(s);
  return `${m[3]}/${m[2]}/${m[1]}${m[4] ? ` ${m[4]}:${m[5]}${m[6] ? ":" + m[6] : ""}` : ""}`;
}
const chaveFmt = (c) => String(c || "").replace(/(.{4})/g, "$1 ").trim();

/**
 * Gera o PDF da nota confirmada na SEFAZ.
 * @param {object} r resultado de `consolidar` com consulta "encontrado"
 * @param {{consultadoEm?: Date, sha256?: string, nomeArquivo?: string}} extra
 * @returns {Promise<{blob: Blob, nome: string}>}
 */
export async function gerarPdfNota(r, extra = {}) {
  const o = r.oficial || (r.consulta?.resultado === "encontrado" ? r.consulta : null);
  if (!o) throw new Error("a nota ainda não foi confirmada na SEFAZ");
  const d = o.dados || r.dados;
  const jsPDF = await carregarJsPdf();
  const pdf = new jsPDF({ unit: "mm", format: "a4" });
  const L = 18, R = 192, W = R - L;
  const azul = [56, 104, 168], cinza = [102, 112, 133], tinta = [17, 24, 39];
  let y = 18;

  const quebra = (alt) => { if (y + alt > 280) { pdf.addPage(); y = 18; } };
  const texto = (t, x, opc = {}) => {
    const { tam = 10, cor = tinta, negrito = false, alinhar = "left", larg = W } = opc;
    pdf.setFont("helvetica", negrito ? "bold" : "normal");
    pdf.setFontSize(tam);
    pdf.setTextColor(...cor);
    const linhas = pdf.splitTextToSize(String(t ?? ""), larg);
    pdf.text(linhas, x, y, { align: alinhar });
    return linhas.length * tam * 0.42;
  };
  const linha = (cor = [220, 224, 230]) => { pdf.setDrawColor(...cor); pdf.setLineWidth(0.2); pdf.line(L, y, R, y); };

  // Cabeçalho
  y += texto("NOTA FISCAL CONSULTADA NA SEFAZ", 105, { tam: 9, cor: cinza, negrito: true, alinhar: "center" });
  y += 1;
  y += texto(TIPOS[r.tipo] || "Documento fiscal eletrônico", 105, { tam: 9, cor: cinza, alinhar: "center" }) + 4;
  pdf.setFillColor(237, 247, 240); pdf.setDrawColor(187, 225, 199);
  pdf.roundedRect(L, y - 5, W, 11, 2, 2, "FD");
  texto(`Confirmado na página pública da SEFAZ${o.situacao ? " · Situação: " + o.situacao : ""}`, 105, { tam: 10, cor: [22, 101, 52], negrito: true, alinhar: "center" });
  y += 13;

  // Emitente
  y += texto(d.fornecedor?.valor || "Emitente", 105, { tam: 14, cor: azul, negrito: true, alinhar: "center" }) + 1.5;
  if (d.cnpj?.valor) y += texto(`${d.cnpj.valor.length === 11 ? "CPF" : "CNPJ"}: ${cnpjFmt(d.cnpj.valor)}`, 105, { alinhar: "center" }) + 1;
  if (o.endereco) y += texto(o.endereco, 105, { alinhar: "center", cor: cinza }) + 1;
  y += 4;

  // Itens
  const cx = { desc: L, qtd: 120, un: 134, unit: 160, tot: R };
  pdf.setFillColor(243, 244, 246); pdf.rect(L, y - 4.5, W, 7, "F");
  texto("Item", cx.desc + 1, { tam: 8.5, cor: cinza, negrito: true });
  texto("Qtde.", cx.qtd, { tam: 8.5, cor: cinza, negrito: true, alinhar: "right" });
  texto("UN", cx.un, { tam: 8.5, cor: cinza, negrito: true });
  texto("Vl. unit.", cx.unit, { tam: 8.5, cor: cinza, negrito: true, alinhar: "right" });
  texto("Vl. total", cx.tot - 1, { tam: 8.5, cor: cinza, negrito: true, alinhar: "right" });
  y += 7;
  if (!d.itens?.length) { y += texto("A página oficial não listou os itens.", L + 1, { cor: cinza }) + 3; }
  for (const it of d.itens || []) {
    pdf.setFontSize(9.5);
    const desc = pdf.splitTextToSize(`${it.descricao}${it.codigo ? ` (Código: ${it.codigo})` : ""}`, cx.qtd - L - 14);
    quebra(desc.length * 4.2 + 3);
    pdf.setFont("helvetica", "normal"); pdf.setTextColor(...tinta);
    pdf.text(desc, cx.desc + 1, y);
    texto(qtd(it.quantidade), cx.qtd, { tam: 9.5, alinhar: "right" });
    texto(it.unidade || "", cx.un, { tam: 9.5 });
    texto(brl(it.valor_unitario), cx.unit, { tam: 9.5, alinhar: "right" });
    texto(brl(it.valor_total), cx.tot - 1, { tam: 9.5, alinhar: "right" });
    y += desc.length * 4.2 + 2;
    linha([235, 237, 240]); y += 4;
  }

  // Totais
  quebra(40);
  const total = (rot, val, forte = false) => {
    texto(rot, 150, { tam: forte ? 11 : 9.5, cor: forte ? azul : cinza, negrito: true, alinhar: "right" });
    texto(val, R - 1, { tam: forte ? 13 : 9.5, cor: forte ? azul : tinta, negrito: forte, alinhar: "right" });
    y += forte ? 7 : 5.5;
  };
  y += 1;
  total("Qtd. total de itens:", String(d.itens?.length || "—"));
  if (d.desconto?.valor && d.desconto.valor !== "0" && d.desconto.valor !== "0.00") total("Descontos R$:", brl(d.desconto.valor));
  total("Valor a pagar R$:", brl(d.valor_total?.valor), true);
  if (d.pagamentos?.length) {
    y += 1;
    texto("Forma de pagamento", 150, { tam: 9.5, cor: azul, negrito: true, alinhar: "right" });
    texto("Valor pago R$", R - 1, { tam: 9.5, cor: azul, negrito: true, alinhar: "right" });
    y += 5.5;
    for (const p of d.pagamentos) {
      texto(FORMAS[p.forma] || p.forma || "", 150, { tam: 9.5, alinhar: "right" });
      texto(brl(p.valor), R - 1, { tam: 9.5, alinhar: "right" });
      y += 5.5;
    }
  }
  y += 3; linha(); y += 7;

  // Informações gerais
  quebra(70);
  y += texto("Informações gerais da nota", L, { tam: 11, cor: azul, negrito: true }) + 3;
  const campo = (rot, val, mono = false) => {
    if (!val) return;
    quebra(10);
    texto(rot, L, { tam: 8.5, cor: cinza, negrito: true });
    pdf.setFont(mono ? "courier" : "helvetica", mono ? "bold" : "normal");
    pdf.setFontSize(mono ? 10 : 9.5); pdf.setTextColor(...tinta);
    const ls = pdf.splitTextToSize(String(val), W - 45);
    pdf.text(ls, L + 45, y);
    y += Math.max(1, ls.length) * 4.4 + 1.6;
  };
  campo("Número / série", [d.numero?.valor, d.serie?.valor].filter((x) => x != null).join(" / série "));
  campo("Emissão", dataFmt(d.data_emissao?.valor));
  campo("Chave de acesso", chaveFmt(r.chave?.valor), true);
  campo("Protocolo", o.protocolo);
  campo("Situação", o.situacao);
  campo("Consultado em", (extra.consultadoEm || new Date()).toLocaleString("pt-BR"));
  campo("Página consultada", o.url);
  campo("Arquivo original", [extra.nomeArquivo, extra.sha256 ? `SHA-256 ${extra.sha256}` : ""].filter(Boolean).join("\n"));

  // Rodapé em todas as páginas
  const n = pdf.getNumberOfPages();
  for (let i = 1; i <= n; i++) {
    pdf.setPage(i);
    pdf.setFont("helvetica", "normal"); pdf.setFontSize(7.5); pdf.setTextColor(...cinza);
    pdf.text("Comprovante de consulta gerado pelo Leitor fiscal (Grupo Taxcon) com os dados da página pública da SEFAZ.", 105, 287, { align: "center" });
    pdf.text(`Não é o DANFE e não substitui o documento fiscal. Confira na página consultada.  ·  ${i}/${n}`, 105, 291, { align: "center" });
  }

  pdf.setProperties({ title: `NFC-e ${d.numero?.valor ?? ""} ${d.fornecedor?.valor ?? ""}`.trim(), subject: "Consulta na SEFAZ", creator: "Leitor fiscal · Grupo Taxcon" });
  const nome = `nota-${r.chave?.valor || d.numero?.valor || "consultada"}.pdf`;
  return { blob: pdf.output("blob"), nome };
}
