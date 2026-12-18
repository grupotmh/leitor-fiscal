// DANFE oficial: abre a página pública da nota na SEFAZ num Chromium sem tela
// e gera o PDF com a mídia de impressão — o mesmo que o botão "Imprimir" da
// própria página gera. Nada do conteúdo é montado por nós.
//
// POST { url, chave } → application/pdf
//
// Regras:
// - só abre páginas dos domínios fiscais oficiais (.gov.br), sempre em https;
// - qualquer navegação ou recurso fora de .gov.br é bloqueado;
// - o PDF só sai se a página mostrar a mesma chave de acesso pedida;
// - CAPTCHA não é contornado: se a página pedir, a resposta é erro.
//
// O Chromium (@sparticuz/chromium) é grande demais para ir no pacote da
// função; na primeira execução ele é baixado do registro do npm e fica em /tmp.

import chromium from "@sparticuz/chromium-min";
import puppeteer from "puppeteer-core";
import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { gunzipSync } from "node:zlib";

const VERSAO_CHROMIUM = "158.0.1";
const PACOTE = `https://registry.npmjs.org/@sparticuz/chromium/-/chromium-${VERSAO_CHROMIUM}.tgz`;
const BIN = "/tmp/chromium-bin";

// Mesma lista do fiscal-core (crates/fiscal-core/src/sefaz.rs).
const DOMINIOS = [
  "dfe.ms.gov.br", "fazenda.df.gov.br", "fazenda.mg.gov.br", "fazenda.pr.gov.br", "fazenda.rj.gov.br", "fazenda.sp.gov.br",
  "nfce.se.gov.br", "nfe.fazenda.gov.br", "nfse.gov.br", "receita.pb.gov.br", "sef.mg.gov.br", "sef.sc.gov.br", "sefa.pa.gov.br",
  "sefa.pr.gov.br", "sefaz.ac.gov.br", "sefaz.al.gov.br", "sefaz.am.gov.br", "sefaz.ap.gov.br", "sefaz.ba.gov.br", "sefaz.ce.gov.br",
  "sefaz.es.gov.br", "sefaz.go.gov.br", "sefaz.ma.gov.br", "sefaz.ms.gov.br", "sefaz.mt.gov.br", "sefaz.pb.gov.br", "sefaz.pe.gov.br",
  "sefaz.pi.gov.br", "sefaz.rn.gov.br", "sefaz.ro.gov.br", "sefaz.rr.gov.br", "sefaz.rs.gov.br", "sefaz.se.gov.br", "sefaz.to.gov.br",
  "sefaznet.ac.gov.br", "sefin.ro.gov.br", "set.rn.gov.br", "svrs.rs.gov.br",
  ...(process.env.DOMINIOS_FISCAIS_EXTRAS || "").split(",").map((s) => s.trim().toLowerCase()).filter((s) => s.endsWith(".gov.br")),
];
export const dominioFiscal = (host) => {
  const h = String(host || "").toLowerCase().replace(/\.$/, "");
  return h.endsWith(".gov.br") && DOMINIOS.some((d) => h === d || h.endsWith("." + d));
};
/** URL oficial em https, ou null. "http://" de domínio oficial vira "https://". */
export function urlOficial(texto) {
  let u;
  try { u = new URL(String(texto || "").trim().replace(/^[\uFEFF\u200B]+/, "")); } catch { return null; }
  if (!["http:", "https:"].includes(u.protocol) || u.username || u.password || (u.port && u.port !== "443")) return null;
  if (!dominioFiscal(u.hostname)) return null;
  u.protocol = "https:";
  return u.toString();
}

const cors = () => ({
  ...(process.env.ORIGEM_PERMITIDA ? { "access-control-allow-origin": process.env.ORIGEM_PERMITIDA } : {}),
  "access-control-allow-methods": "POST, OPTIONS",
  "access-control-allow-headers": "authorization, content-type",
});
const erro = (status, mensagem) =>
  new Response(JSON.stringify({ erro: mensagem }), { status, headers: { ...cors(), "content-type": "application/json; charset=utf-8" } });

