// DANFE oficial: o PDF que a própria página da SEFAZ gera no botão "Imprimir".
//
// O site não monta DANFE. Ele abre a página oficial da nota; o funcionário
// toca em Imprimir, salva como PDF e anexa aqui. Antes de aceitar, o leitor
// confere no texto do PDF a chave de acesso e o valor da nota confirmada.

const brl = (d) => {
  const [i, f = ""] = String(d ?? "").split(".");
  return `${i.replace(/\B(?=(\d{3})+(?!\d))/g, ".")},${(f + "00").slice(0, 2)}`;
};

/** Endereço da página oficial da nota (a mesma que foi consultada). */
export function urlDanfeOficial(r) {
  return r?.oficial?.url || r?.url_consulta || null;
}

/**
 * Confere se o PDF anexado é o DANFE desta nota.
 * @returns {{ok: boolean, motivo?: string}}
 */
export function conferirDanfeOficial(wasm, bytes, r) {
  let info;
  try { info = JSON.parse(wasm.detectar_formato(bytes)); } catch { return { ok: false, motivo: "não consegui abrir o arquivo" }; }
  if (info.formato !== "pdf") return { ok: false, motivo: "anexe o PDF salvo pelo Imprimir da página da SEFAZ" };
  let texto = "";
  try { texto = JSON.parse(wasm.texto_pdf(bytes)).paginas.map((p) => p.texto).join("\n"); } catch {}
  if (!texto.trim()) return { ok: false, motivo: "o PDF não tem texto; salve de novo pelo Imprimir da página da SEFAZ (não use print de tela)" };
  const chave = r?.chave?.valor;
  if (!chave || !texto.replace(/\D/g, "").includes(chave)) return { ok: false, motivo: "a chave de acesso deste PDF não é a da nota lida" };
  const total = r?.dados?.valor_total?.valor;
  if (total && !texto.replace(/\s/g, "").includes(brl(total))) return { ok: false, motivo: `o valor R$ ${brl(total)} não aparece neste PDF` };
  return { ok: true };
}
