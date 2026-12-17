//! Busca segura da página pública oficial indicada no QR Code.
//!
//! - Só domínios fiscais oficiais ([`fiscal_core::sefaz::url_autorizada`]),
//!   conferidos também em cada redirecionamento (no máximo 3).
//! - HTTPS com verificação de certificado (rustls + raízes Mozilla). Para
//!   órgãos que usam a cadeia ICP-Brasil, a raiz pode ser adicionada em PEM;
//!   a verificação nunca é desligada.
//! - Tempo limite, corpo limitado a 2 MiB e só respostas HTML/texto.
//! - Sem cookies, sem envio de formulários, sem tentativa de resolver CAPTCHA.

use fiscal_core::sefaz::{self, ResultadoConsulta};
use futures_util::StreamExt;
use std::time::Duration;

pub const LIMITE_CORPO: usize = 2 * 1024 * 1024;
pub const TEMPO_LIMITE: Duration = Duration::from_secs(8);
pub const MAX_REDIRECIONAMENTOS: usize = 3;

#[derive(Debug, Clone, Default)]
pub struct Config {
    /// Domínios oficiais extras (precisam terminar em `.gov.br`).
    pub dominios_extras: Vec<String>,
    /// Certificados raiz adicionais em PEM (ex.: AC Raiz ICP-Brasil).
    pub raizes_pem: Vec<Vec<u8>>,
    pub user_agent: Option<String>,
}

impl Config {
    /// Lê `DOMINIOS_FISCAIS_EXTRAS` (separados por vírgula) e
    /// `RAIZES_ICP_BRASIL_PEM` (conteúdo PEM) do ambiente.
    pub fn do_ambiente() -> Self {
        let dominios_extras = std::env::var("DOMINIOS_FISCAIS_EXTRAS")
            .unwrap_or_default()
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let raizes_pem = std::env::var("RAIZES_ICP_BRASIL_PEM").ok().filter(|s| !s.trim().is_empty()).map(|s| vec![s.into_bytes()]).unwrap_or_default();
        Config { dominios_extras, raizes_pem, user_agent: None }
    }
}

fn cliente(cfg: &Config) -> Result<reqwest::Client, String> {
    let mut b = reqwest::Client::builder()
        .use_rustls_tls()
        .https_only(true)
        .min_tls_version(reqwest::tls::Version::TLS_1_2)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(TEMPO_LIMITE)
        .connect_timeout(Duration::from_secs(4))
        .user_agent(cfg.user_agent.clone().unwrap_or_else(|| format!("leitor-fiscal/{} (consulta publica de documento fiscal)", env!("CARGO_PKG_VERSION"))));
    for pem in &cfg.raizes_pem {
        for cert in reqwest::Certificate::from_pem_bundle(pem).map_err(|e| format!("certificado raiz inválido: {e}"))? {
            b = b.add_root_certificate(cert);
        }
    }
    b.build().map_err(|e| format!("não consegui preparar a conexão segura: {e}"))
}