async function usuarioValido(req) {
  const demo = !process.env.SUPABASE_URL && process.env.PERMITIR_SEM_LOGIN === "true";
  if (demo) return null;
  const token = (req.headers.get("authorization") || "").replace(/^Bearer /, "");
  if (token.length < 20) return "faça login para gerar o DANFE";
  if (!process.env.SUPABASE_URL || !process.env.SUPABASE_ANON_KEY) return "função sem configuração do Supabase";
  try {
    const r = await fetch(`${process.env.SUPABASE_URL.replace(/\/$/, "")}/auth/v1/user`, {
      headers: { apikey: process.env.SUPABASE_ANON_KEY, authorization: `Bearer ${token}` },
      signal: AbortSignal.timeout(5000),
    });
    return r.ok ? null : "sessão inválida ou expirada";
  } catch {
    return "não foi possível validar o login";
  }
}

// --- Chromium: baixa o pacote do npm e extrai só a pasta bin/ -------------
function extrairBin(tgz, destino) {
  const tar = gunzipSync(tgz);
  mkdirSync(destino, { recursive: true });
  for (let p = 0; p + 512 <= tar.length; ) {
    const cab = tar.subarray(p, p + 512);
    if (cab.every((b) => b === 0)) break;
    const texto = (i, n) => cab.subarray(i, i + n).toString("utf8").replace(/\0.*$/s, "");
    const nome = (texto(345, 155) ? texto(345, 155) + "/" : "") + texto(0, 100);
    const tamanho = parseInt(texto(124, 12).trim() || "0", 8);
    const tipo = String.fromCharCode(cab[156] || 48);
    p += 512;
    const m = nome.match(/^package\/bin\/([^/]+)$/);
    if (m && (tipo === "0" || tipo === "\0")) writeFileSync(join(destino, m[1]), tar.subarray(p, p + tamanho));
    p += Math.ceil(tamanho / 512) * 512;
  }
}
let _exe = null;
async function executavel() {
  if (process.env.CHROMIUM_BIN_LOCAL) return chromium.executablePath(process.env.CHROMIUM_BIN_LOCAL); // testes
  _exe ??= (async () => {
    if (!existsSync(join(BIN, "chromium.br"))) {
      const r = await fetch(PACOTE, { signal: AbortSignal.timeout(20000) });
      if (!r.ok) throw new Error(`download do Chromium: HTTP ${r.status}`);
      extrairBin(Buffer.from(await r.arrayBuffer()), BIN);
    }
    return chromium.executablePath(BIN);
  })();
  try {
    return await _exe;
  } catch (e) {
    _exe = null;
    throw e;
  }
}

// Fontes: a página da SEFAZ pede Arial/Helvetica. O Chromium sem tela não tem
// essas fontes; a Liberation Sans tem as mesmas medidas e é usada no lugar,
// como num computador com Linux. Sem isso o texto sai em outra fonte e tamanho.
function configurarFontes() {
  const aqui = dirname(fileURLToPath(import.meta.url));
  const candidatas = [join(aqui, "fonts"), "/var/task/netlify/functions/danfe-oficial/fonts", "/var/task/fonts"];
  const dir = candidatas.find((d) => existsSync(join(d, "LiberationSans-Regular.ttf")));
  const conf = "/tmp/fonts-danfe.conf";
  const alias = ["Arial", "Helvetica", "Helvetica Neue", "Verdana", "Tahoma", "sans-serif"]
    .map((f) => `<alias binding="same"><family>${f}</family><prefer><family>Liberation Sans</family></prefer></alias>`).join("");
  writeFileSync(conf, `<?xml version="1.0"?><!DOCTYPE fontconfig SYSTEM "fonts.dtd"><fontconfig>${dir ? `<dir>${dir}</dir>` : ""}<dir>/tmp/fonts</dir><cachedir>/tmp/fonts-cache-danfe/</cachedir>${alias}</fontconfig>`);
  return { ...process.env, FONTCONFIG_FILE: conf };
}

