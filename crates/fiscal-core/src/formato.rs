//! Formatos aceitos: só PDF, PNG, JPEG e WebP, reconhecidos pela assinatura
//! (magic bytes), nunca pela extensão ou pelo tipo MIME informado.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

/// Tamanho máximo de um arquivo enviado (15 MiB).
pub const TAMANHO_MAXIMO: usize = 15 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Formato {
    Pdf,
    Png,
    Jpeg,
    Webp,
}

impl Formato {
    pub fn mime(&self) -> &'static str {
        match self {
            Formato::Pdf => "application/pdf",
            Formato::Png => "image/png",
            Formato::Jpeg => "image/jpeg",
            Formato::Webp => "image/webp",
        }
    }

    pub fn extensao(&self) -> &'static str {
        match self {
            Formato::Pdf => "pdf",
            Formato::Png => "png",
            Formato::Jpeg => "jpg",
            Formato::Webp => "webp",
        }
    }

    pub fn eh_imagem(&self) -> bool {
        !matches!(self, Formato::Pdf)
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ErroFormato {
    #[error("arquivo vazio")]
    Vazio,
    #[error("arquivo maior que o limite de {limite} bytes ({tamanho} bytes)")]
    MuitoGrande { tamanho: usize, limite: usize },
    #[error("formato não aceito: envie PDF, PNG, JPEG ou WebP")]
    NaoSuportado,
}

/// Identifica o formato pela assinatura do arquivo.
pub fn detectar(bytes: &[u8]) -> Result<Formato, ErroFormato> {
    if bytes.is_empty() {
        return Err(ErroFormato::Vazio);
    }
    if bytes.len() > TAMANHO_MAXIMO {
        return Err(ErroFormato::MuitoGrande { tamanho: bytes.len(), limite: TAMANHO_MAXIMO });
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Ok(Formato::Png);
    }
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return Ok(Formato::Jpeg);
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Ok(Formato::Webp);
    }
    // A especificação permite lixo antes de %PDF- nos primeiros 1024 bytes.
    let inicio = &bytes[..bytes.len().min(1024)];
    if inicio.windows(5).any(|w| w == b"%PDF-") {
        return Ok(Formato::Pdf);
    }
    Err(ErroFormato::NaoSuportado)
}

/// SHA-256 em hexadecimal minúsculo: identifica o arquivo original guardado.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let h = Sha256::digest(bytes);
    h.iter().map(|b| format!("{b:02x}")).collect()
}

/// Avisa quando a extensão do nome não bate com o conteúdo real.
pub fn conferir_extensao(nome: &str, formato: Formato) -> Option<String> {
    let ext = nome.rsplit('.').next()?.to_ascii_lowercase();
    let ok = match formato {
        Formato::Pdf => ext == "pdf",
        Formato::Png => ext == "png",
        Formato::Jpeg => ext == "jpg" || ext == "jpeg" || ext == "jfif",
        Formato::Webp => ext == "webp",
    };
    (!ok && nome.contains('.')).then(|| {
        format!("O arquivo \"{nome}\" tem extensão .{ext}, mas o conteúdo é {}.", formato.extensao().to_uppercase())
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn reconhece_assinaturas() {
        assert_eq!(detectar(b"%PDF-1.7\n..."), Ok(Formato::Pdf));
        assert_eq!(detectar(b"\x89PNG\r\n\x1a\n...."), Ok(Formato::Png));
        assert_eq!(detectar(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 0]), Ok(Formato::Jpeg));
        assert_eq!(detectar(b"RIFF\x00\x00\x00\x00WEBPVP8 "), Ok(Formato::Webp));
    }

    #[test]
    fn recusa_outros() {
        assert_eq!(detectar(b"GIF89a....."), Err(ErroFormato::NaoSuportado));
        assert_eq!(detectar(b"<?xml version"), Err(ErroFormato::NaoSuportado));
        assert_eq!(detectar(b""), Err(ErroFormato::Vazio));
        let grande = vec![0u8; TAMANHO_MAXIMO + 1];
        assert!(matches!(detectar(&grande), Err(ErroFormato::MuitoGrande { .. })));
    }

    #[test]
    fn extensao_trocada() {
        assert!(conferir_extensao("nota.png", Formato::Pdf).is_some());
        assert!(conferir_extensao("nota.JPEG", Formato::Jpeg).is_none());
    }
}