/// Consulta a URL oficial e interpreta a página.
pub async fn consultar(url: &str, chave_esperada: Option<&str>, cfg: &Config) -> ResultadoConsulta {
    let u = match sefaz::url_autorizada(url, &cfg.dominios_extras) {
        Ok(u) => u,
        Err(m) => return ResultadoConsulta::Indisponivel { detalhe: format!("consulta bloqueada: {m}") },
    };
    let cli = match cliente(cfg) {
        Ok(c) => c,
        Err(e) => return ResultadoConsulta::Indisponivel { detalhe: e },
    };
    // Redirecionamentos seguidos à mão: cada destino é conferido na lista de
    // domínios oficiais; "http://" de um domínio oficial vira "https://".
    let mut atual = u;
    let mut resp = None;
    for _ in 0..=MAX_REDIRECIONAMENTOS {
        let r = match cli.get(atual.clone()).header("Accept", "text/html,application/xhtml+xml").header("Accept-Language", "pt-BR,pt;q=0.9").send().await {
            Ok(r) => r,
            Err(e) => {
                let detalhe = if e.is_timeout() {
                    "a SEFAZ não respondeu a tempo".to_string()
                } else if e.is_connect() {
                    format!("não foi possível conectar com segurança a {}", atual.host_str().unwrap_or("?"))
                } else {
                    format!("falha na consulta: {e}")
                };
                return ResultadoConsulta::Indisponivel { detalhe };
            }
        };
        if !r.status().is_redirection() {
            resp = Some(r);
            break;
        }
        let Some(destino) = r.headers().get(reqwest::header::LOCATION).and_then(|v| v.to_str().ok()).and_then(|l| atual.join(l).ok()) else {
            return ResultadoConsulta::Indisponivel { detalhe: "redirecionamento sem destino".into() };
        };
        let destino = sefaz::https_oficial(destino.as_str());
        match sefaz::url_autorizada(&destino, &cfg.dominios_extras) {
            Ok(d) => atual = d,
            Err(_) => {
                let host = reqwest::Url::parse(&destino).ok().and_then(|d| d.host_str().map(String::from)).unwrap_or(destino);
                return ResultadoConsulta::Indisponivel { detalhe: format!("a página tentou redirecionar para fora dos domínios oficiais ({host})") };
            }
        }
    }
    let Some(resp) = resp else {
        return ResultadoConsulta::Indisponivel { detalhe: "redirecionamentos demais".into() };
    };
    let final_url = resp.url().to_string();
    if sefaz::url_autorizada(&final_url, &cfg.dominios_extras).is_err() {
        return ResultadoConsulta::Indisponivel { detalhe: "resposta veio de fora dos domínios oficiais".into() };
    }
    let status = resp.status();
    if !status.is_success() {
        return ResultadoConsulta::Indisponivel { detalhe: format!("o site oficial respondeu HTTP {}", status.as_u16()) };
    }
    let tipo = resp.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("").to_ascii_lowercase();
    if !(tipo.is_empty() || tipo.contains("html") || tipo.contains("text") || tipo.contains("xml")) {
        return ResultadoConsulta::Indisponivel { detalhe: format!("resposta inesperada ({tipo})") };
    }
    if resp.content_length().is_some_and(|n| n as usize > LIMITE_CORPO) {
        return ResultadoConsulta::Indisponivel { detalhe: "página oficial grande demais".into() };
    }
    let mut corpo: Vec<u8> = Vec::new();
    let mut fluxo = resp.bytes_stream();
    while let Some(parte) = fluxo.next().await {
        match parte {
            Ok(b) => {
                if corpo.len() + b.len() > LIMITE_CORPO {
                    return ResultadoConsulta::Indisponivel { detalhe: "página oficial grande demais".into() };
                }
                corpo.extend_from_slice(&b);
            }
            Err(e) => return ResultadoConsulta::Indisponivel { detalhe: format!("conexão interrompida: {e}") },
        }
    }
    let html = decodificar(&corpo, &tipo);
    sefaz::analisar_pagina(&html, &final_url, chave_esperada)
}

/// UTF-8 ou ISO-8859-1 (ainda comum em portais estaduais).
fn decodificar(b: &[u8], content_type: &str) -> String {
    if content_type.contains("8859-1") || content_type.contains("latin1") || content_type.contains("windows-1252") {
        return b.iter().map(|&c| c as char).collect();
    }
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => b.iter().map(|&c| c as char).collect(),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[tokio::test]
    async fn bloqueia_dominio_nao_oficial_sem_rede() {
        let r = consultar("https://exemplo.com/nfce?p=1", None, &Config::default()).await;
        assert!(matches!(r, ResultadoConsulta::Indisponivel { ref detalhe } if detalhe.contains("bloqueada")), "{r:?}");
        let r = consultar("http://www.fazenda.pr.gov.br/nfce", None, &Config::default()).await;
        assert!(matches!(r, ResultadoConsulta::Indisponivel { .. }));
    }

    #[test]
    fn latin1() {
        assert_eq!(decodificar(&[0x45, 0x6d, 0x69, 0x73, 0x73, 0xe3, 0x6f], "text/html; charset=ISO-8859-1"), "Emissão");
    }
}
