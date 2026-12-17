//! Consulta pública oficial: regras de segurança da URL e leitura da página.
//!
//! Este módulo não faz requisições (fica puro para rodar em qualquer lugar).
//! Quem busca a página é a função serverless (`consulta-fiscal`), que:
//! - só aceita `https` na porta 443, sem usuário/senha na URL e sem IP literal;
//! - só segue para domínios da [`DOMINIOS_FISCAIS`] (inclusive nos redirecionamentos);
//! - valida o certificado TLS (rustls com raízes confiáveis);
//! - não tenta resolver, contornar nem automatizar CAPTCHA: quando a página
//!   pede CAPTCHA, o resultado é [`ResultadoConsulta::Captcha`] e o leitor
//!   segue com os dados extraídos do próprio documento.

use crate::chave;
use crate::extrair::extrair;
use crate::texto::normalizar;
use crate::tipos::{DadosDocumento, Origem};
use scraper::{Html, Selector};
use serde::{Deserialize, Serialize};
use url::{Host, Url};

/// Domínios oficiais das Secretarias de Fazenda, da SVRS, do Portal Nacional
/// da NF-e e do Portal Nacional da NFS-e. Vale o domínio e seus subdomínios.
pub const DOMINIOS_FISCAIS: &[(&str, &str)] = &[
    ("AC", "sefaznet.ac.gov.br"),
    ("AC", "sefaz.ac.gov.br"),
    ("AL", "sefaz.al.gov.br"),
    ("AM", "sefaz.am.gov.br"),
    ("AP", "sefaz.ap.gov.br"),
    ("BA", "sefaz.ba.gov.br"),
    ("CE", "sefaz.ce.gov.br"),
    ("DF", "fazenda.df.gov.br"),
    ("ES", "sefaz.es.gov.br"),
    ("GO", "sefaz.go.gov.br"),
    ("MA", "sefaz.ma.gov.br"),
    ("MG", "fazenda.mg.gov.br"),
    ("MG", "sef.mg.gov.br"),
    ("MS", "sefaz.ms.gov.br"),
    ("MS", "dfe.ms.gov.br"),
    ("MT", "sefaz.mt.gov.br"),
    ("PA", "sefa.pa.gov.br"),
    ("PB", "sefaz.pb.gov.br"),
    ("PB", "receita.pb.gov.br"),
    ("PE", "sefaz.pe.gov.br"),
    ("PI", "sefaz.pi.gov.br"),
    ("PR", "fazenda.pr.gov.br"),
    ("PR", "sefa.pr.gov.br"),
    ("RJ", "fazenda.rj.gov.br"),
    ("RN", "set.rn.gov.br"),
    ("RN", "sefaz.rn.gov.br"),
    ("RO", "sefin.ro.gov.br"),
    ("RO", "sefaz.ro.gov.br"),
    ("RR", "sefaz.rr.gov.br"),
    ("RS", "sefaz.rs.gov.br"),
    ("SC", "sef.sc.gov.br"),
    ("SE", "sefaz.se.gov.br"),
    ("SE", "nfce.se.gov.br"),
    ("SP", "fazenda.sp.gov.br"),
    ("TO", "sefaz.to.gov.br"),
    // Ambientes compartilhados e nacionais.
    ("SVRS", "svrs.rs.gov.br"),
    ("NAC", "nfe.fazenda.gov.br"),
    ("NFSE", "nfse.gov.br"),
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotivoBloqueio {
    UrlInvalida,
    SemHttps,
    PortaNaoPadrao,
    CredenciaisNaUrl,
    EnderecoIp,
    DominioNaoAutorizado(String),
}

impl std::fmt::Display for MotivoBloqueio {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MotivoBloqueio::UrlInvalida => write!(f, "URL inválida"),
            MotivoBloqueio::SemHttps => write!(f, "a consulta só é feita por HTTPS"),
            MotivoBloqueio::PortaNaoPadrao => write!(f, "porta diferente de 443"),
            MotivoBloqueio::CredenciaisNaUrl => write!(f, "URL com usuário ou senha"),
            MotivoBloqueio::EnderecoIp => write!(f, "URL com endereço IP em vez de domínio oficial"),
            MotivoBloqueio::DominioNaoAutorizado(h) => write!(f, "o domínio {h} não está na lista de domínios fiscais oficiais"),
        }
    }
}

