//! Função Netlify `consulta-fiscal`.
//!
//! `POST /.netlify/functions/consulta-fiscal` com corpo
//! `{"url": "<URL do QR Code>", "chave": "<chave de acesso>"}` e cabeçalho
//! `Authorization: Bearer <token de sessão do Supabase>`.
//!
//! Responde `{"consulta": ResultadoConsulta, "confirmacao": ... | null}`.
//! A `confirmacao` só existe quando a página oficial mostrou o documento com a
//! mesma chave; é assinada (HMAC-SHA256 com `CONSULTA_HMAC_SECRET`) e o banco
//! só aceita o status "confirmado na SEFAZ" com essa assinatura válida.
//!
//! A função:
//! - só atende usuário logado no Supabase (confere o token no próprio Supabase);
//! - só consulta domínios fiscais oficiais, por HTTPS com certificado válido;
//! - não contorna CAPTCHA, não envia formulários e não guarda cookies;
//! - nunca devolve "autorizado" sem a página oficial mostrar a mesma chave.
//!
//! Variáveis de ambiente: `SUPABASE_URL`, `SUPABASE_ANON_KEY`, `CONSULTA_HMAC_SECRET`,
//! `ORIGEM_PERMITIDA` (ex.: `https://portal.seudominio.com.br`), `PERMITIR_SEM_LOGIN=true`
//! (só para a demonstração, sem Supabase), e opcionais
//! `DOMINIOS_FISCAIS_EXTRAS` e `RAIZES_ICP_BRASIL_PEM`.

use aws_lambda_events::encodings::Body;
use aws_lambda_events::event::apigw::ApiGatewayProxyResponse;
use fiscal_core::sefaz::{self, ResultadoConsulta};
use http::{HeaderMap, HeaderName, HeaderValue};
use lambda_runtime::{service_fn, Error, LambdaEvent};
use hmac::{Hmac, Mac};
use serde::Deserialize;
use sha2::Sha256;

#[derive(Deserialize)]
struct Pedido {
    url: String,
    chave: Option<String>,
}

fn cabecalhos() -> HeaderMap {
    let mut h = HeaderMap::new();
    let origem = std::env::var("ORIGEM_PERMITIDA").unwrap_or_default();
    if !origem.is_empty() {
        if let Ok(v) = HeaderValue::from_str(&origem) {
            h.insert("access-control-allow-origin", v);
        }
    }
    h.insert("access-control-allow-methods", HeaderValue::from_static("POST, OPTIONS"));
    h.insert("access-control-allow-headers", HeaderValue::from_static("authorization, content-type"));
    h.insert("content-type", HeaderValue::from_static("application/json; charset=utf-8"));
    h.insert("cache-control", HeaderValue::from_static("no-store"));
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    h
}

fn resposta(status: i64, corpo: serde_json::Value) -> ApiGatewayProxyResponse {
    ApiGatewayProxyResponse {
        status_code: status,
        headers: cabecalhos(),
        multi_value_headers: HeaderMap::new(),
        body: Some(Body::Text(corpo.to_string())),
        is_base64_encoded: false,
    }
}

fn erro(status: i64, msg: &str) -> ApiGatewayProxyResponse {
    resposta(status, serde_json::json!({ "erro": msg }))
}

/// Confere o token do usuário no Supabase Auth (`GET /auth/v1/user`).
async fn usuario_valido(headers: &HeaderMap) -> Result<(), &'static str> {
    let token = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .filter(|t| t.len() > 20)
        .ok_or("faça login para consultar")?;
    let (Ok(base), Ok(anon)) = (std::env::var("SUPABASE_URL"), std::env::var("SUPABASE_ANON_KEY")) else {
        return Err("função sem configuração do Supabase");
    };
    let r = reqwest::Client::new()
        .get(format!("{}/auth/v1/user", base.trim_end_matches('/')))
        .header("apikey", anon)
        .bearer_auth(token)
        .timeout(std::time::Duration::from_secs(5))
        .send()
        .await
        .map_err(|_| "não foi possível validar o login")?;
    if r.status().is_success() {
        Ok(())
    } else {
        Err("sessão inválida ou expirada")
    }
}

/// Data e hora UTC no formato `AAAA-MM-DDTHH:MM:SSZ`, sem dependências.
fn agora_utc() -> String {
    let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
    let (dias, resto) = (s.div_euclid(86_400), s.rem_euclid(86_400));
    // Algoritmo de Howard Hinnant (dias desde 1970 → data civil).
    let z = dias + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let a = yoe + era * 400 + i64::from(m <= 2);
    format!("{a:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", resto / 3600, resto / 60 % 60, resto % 60)
}

/// Confirmação assinada, conferida pelo gatilho do banco.
fn confirmacao(r: &ResultadoConsulta) -> Option<serde_json::Value> {
    let ResultadoConsulta::Encontrado(o) = r else { return None };
    let chave = o.dados.chave.clone()?;
    let valor = format!("{:.2}", o.dados.valor_total.as_ref()?.valor);
    let situacao = o.situacao.clone().unwrap_or_default();
    let quando = agora_utc();
    let segredo = std::env::var("CONSULTA_HMAC_SECRET").ok().filter(|s| s.len() >= 32)?;
    let mut mac = Hmac::<Sha256>::new_from_slice(segredo.as_bytes()).ok()?;
    mac.update(format!("{chave}|{valor}|{situacao}|{quando}").as_bytes());
    let assinatura: String = mac.finalize().into_bytes().iter().map(|b| format!("{b:02x}")).collect();
    Some(serde_json::json!({
        "chave": chave, "valor_total": valor, "situacao": situacao, "consultado_em": quando,
        "url": o.url, "assinatura": assinatura
    }))
}

