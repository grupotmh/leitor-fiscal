//! Tipos compartilhados entre os módulos e serializados para o front e o banco.

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

/// Tipo de documento fiscal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TipoDocumento {
    /// Nota Fiscal Eletrônica, modelo 55 (DANFE).
    #[serde(rename = "NF-e")]
    NFe,
    /// Nota Fiscal de Consumidor Eletrônica, modelo 65 (DANFE NFC-e, cupom).
    #[serde(rename = "NFC-e")]
    NFCe,
    /// Nota Fiscal de Serviço Eletrônica (padrão nacional ou municipal).
    #[serde(rename = "NFS-e")]
    NFSe,
}

impl TipoDocumento {
    pub fn nome(&self) -> &'static str {
        match self {
            TipoDocumento::NFe => "NF-e",
            TipoDocumento::NFCe => "NFC-e",
            TipoDocumento::NFSe => "NFS-e",
        }
    }
}

/// Leiaute (formato visual) reconhecido.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Leiaute {
    /// DANFE da NF-e (modelo 55), retrato ou paisagem.
    DanfeNfe,
    /// DANFE NFC-e (cupom), emissão normal.
    DanfeNfce,
    /// DANFE NFC-e emitido em contingência off-line.
    DanfeNfceContingencia,
    /// DANFSe do padrão nacional (chave de 50 posições).
    DanfseNacional,
    /// NFS-e de leiaute municipal (sem chave nacional).
    NfseMunicipal,
    /// Página pública de consulta (SEFAZ ou portal da NFS-e).
    PaginaConsultaOficial,
    /// Cupom ou recibo que se declara não fiscal.
    NaoFiscal,
    Desconhecido,
}

/// De onde veio um dado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origem {
    /// Texto embutido no PDF.
    TextoNativo,
    /// Reconhecimento óptico (Tesseract).
    Ocr,
    /// Conteúdo do QR Code.
    QrCode,
    /// Chave de acesso (CNPJ, número, série e mês vêm dela).
    ChaveAcesso,
    /// Página pública oficial.
    Oficial,
    /// Digitado ou corrigido pelo usuário.
    Usuario,
}

/// Um campo extraído, com a origem e uma confiança de 0 a 100.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Campo<T> {
    pub valor: T,
    pub origem: Origem,
    /// Confiança heurística, de 0 a 100. Não é probabilidade.
    pub confianca: u8,
}

impl<T> Campo<T> {
    pub fn novo(valor: T, origem: Origem, confianca: u8) -> Self {
        Campo { valor, origem, confianca: confianca.min(100) }
    }
}

/// Meio de pagamento, com os códigos `tPag` da NF-e/NFC-e.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FormaPagamento {
    Dinheiro,
    Cheque,
    CartaoCredito,
    CartaoDebito,
    CreditoLoja,
    ValeAlimentacao,
    ValeRefeicao,
    ValePresente,
    ValeCombustivel,
    Boleto,
    Deposito,
    Pix,
    Transferencia,
    SemPagamento,
    Outros,
}

impl FormaPagamento {
    /// Código `tPag` do leiaute da NF-e.
    pub fn codigo_tpag(&self) -> &'static str {
        match self {
            FormaPagamento::Dinheiro => "01",
            FormaPagamento::Cheque => "02",
            FormaPagamento::CartaoCredito => "03",
            FormaPagamento::CartaoDebito => "04",
            FormaPagamento::CreditoLoja => "05",
            FormaPagamento::ValeAlimentacao => "10",
            FormaPagamento::ValeRefeicao => "11",
            FormaPagamento::ValePresente => "12",
            FormaPagamento::ValeCombustivel => "13",
            FormaPagamento::Boleto => "15",
            FormaPagamento::Deposito => "16",
            FormaPagamento::Pix => "17",
            FormaPagamento::Transferencia => "18",
            FormaPagamento::SemPagamento => "90",
            FormaPagamento::Outros => "99",
        }
    }

    pub fn descricao(&self) -> &'static str {
        match self {
            FormaPagamento::Dinheiro => "Dinheiro",
            FormaPagamento::Cheque => "Cheque",
            FormaPagamento::CartaoCredito => "Cartão de crédito",
            FormaPagamento::CartaoDebito => "Cartão de débito",
            FormaPagamento::CreditoLoja => "Crédito loja",
            FormaPagamento::ValeAlimentacao => "Vale-alimentação",
            FormaPagamento::ValeRefeicao => "Vale-refeição",
            FormaPagamento::ValePresente => "Vale-presente",
            FormaPagamento::ValeCombustivel => "Vale-combustível",
            FormaPagamento::Boleto => "Boleto",
            FormaPagamento::Deposito => "Depósito",
            FormaPagamento::Pix => "PIX",
            FormaPagamento::Transferencia => "Transferência",
            FormaPagamento::SemPagamento => "Sem pagamento",
            FormaPagamento::Outros => "Outros",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pagamento {
    pub forma: FormaPagamento,
    pub valor: Option<Decimal>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub descricao: String,
    pub codigo: Option<String>,
    pub quantidade: Option<Decimal>,
    pub unidade: Option<String>,
    pub valor_unitario: Option<Decimal>,
    pub valor_total: Option<Decimal>,
}

/// Dados lidos de um documento (pelo texto, OCR ou página oficial).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DadosDocumento {
    pub fornecedor: Option<Campo<String>>,
    /// CNPJ (ou CPF) do emitente/prestador, só dígitos e letras, sem máscara.
    pub cnpj: Option<Campo<String>>,
    pub numero: Option<Campo<u64>>,
    pub serie: Option<Campo<u32>>,
    /// Data e hora de emissão no formato `AAAA-MM-DD` ou `AAAA-MM-DDTHH:MM[:SS]`.
    pub data_emissao: Option<Campo<String>>,
    pub valor_total: Option<Campo<Decimal>>,
    pub desconto: Option<Campo<Decimal>>,
    pub pagamentos: Vec<Pagamento>,
    pub itens: Vec<Item>,
    /// Chave de acesso encontrada no texto (já validada).
    pub chave: Option<String>,
    pub avisos: Vec<String>,
}
