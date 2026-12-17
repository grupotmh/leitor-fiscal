//! Comparação entre os dados lidos do documento e os dados oficiais.

use crate::dinheiro::formatar_brl;
use crate::tipos::DadosDocumento;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Divergencia {
    pub campo: String,
    pub no_documento: String,
    pub oficial: String,
    /// Divergência grave impede a confirmação (valor, CNPJ, número, chave, data).
    pub grave: bool,
}

/// Compara campo a campo. Só compara o que existe dos dois lados.
pub fn comparar(doc: &DadosDocumento, oficial: &DadosDocumento) -> Vec<Divergencia> {
    let mut out = Vec::new();
    let mut dif = |campo: &str, a: String, b: String, grave: bool| {
        out.push(Divergencia { campo: campo.into(), no_documento: a, oficial: b, grave });
    };
    if let (Some(a), Some(b)) = (&doc.chave, &oficial.chave) {
        if a != b {
            dif("chave de acesso", a.clone(), b.clone(), true);
        }
    }
    if let (Some(a), Some(b)) = (&doc.cnpj, &oficial.cnpj) {
        if a.valor != b.valor {
            dif("CNPJ do emitente", a.valor.clone(), b.valor.clone(), true);
        }
    }
    if let (Some(a), Some(b)) = (&doc.numero, &oficial.numero) {
        if a.valor != b.valor {
            dif("número", a.valor.to_string(), b.valor.to_string(), true);
        }
    }
    if let (Some(a), Some(b)) = (&doc.serie, &oficial.serie) {
        if a.valor != b.valor {
            dif("série", a.valor.to_string(), b.valor.to_string(), false);
        }
    }
    if let (Some(a), Some(b)) = (&doc.data_emissao, &oficial.data_emissao) {
        let (da, db) = (&a.valor[..a.valor.len().min(10)], &b.valor[..b.valor.len().min(10)]);
        if da != db {
            dif("data de emissão", da.to_string(), db.to_string(), true);
        }
    }
    if let (Some(a), Some(b)) = (&doc.valor_total, &oficial.valor_total) {
        if a.valor != b.valor {
            dif("valor total", formatar_brl(a.valor), formatar_brl(b.valor), true);
        }
    }
    if let (Some(a), Some(b)) = (&doc.desconto, &oficial.desconto) {
        if a.valor != b.valor {
            dif("desconto", formatar_brl(a.valor), formatar_brl(b.valor), false);
        }
    }
    if !doc.itens.is_empty() && !oficial.itens.is_empty() && doc.itens.len() != oficial.itens.len() {
        dif("quantidade de itens", doc.itens.len().to_string(), oficial.itens.len().to_string(), false);
    }
    out
}