/// Lê o evento de forma tolerante: a Netlify manda um formato parecido com o
/// do API Gateway, mas nem sempre com todos os campos.
fn ler_evento(v: &serde_json::Value) -> (String, HeaderMap, String) {
    let metodo = v.get("httpMethod").or_else(|| v.pointer("/requestContext/http/method"))
        .and_then(|m| m.as_str()).unwrap_or("").to_ascii_uppercase();
    let mut h = HeaderMap::new();
    if let Some(obj) = v.get("headers").and_then(|x| x.as_object()) {
        for (k, val) in obj {
            if let (Ok(n), Some(Ok(hv))) = (HeaderName::from_bytes(k.to_ascii_lowercase().as_bytes()), val.as_str().map(HeaderValue::from_str)) {
                h.insert(n, hv);
            }
        }
    }
    let mut corpo = v.get("body").and_then(|b| b.as_str()).unwrap_or("").to_string();
    if v.get("isBase64Encoded").and_then(|b| b.as_bool()).unwrap_or(false) {
        corpo = base64_decodificar(&corpo).unwrap_or_default();
    }
    (metodo, h, corpo)
}

fn base64_decodificar(s: &str) -> Option<String> {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::new();
    let (mut acc, mut bits) = (0u32, 0);
    for c in s.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=') {
        let i = T.iter().position(|&x| x == c)? as u32;
        acc = (acc << 6) | i;
        bits += 6;
        if bits >= 8 { bits -= 8; out.push((acc >> bits) as u8); acc &= (1 << bits) - 1; }
    }
    String::from_utf8(out).ok()
}

async fn tratar(evento: LambdaEvent<serde_json::Value>) -> Result<ApiGatewayProxyResponse, Error> {
    let (metodo, headers, corpo) = ler_evento(&evento.payload);
    if metodo == "OPTIONS" {
        return Ok(resposta(204, serde_json::json!({})));
    }
    if metodo != "POST" {
        return Ok(erro(405, "use POST"));
    }
    // Modo demonstração: sem Supabase configurado e com PERMITIR_SEM_LOGIN=true,
    // a consulta é aberta (continua restrita aos domínios fiscais oficiais).
    let demo = std::env::var("SUPABASE_URL").is_err() && std::env::var("PERMITIR_SEM_LOGIN").is_ok_and(|v| v == "true");
    if !demo {
        if let Err(m) = usuario_valido(&headers).await {
            return Ok(erro(401, m));
        }
    }
    if corpo.len() > 8 * 1024 {
        return Ok(erro(413, "pedido grande demais"));
    }
    let pedido: Pedido = match serde_json::from_str(&corpo) {
        Ok(p) => p,
        Err(_) => return Ok(erro(400, "envie {\"url\": ..., \"chave\": ...}")),
    };
    let cfg = fiscal_consulta::Config::do_ambiente();
    if let Err(m) = sefaz::url_autorizada(&pedido.url, &cfg.dominios_extras) {
        let r = ResultadoConsulta::Indisponivel { detalhe: format!("consulta bloqueada: {m}") };
        return Ok(resposta(200, serde_json::json!({ "consulta": r, "confirmacao": null })));
    }
    let chave = pedido.chave.as_deref().and_then(|c| fiscal_core::chave::validar(c).ok()).map(|c| c.valor);
    let r = fiscal_consulta::consultar(&pedido.url, chave.as_deref(), &cfg).await;
    let conf = confirmacao(&r);
    Ok(resposta(200, serde_json::json!({ "consulta": r, "confirmacao": conf })))
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    lambda_runtime::run(service_fn(tratar)).await
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn evento_netlify() {
        let v = serde_json::json!({"httpMethod":"POST","headers":{"Content-Type":"application/json"},
            "body":"eyJ1cmwiOiJ4In0=","isBase64Encoded":true});
        let (m, h, c) = ler_evento(&v);
        assert_eq!(m, "POST");
        assert!(h.contains_key("content-type"));
        assert_eq!(c, "{\"url\":\"x\"}");
        let (m, _, c) = ler_evento(&serde_json::json!({"httpMethod":"GET"}));
        assert_eq!((m.as_str(), c.as_str()), ("GET", ""));
    }

    #[test]
    fn data_utc() {
        let t = agora_utc();
        assert_eq!(t.len(), 20);
        assert!(t.starts_with("20") && t.ends_with('Z'));
    }

    #[test]
    fn assinatura_igual_ao_banco() {
        // Mesmo cálculo do gatilho validar_status_documento (pgcrypto hmac sha256).
        let mut mac = Hmac::<Sha256>::new_from_slice(b"segredo-de-teste-com-mais-de-32-caracteres").unwrap();
        mac.update(b"42261200000000000353650010000045671876543211|141.68|Autorizada|2026-12-17T18:00:00Z");
        let hex: String = mac.finalize().into_bytes().iter().map(|b| format!("{b:02x}")).collect();
        // Valor conferido com openssl e com encode(hmac(...)) do Postgres.
        assert_eq!(hex, "98beb706e3dab2366a9a5c5a78ac57745c0e1686eaf28e3390f2fec27e7c12a1");
    }
}
