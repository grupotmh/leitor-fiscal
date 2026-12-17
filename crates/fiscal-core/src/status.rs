//! Os quatro status possíveis do documento lido.
//!
//! Regra de ouro: [`Status::ConfirmadoSefaz`] só sai quando a página pública
//! oficial mostrou o documento com a mesma chave e sem divergência grave.
//! O crate não gera código `cStat` (como o 100, "autorizado o uso") nem afirma
//! autorização por conta própria.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// A página oficial confirmou o documento e os dados conferem.
    ConfirmadoSefaz,
    /// Dados lidos do próprio documento, sem confirmação oficial.
    DadosExtraidos,
    /// A página oficial mostra dados diferentes dos do documento.
    DivergenciaEncontrada,
    /// Faltam dados, há bloqueio ou risco: alguém precisa conferir.
    RevisaoManual,
}

impl Status {
    pub fn descricao(&self) -> &'static str {
        match self {
            Status::ConfirmadoSefaz => "Confirmado na SEFAZ",
            Status::DadosExtraidos => "Dados extraídos",
            Status::DivergenciaEncontrada => "Divergência encontrada",
            Status::RevisaoManual => "Revisão manual necessária",
        }
    }
}
