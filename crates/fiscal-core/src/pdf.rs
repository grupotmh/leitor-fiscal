//! Texto nativo de PDFs com `lopdf` (Rust puro, roda em WebAssembly).
//!
//! Quando o PDF é escaneado ou usa fontes sem mapa de caracteres, o texto
//! nativo sai vazio ou ilegível. Nesse caso a página precisa virar imagem
//! (pdf.js no navegador, `pdftoppm` na linha de comando) e passar por OCR.
//! A conversão em imagem também é necessária para ler o QR Code, que no PDF
//! é desenho ou figura, não texto.

use crate::texto::texto_util;
use serde::{Deserialize, Serialize};

/// Máximo de páginas lidas por documento.
pub const MAX_PAGINAS: usize = 10;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaginaPdf {
    pub numero: u32,
    pub texto: String,
    /// `true` quando o texto nativo é legível e dispensa OCR.
    pub texto_util: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextoPdf {
    pub total_paginas: usize,
    pub paginas: Vec<PaginaPdf>,
}

impl TextoPdf {
    /// Páginas que precisam de OCR.
    pub fn paginas_sem_texto(&self) -> Vec<u32> {
        self.paginas.iter().filter(|p| !p.texto_util).map(|p| p.numero).collect()
    }

    pub fn texto_completo(&self) -> String {
        self.paginas.iter().filter(|p| p.texto_util).map(|p| p.texto.as_str()).collect::<Vec<_>>().join("\n")
    }
}

/// Extrai o texto nativo das primeiras [`MAX_PAGINAS`] páginas.
pub fn extrair_texto(bytes: &[u8]) -> Result<TextoPdf, String> {
    let doc = lopdf::Document::load_mem(bytes).map_err(|e| format!("PDF inválido ou corrompido: {e}"))?;
    if doc.is_encrypted() {
        return Err("PDF protegido por senha: envie uma versão sem senha ou uma foto da nota.".into());
    }
    let paginas_doc = doc.get_pages();
    let mut paginas = Vec::new();
    for (&numero, _) in paginas_doc.iter().take(MAX_PAGINAS) {
        let texto = doc.extract_text(&[numero]).unwrap_or_default();
        let texto = limpar(&texto);
        let util = texto_util(&texto);
        paginas.push(PaginaPdf { numero, texto, texto_util: util });
    }
    Ok(TextoPdf { total_paginas: paginas_doc.len(), paginas })
}

fn limpar(t: &str) -> String {
    t.replace('\u{0}', "")
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}