/// Confere se a URL pode ser consultada. `extras` permite incluir domínios
/// oficiais novos sem recompilar (variável de ambiente na função).
pub fn url_autorizada(url: &str, extras: &[String]) -> Result<Url, MotivoBloqueio> {
    let u = Url::parse(url.trim()).map_err(|_| MotivoBloqueio::UrlInvalida)?;
    if u.scheme() != "https" {
        return Err(MotivoBloqueio::SemHttps);
    }
    if !u.username().is_empty() || u.password().is_some() {
        return Err(MotivoBloqueio::CredenciaisNaUrl);
    }
    if u.port().is_some_and(|p| p != 443) {
        return Err(MotivoBloqueio::PortaNaoPadrao);
    }
    let host = match u.host() {
        Some(Host::Domain(h)) => h.trim_end_matches('.').to_ascii_lowercase(),
        Some(_) => return Err(MotivoBloqueio::EnderecoIp),
        None => return Err(MotivoBloqueio::UrlInvalida),
    };
    let permitido = DOMINIOS_FISCAIS
        .iter()
        .map(|(_, d)| d.to_string())
        .chain(extras.iter().map(|e| e.trim().trim_start_matches('.').to_ascii_lowercase()))
        .filter(|d| d.ends_with(".gov.br"))
        .any(|d| host == d || host.ends_with(&format!(".{d}")));
    if !permitido {
        return Err(MotivoBloqueio::DominioNaoAutorizado(host));
    }
    Ok(u)
}

/// Vários QR Codes de NFC-e (MS, por exemplo) ainda trazem `http://`. Para
/// domínio fiscal oficial, a consulta é feita pelo mesmo endereço em HTTPS;
/// a conexão nunca é feita sem criptografia.
pub fn https_oficial(url: &str) -> String {
    let t = url.trim();
    if let Some(resto) = t.strip_prefix("http://") {
        let candidato = format!("https://{resto}");
        if url_autorizada(&candidato, &[]).is_ok() {
            return candidato;
        }
    }
    t.to_string()
}

/// UF à qual o domínio pertence, quando é de uma SEFAZ estadual.
pub fn uf_do_dominio(url: &Url) -> Option<&'static str> {
    let host = url.host_str()?.to_ascii_lowercase();
    DOMINIOS_FISCAIS
        .iter()
        .find(|(_, d)| host == *d || host.ends_with(&format!(".{d}")))
        .map(|(uf, _)| *uf)
        .filter(|uf| uf.len() == 2)
}

/// Dados lidos da página oficial.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DadosOficiais {
    pub url: String,
    pub dados: DadosDocumento,
    /// Situação exatamente como escrita na página (ex.: "Autorizada",
    /// "Cancelada"). Nunca é preenchida por dedução.
    pub situacao: Option<String>,
    /// A chave impressa na página bate com a chave esperada.
    pub chave_confere: bool,
    /// Endereço do emitente como escrito na página.
    #[serde(default)]
    pub endereco: Option<String>,
    /// Número do protocolo de autorização mostrado na página.
    #[serde(default)]
    pub protocolo: Option<String>,
    /// Data e hora da autorização, como escrita na página (dd/mm/aaaa hh:mm:ss).
    #[serde(default)]
    pub autorizado_em: Option<String>,
    /// Inscrição estadual do emitente.
    #[serde(default)]
    pub inscricao_estadual: Option<String>,
    /// Identificação do consumidor como a página mostra; `None` = não identificado.
    #[serde(default)]
    pub consumidor: Option<String>,
    /// Valor aproximado dos tributos (Lei 12.741/2012).
    #[serde(default, with = "rust_decimal::serde::str_option")]
    pub tributos: Option<rust_decimal::Decimal>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "resultado", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)] // criado uma vez por documento; caixa não compensa
pub enum ResultadoConsulta {
    /// A página oficial mostrou o documento com a chave esperada.
    Encontrado(DadosOficiais),
    /// A página exige CAPTCHA: não é contornado.
    Captcha { url: String },
    /// A página respondeu, mas sem o documento (ou com outra chave).
    NaoEncontrado { url: String, detalhe: String },
    /// Rede, tempo esgotado, erro HTTP ou bloqueio de segurança.
    Indisponivel { detalhe: String },
    /// A consulta não foi feita (sem URL oficial no QR Code, ou desligada).
    NaoConsultado { motivo: String },
}

