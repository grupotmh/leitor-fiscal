//! # fiscal-core
//!
//! Núcleo do leitor de documentos fiscais brasileiros usado no lançamento de
//! despesas pelo funcionário. É Rust puro, sem dependências em C, para poder
//! rodar no navegador (WebAssembly), numa função serverless e na linha de
//! comando com o mesmo código.
//!
//! Etapas:
//! 1. [`formato`]: aceita só PDF, PNG, JPEG e WebP, pela assinatura do arquivo.
//! 2. [`pdf`]: extrai o texto nativo do PDF e diz quando é preciso OCR.
//! 3. [`qr`]: detecta e decodifica QR Codes com `rqrr`.
//! 4. O OCR (Tesseract, português) fica fora deste crate, atrás do trait
//!    [`pipeline::Ocr`]: no navegador é o tesseract.js e na linha de comando
//!    é o executável `tesseract`.
//! 5. [`classificar`]: identifica NF-e, NFC-e e NFS-e e o leiaute.
//! 6. [`chave`]: valida a chave de acesso de cada tipo.
//! 7. [`sefaz`]: lista de domínios fiscais autorizados e leitura da página
//!    pública oficial, sem contornar CAPTCHA.
//! 8. [`extrair`]: fornecedor, CNPJ, número, data, total, itens, descontos
//!    e forma de pagamento.
//! 9. [`comparar`]: confronta os dados extraídos com os oficiais.
//! 10. [`status`]: decide entre confirmado na SEFAZ, dados extraídos,
//!     divergência encontrada e revisão manual.
//!
//! Valores monetários são sempre [`rust_decimal::Decimal`], nunca `f64`.
//! O crate nunca produz código de status 100 nem afirma que um documento está
//! autorizado sem confirmação oficial: a situação oficial só existe quando foi
//! lida da página da SEFAZ ou da prefeitura.

pub mod chave;
pub mod classificar;
pub mod comparar;
pub mod dinheiro;
pub mod extrair;
pub mod formato;
pub mod pdf;
pub mod pipeline;
pub mod qr;
pub mod qr_fiscal;
pub mod sefaz;
pub mod status;
pub mod texto;
pub mod tipos;

pub use pipeline::{consolidar, EntradaConsolidacao, Resultado};
pub use status::Status;
pub use tipos::*;