export async function gerarPdf(url, chave, { tempo = 15000 } = {}) {
  const exe = await executavel();
  const browser = await puppeteer.launch({
    env: configurarFontes(),
    // TESTE_CHROMIUM_ARGS: só para os testes locais (resolver o domínio para um servidor de teste).
    args: [...chromium.args, ...(process.env.TESTE_CHROMIUM_ARGS ? JSON.parse(process.env.TESTE_CHROMIUM_ARGS) : [])],
    defaultViewport: { width: 1280, height: 1400 },
    executablePath: exe,
    headless: "shell",
  });
  try {
    const page = await browser.newPage();
    await page.setExtraHTTPHeaders({ "accept-language": "pt-BR,pt;q=0.9" });
    await page.setRequestInterception(true);
    page.on("request", (req) => {
      let u;
      try { u = new URL(req.url()); } catch { return req.abort(); }
      if (u.protocol === "data:" || u.protocol === "blob:") return req.continue();
      const navegacao = req.isNavigationRequest() && req.frame() === page.mainFrame();
      // Página principal: só domínio fiscal. Recursos (CSS, imagens): só .gov.br.
      if (navegacao ? dominioFiscal(u.hostname) : u.hostname.endsWith(".gov.br")) {
        if (u.protocol === "http:" && navegacao) return req.abort(); // a URL já entra em https
        return req.continue();
      }
      return req.abort();
    });
    const resp = await page.goto(url, { waitUntil: "networkidle2", timeout: tempo });
    if (!resp || resp.status() >= 400) throw Object.assign(new Error(`a SEFAZ respondeu HTTP ${resp?.status() ?? "?"}`), { status: 502 });
    const final = new URL(page.url());
    if (!dominioFiscal(final.hostname)) throw Object.assign(new Error("a página saiu dos domínios oficiais"), { status: 502 });
    const texto = await page.evaluate(() => document.body?.innerText || "");
    if (/captcha|n[aã]o sou um rob[oô]/i.test(texto) || (await page.$("iframe[src*='recaptcha'], .g-recaptcha, .h-captcha"))) {
      throw Object.assign(new Error("a página da SEFAZ pediu CAPTCHA; o DANFE não é gerado nesse caso"), { status: 409 });
    }
    if (chave && !texto.replace(/\D/g, "").includes(chave)) {
      throw Object.assign(new Error("a página da SEFAZ não mostrou esta chave de acesso"), { status: 422 });
    }
    await page.emulateMediaType("print");
    // Igual ao "Imprimir" do Chrome com as opções padrão: A4, margens padrão,
    // sem gráficos de fundo, com cabeçalho (data e título) e rodapé (endereço e página).
    const titulo = await page.title();
    const pe = (t) => `<div style="font-family:'Liberation Sans',Arial;font-size:8px;width:100%;padding:0 10mm;display:flex;justify-content:space-between">${t}</div>`;
    const esc = (t) => String(t).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
    const agora = new Date().toLocaleString("pt-BR", { timeZone: "America/Sao_Paulo", day: "2-digit", month: "2-digit", year: "2-digit", hour: "2-digit", minute: "2-digit" }).replace(",", "");
    return await page.pdf({
      format: "A4",
      printBackground: false,
      margin: { top: "10mm", bottom: "10mm", left: "10mm", right: "10mm" },
      displayHeaderFooter: true,
      headerTemplate: pe(`<span>${esc(agora)}</span><span>${esc(titulo)}</span><span></span>`),
      footerTemplate: pe(`<span>${esc(page.url())}</span><span><span class="pageNumber"></span>/<span class="totalPages"></span></span>`),
    });
  } finally {
    await browser.close().catch(() => {});
  }
}

export default async (req) => {
  if (req.method === "OPTIONS") return new Response(null, { status: 204, headers: cors() });
  if (req.method !== "POST") return erro(405, "use POST");
  const negado = await usuarioValido(req);
  if (negado) return erro(401, negado);
  let corpo;
  try { corpo = JSON.parse((await req.text()).slice(0, 8192)); } catch { return erro(400, "corpo inválido"); }
  const url = urlOficial(corpo?.url);
  if (!url) return erro(400, "URL fora dos domínios fiscais oficiais");
  const chave = String(corpo?.chave || "").replace(/\D/g, "");
  if (chave && chave.length !== 44) return erro(400, "chave de acesso inválida");
  try {
    const pdf = await gerarPdf(url, chave, { tempo: Number(process.env.DANFE_TEMPO_MS || 15000) });
    return new Response(pdf, {
      status: 200,
      headers: { ...cors(), "content-type": "application/pdf", "content-disposition": `inline; filename="DANFE-${chave || "nota"}.pdf"`, "cache-control": "no-store" },
    });
  } catch (e) {
    const msg = e?.name === "TimeoutError" ? "a SEFAZ não respondeu a tempo" : e?.message || String(e);
    return erro(e?.status || 502, msg);
  }
};