/// Converte HTML em texto, uma linha por bloco/linha de tabela.
pub fn html_para_texto(html: &str) -> String {
    let doc = Html::parse_document(html);
    let mut linhas: Vec<String> = Vec::new();
    let sel_linhas = Selector::parse("tr, li, p, h1, h2, h3, h4, h5, div, span, label, td, th, strong, b").unwrap();
    // Linhas de tabela viram uma linha só (itens da NFC-e ficam juntos).
    let sel_tr = Selector::parse("tr").unwrap();
    for tr in doc.select(&sel_tr) {
        let t = tr.text().collect::<Vec<_>>().join(" ");
        let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
        if !t.is_empty() {
            linhas.push(t);
        }
    }
    for el in doc.select(&sel_linhas) {
        if el.value().name() == "tr" || el.value().name() == "td" || el.value().name() == "th" {
            continue;
        }
        // Só elementos "folha" de texto, para não repetir blocos inteiros.
        let tem_filho_bloco = el.children().any(|c| c.value().as_element().is_some_and(|e| matches!(e.name(), "div" | "p" | "table" | "tr" | "li" | "ul")));
        if tem_filho_bloco {
            continue;
        }
        let t = el.text().collect::<Vec<_>>().join(" ");
        let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
        if !t.is_empty() && !linhas.contains(&t) {
            linhas.push(t);
        }
    }
    linhas.join("\n")
}

fn pede_captcha(html_norm: &str) -> bool {
    ["G-RECAPTCHA", "RECAPTCHA", "H-CAPTCHA", "HCAPTCHA", "CAPTCHA", "CF-TURNSTILE", "DIGITE OS CARACTERES"]
        .iter()
        .any(|m| html_norm.contains(m))
}

fn situacao(texto_norm: &str) -> Option<String> {
    for l in texto_norm.lines() {
        if !(l.contains("SITUACAO") || l.contains("STATUS")) {
            continue;
        }
        for (m, nome) in [("CANCELAD", "Cancelada"), ("DENEGAD", "Denegada"), ("INUTILIZAD", "Inutilizada"), ("AUTORIZAD", "Autorizada"), ("SUBSTITUID", "Substituída")] {
            if l.contains(m) {
                return Some(nome.to_string());
            }
        }
    }
    None
}

/// Lê a página pública oficial já baixada.
/// Endereço do emitente: no leiaute padrão, o bloco de texto depois do CNPJ.
fn endereco_da_pagina(html: &str) -> Option<String> {
    let doc = Html::parse_document(html);
    let sel = Selector::parse(".txtCenter .text, #conteudo .text, .text").ok()?;
    let textos: Vec<String> = doc.select(&sel).map(|e| e.text().collect::<Vec<_>>().join(" ").split_whitespace().collect::<Vec<_>>().join(" ")).collect();
    let i = textos.iter().position(|t| normalizar(t).contains("CNPJ"))?;
    textos.get(i + 1).filter(|t| t.chars().filter(|c| c.is_alphabetic()).count() >= 5 && !normalizar(t).contains("CNPJ")).cloned()
}

fn protocolo(texto_norm: &str) -> Option<(String, Option<String>)> {
    let re = regex::Regex::new(r"PROTOCOLO( DE AUTORIZACAO)?:?\s*(\d{15})\s*(?:-\s*)?(\d{2}/\d{2}/\d{4}\s+\d{2}:\d{2}(?::\d{2})?)?").ok()?;
    let c = re.captures(texto_norm)?;
    let data = c.get(3).map(|d| d.as_str().split_whitespace().collect::<Vec<_>>().join(" ")).or_else(|| {
        regex::Regex::new(r"DATA DE AUTORIZACAO:?\s*(\d{2}/\d{2}/\d{4}\s+\d{2}:\d{2}(?::\d{2})?)").ok()?.captures(texto_norm).map(|d| d[1].to_string())
    });
    Some((c[2].to_string(), data))
}

fn inscricao_estadual(texto_norm: &str) -> Option<String> {
    let re = regex::Regex::new(r"(?:INSCRICAO ESTADUAL|\bIE)\s*:?\s*(\d[\d.\-/]{5,})").ok()?;
    re.captures(texto_norm).map(|c| c[1].trim_end_matches(['.', '-', '/']).to_string())
}

