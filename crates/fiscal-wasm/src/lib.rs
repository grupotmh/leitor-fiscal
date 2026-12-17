//! Ponte WebAssembly do leitor fiscal. Todas as funções recebem bytes ou JSON
//! e devolvem JSON (texto), para o JavaScript usar com `JSON.parse`.
//!
//! Compilar: `wasm-pack build crates/fiscal-wasm --target web --release --out-dir ../../web/pkg`

use fiscal_core::{chave, formato, pdf, pipeline, qr, sefaz};
use wasm_bindgen::prelude::*;

fn json<T: serde::Serialize>(v: &T) -> Result<String, JsValue> {
    serde_json::to_string(v).map_err(|e| JsValue::from_str(&e.to_string()))
}

fn erro(e: impl std::fmt::Display) -> JsValue {
    JsValue::from_str(&e.to_string())
}

/// `{formato, mime, tamanho, sha256}` ou erro se não for PDF/PNG/JPEG/WebP.
#[wasm_bindgen]
pub fn detectar_formato(bytes: &[u8]) -> Result<String, JsValue> {
    let f = formato::detectar(bytes).map_err(erro)?;
    json(&serde_json::json!({ "formato": f, "mime": f.mime(), "tamanho": bytes.len(), "sha256": formato::sha256_hex(bytes) }))
}

/// Texto nativo do PDF, por página, com a indicação de quais precisam de OCR.
#[wasm_bindgen]
pub fn texto_pdf(bytes: &[u8]) -> Result<String, JsValue> {
    json(&pdf::extrair_texto(bytes).map_err(erro)?)
}

/// QR Codes de uma imagem PNG, JPEG ou WebP.
#[wasm_bindgen]
pub fn ler_qr(bytes: &[u8]) -> Result<String, JsValue> {
    json(&qr::ler_de_bytes(bytes).map_err(erro)?)
}

/// QR Codes de um `ImageData` de canvas (RGBA), sem recodificar em PNG.
#[wasm_bindgen]
pub fn ler_qr_rgba(rgba: &[u8], largura: u32, altura: u32) -> Result<String, JsValue> {
    let img = image::RgbaImage::from_raw(largura, altura, rgba.to_vec()).ok_or_else(|| erro("dimensões não batem com os pixels"))?;
    json(&qr::ler(&image::DynamicImage::ImageRgba8(img)))
}

/// Leitura rápida de um quadro da câmera (RGBA), uma variação por chamada.
#[wasm_bindgen]
pub fn ler_qr_quadro(rgba: &[u8], largura: u32, altura: u32, variante: u8) -> Result<String, JsValue> {
    let img = image::RgbaImage::from_raw(largura, altura, rgba.to_vec()).ok_or_else(|| erro("dimensões não batem com os pixels"))?;
    json(&qr::ler_rapido(&image::DynamicImage::ImageRgba8(img), variante))
}

/// Valida uma chave de acesso (NF-e, NFC-e ou NFS-e nacional).
#[wasm_bindgen]
pub fn validar_chave(texto: &str) -> Result<String, JsValue> {
    json(&chave::validar(texto).map_err(erro)?)
}

/// `true` se a URL é de domínio fiscal oficial e pode ir para a consulta.
#[wasm_bindgen]
pub fn url_autorizada(url: &str) -> bool {
    sefaz::url_autorizada(url, &[]).is_ok()
}

/// Junta textos, QR Codes, consulta oficial e duplicidade e decide o status.
/// Recebe e devolve JSON (`EntradaConsolidacao` → `Resultado`).
#[wasm_bindgen]
pub fn consolidar(entrada_json: &str) -> Result<String, JsValue> {
    let e: pipeline::EntradaConsolidacao = serde_json::from_str(entrada_json).map_err(|e| erro(format!("entrada inválida: {e}")))?;
    json(&pipeline::consolidar(e))
}