fn consumidor(texto_norm: &str) -> Option<String> {
    if texto_norm.contains("CONSUMIDOR NAO IDENTIFICADO") {
        return None;
    }
    let re = regex::Regex::new(r"CONSUMIDOR\s*[-:]?\s*((?:CPF|CNPJ|ID ESTRANGEIRO)\s*:?\s*[\d./\-]{11,18})").ok()?;
    re.captures(texto_norm).map(|c| c[1].to_string())
}

fn tributos(texto_norm: &str) -> Option<rust_decimal::Decimal> {
    let linhas: Vec<&str> = texto_norm.lines().collect();
    let re = regex::Regex::new(r"(\d{1,3}(?:\.\d{3})*,\d{2})").ok()?;
    for (i, l) in linhas.iter().enumerate() {
        if l.contains("TRIBUTOS") && (l.contains("12.741") || l.contains("INCIDENTES") || l.contains("APROX")) {
            let alvo = format!("{} {}", l.split("12.741").last().unwrap_or(l), linhas.get(i + 1).copied().unwrap_or(""));
            if let Some(m) = re.find(&alvo) {
                return crate::dinheiro::parse_dinheiro(m.as_str());
            }
        }
    }
    None
}

/// Razão social do emitente nos leiautes conhecidos das páginas públicas.
fn emitente_da_pagina(html: &str) -> Option<String> {
    let doc = Html::parse_document(html);
    for sel in ["#u20", ".txtTopo", "#conteudo .txtCenter .txtTopo", "#NFe h4", ".NFCCabecalho_SubTitulo", "#lblRazaoSocial", "#emitente .razao"] {
        let Ok(s) = Selector::parse(sel) else { continue };
        if let Some(el) = doc.select(&s).next() {
            let t = el.text().collect::<Vec<_>>().join(" ").split_whitespace().collect::<Vec<_>>().join(" ");
            let n = normalizar(&t);
            if t.chars().filter(|c| c.is_alphabetic()).count() >= 3 && !n.contains("CONSUMIDOR") && !n.contains("DOCUMENTO AUXILIAR") && !n.contains("NOTA FISCAL") {
                return Some(t);
            }
        }
    }
    None
}

pub fn analisar_pagina(html: &str, url: &str, chave_esperada: Option<&str>) -> ResultadoConsulta {
    let texto = html_para_texto(html);
    let norm = normalizar(&texto);
    let chaves = chave::encontrar(&texto);
    let chave_confere = match chave_esperada {
        Some(c) => chaves.iter().any(|k| k.valor == c),
        None => !chaves.is_empty(),
    };
    if !chave_confere {
        if pede_captcha(&normalizar(html)) {
            return ResultadoConsulta::Captcha { url: url.to_string() };
        }
        let detalhe = if chaves.is_empty() {
            "a página oficial não mostrou o documento".to_string()
        } else {
            "a página oficial mostrou outra chave de acesso".to_string()
        };
        return ResultadoConsulta::NaoEncontrado { url: url.to_string(), detalhe };
    }
    let mut dados = extrair(&texto, Origem::Oficial, 100);
    dados.chave = chave_esperada.map(str::to_string).or_else(|| chaves.first().map(|k| k.valor.clone()));
    // Nas páginas padrão (SVRS, PR e várias UFs) a razão social do emitente
    // fica num elemento próprio; ele vale mais que a busca no texto.
    if let Some(nome) = emitente_da_pagina(html) {
        dados.fornecedor = Some(crate::tipos::Campo::novo(nome, Origem::Oficial, 95));
    }
    if dados.valor_total.is_none() {
        return ResultadoConsulta::NaoEncontrado { url: url.to_string(), detalhe: "a página oficial não trouxe o valor total".into() };
    }
    ResultadoConsulta::Encontrado(DadosOficiais {
        url: url.to_string(),
        dados,
        situacao: situacao(&norm),
        chave_confere,
        endereco: endereco_da_pagina(html),
        protocolo: protocolo(&norm).map(|p| p.0),
        autorizado_em: protocolo(&norm).and_then(|p| p.1),
        inscricao_estadual: inscricao_estadual(&norm),
        consumidor: consumidor(&norm),
        tributos: tributos(&norm),
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn so_dominios_fiscais_com_https() {
        assert!(url_autorizada("https://www.fazenda.pr.gov.br/nfce/qrcode?p=1", &[]).is_ok());
        assert!(url_autorizada("https://sat.sef.sc.gov.br/nfce/consulta?p=1", &[]).is_ok());
        assert!(url_autorizada("https://www.nfse.gov.br/ConsultaPublica", &[]).is_ok());
        assert_eq!(url_autorizada("http://www.fazenda.pr.gov.br/nfce", &[]), Err(MotivoBloqueio::SemHttps));
        assert!(matches!(url_autorizada("https://fazenda.pr.gov.br.golpe.com/nfce", &[]), Err(MotivoBloqueio::DominioNaoAutorizado(_))));
        assert!(matches!(url_autorizada("https://evilfazenda.pr.gov.br/", &[]), Err(MotivoBloqueio::DominioNaoAutorizado(_))));
        assert_eq!(url_autorizada("https://200.1.2.3/nfce", &[]), Err(MotivoBloqueio::EnderecoIp));
        assert_eq!(url_autorizada("https://user:x@www.fazenda.pr.gov.br/", &[]), Err(MotivoBloqueio::CredenciaisNaUrl));
        assert_eq!(url_autorizada("https://www.fazenda.pr.gov.br:8443/", &[]), Err(MotivoBloqueio::PortaNaoPadrao));
        // Extra fora de .gov.br é ignorado.
        assert!(url_autorizada("https://notas.exemplo.com/x", &["exemplo.com".into()]).is_err());
        assert!(url_autorizada("https://nfce.sefaz.xx.gov.br/x", &["sefaz.xx.gov.br".into()]).is_ok());
    }

    #[test]
    fn http_vira_https_so_para_dominio_oficial() {
        assert_eq!(https_oficial("http://www.dfe.ms.gov.br/nfce/qrcode?p=1"), "https://www.dfe.ms.gov.br/nfce/qrcode?p=1");
        assert_eq!(https_oficial("http://golpe.com/x"), "http://golpe.com/x");
    }

    #[test]
    fn uf_do_host() {
        let u = Url::parse("https://www.fazenda.pr.gov.br/nfce").unwrap();
        assert_eq!(uf_do_dominio(&u), Some("PR"));
    }

    const CHAVE: &str = "41261200000000000191650010000001231123456780";

    fn pagina(extra: &str) -> String {
        format!(
            r#"<html><body><div id="u20" class="txtTopo">RESTAURANTE SABOR DO OESTE LTDA</div>
            <div class="text">CNPJ: 00.000.000/0001-91</div><div class="text">RUA DAS FLORES, 100, CENTRO, CASCAVEL, PR</div>
            <table id="tabResult"><tr><td><span class="txtTit">BUFFET LIVRE</span><span class="RCod">(Código: 001)</span>
            <span class="Rqtd">Qtde.:2</span><span class="RUN">UN: UN</span><span class="RvlUnit">Vl. Unit.: 54,90</span></td>
            <td><span class="valor">Vl. Total 109,80</span></td></tr></table>
            <div id="totalNota"><div><label>Valor a pagar R$:</label><span class="totalNumb txtMax">109,80</span></div>
            <div><label>Cartão de Débito</label><span class="totalNumb">109,80</span></div></div>
            <div>Emissão: 14/12/2026 12:47:10</div>
            <div>Situação: Autorizada</div><div>Protocolo: 141260000012345 14/12/2026 12:47:15</div><div>Inscrição Estadual: 9111514213</div><div>CONSUMIDOR NÃO IDENTIFICADO</div><div><label>Informação dos Tributos Totais Incidentes (Lei Federal 12.741/2012) R$</label><span>14,19</span></div>
            <span class="chave">4126 1200 0000 0000 0191 6500 1000 0001 2311 2345 6780</span>{extra}</body></html>"#
        )
    }

    #[test]
    fn pagina_oficial_encontrada() {
        let r = analisar_pagina(&pagina(""), "https://www.fazenda.pr.gov.br/nfce/qrcode?p=x", Some(CHAVE));
        let ResultadoConsulta::Encontrado(o) = r else { panic!("esperava encontrado: {r:?}") };
        assert_eq!(o.situacao.as_deref(), Some("Autorizada"));
        assert_eq!(o.dados.valor_total.as_ref().unwrap().valor.to_string(), "109.80");
        assert_eq!(o.dados.itens.len(), 1);
        assert_eq!(o.dados.fornecedor.as_ref().unwrap().valor, "RESTAURANTE SABOR DO OESTE LTDA");
        assert_eq!(o.endereco.as_deref(), Some("RUA DAS FLORES, 100, CENTRO, CASCAVEL, PR"));
        assert_eq!(o.protocolo.as_deref(), Some("141260000012345"));
        assert_eq!(o.autorizado_em.as_deref(), Some("14/12/2026 12:47:15"));
        assert_eq!(o.inscricao_estadual.as_deref(), Some("9111514213"));
        assert_eq!(o.consumidor, None);
        assert_eq!(o.tributos.map(|t| t.to_string()).as_deref(), Some("14.19"));
    }

    #[test]
    fn captcha_nao_e_contornado() {
        let html = r#"<html><body><form><div class="g-recaptcha" data-sitekey="x"></div>Informe a chave</form></body></html>"#;
        assert!(matches!(analisar_pagina(html, "https://x.fazenda.sp.gov.br", Some(CHAVE)), ResultadoConsulta::Captcha { .. }));
    }

    #[test]
    fn outra_chave_nao_confirma() {
        let html = pagina("").replace("2345 6780", "2345 6799");
        let r = analisar_pagina(&html, "https://www.fazenda.pr.gov.br", Some(CHAVE));
        assert!(matches!(r, ResultadoConsulta::NaoEncontrado { .. }));
    }
}

#[cfg(test)]
mod testes_dominios_nfce {
    use super::*;

    /// Endereços de consulta de NFC-e impressos nos cupons de cada UF.
    #[test]
    fn todas_as_ufs() {
        let urls = [
            "https://www.sefaznet.ac.gov.br/nfce/qrcode", "https://www.sefaz.al.gov.br/nfce/qrcode",
            "https://www.sefaz.ap.gov.br/nfce/nfcep.php", "https://sistemas.sefaz.am.gov.br/nfceweb/consultarNFCe.jsp",
            "https://nfe.sefaz.ba.gov.br/servicos/nfce/qrcode.aspx", "https://nfce.sefaz.ce.gov.br/pages/ShowNFCe.html",
            "https://www.fazenda.df.gov.br/nfce/qrcode", "https://app.sefaz.es.gov.br/ConsultaNFCe/qrcode.aspx",
            "https://nfe.sefaz.go.gov.br/nfeweb/sites/nfce/danfeNFCe", "https://www.nfce.sefaz.ma.gov.br/portal/consultarNFCe.jsp",
            "https://portalsped.fazenda.mg.gov.br/portalnfce/sistema/qrcode.xhtml", "https://www.dfe.ms.gov.br/nfce/qrcode",
            "https://www.sefaz.mt.gov.br/nfce/consultanfce", "https://appnfc.sefa.pa.gov.br/portal/view/consultas/nfce/nfceForm.seam",
            "https://www.sefaz.pb.gov.br/nfce", "https://www.receita.pb.gov.br/nfce", "https://nfce.sefaz.pe.gov.br/nfce/consulta",
            "https://www.sefaz.pi.gov.br/nfce/qrcode", "https://www.fazenda.pr.gov.br/nfce/qrcode",
            "https://www4.fazenda.rj.gov.br/consultaNFCe/QRCode", "https://consultadfe.fazenda.rj.gov.br/consultaNFCe/QRCode",
            "https://nfce.set.rn.gov.br/consultarNFCe.aspx", "https://www.nfce.sefin.ro.gov.br/consultanfce/consulta.jsp",
            "https://www.sefaz.rr.gov.br/nfce/servlet/qrcode", "https://www.sefaz.rs.gov.br/NFCE/NFCE-COM.aspx",
            "https://dfe-portal.svrs.rs.gov.br/nfce/qrcode", "https://sat.sef.sc.gov.br/nfce/consulta",
            "https://www.nfce.se.gov.br/nfce/qrcode", "https://www.nfce.fazenda.sp.gov.br/qrcode",
            "https://www.sefaz.to.gov.br/nfce/qrcode", "https://www.nfse.gov.br/consultapublica",
        ];
        for u in urls {
            assert!(url_autorizada(u, &[]).is_ok(), "{u}");
        }
        assert!(url_autorizada("https://sefaz-falsa.com.br/nfce", &[]).is_err());
        assert!(url_autorizada("https://fazenda.pr.gov.br.golpe.com/nfce", &[]).is_err());
    }
}
