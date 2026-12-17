//! Identificação do tipo de documento (NF-e, NFC-e, NFS-e) e do leiaute.
//!
//! A chave de acesso válida decide o tipo. Sem chave, valem o domínio do QR
//! Code e, por último, as expressões obrigatórias impressas no documento.

use crate::chave::ChaveAcesso;
use crate::qr_fiscal::QrFiscal;
use crate::texto::normalizar;
use crate::tipos::{Leiaute, TipoDocumento};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Classificacao {
    pub tipo: Option<TipoDocumento>,
    pub leiaute: Leiaute,
    /// Por que foi classificado assim (para mostrar ao financeiro).
    pub motivos: Vec<String>,
    /// O próprio documento se declara não fiscal.
    pub nao_fiscal: bool,
}

pub fn classificar(texto: &str, chave: Option<&ChaveAcesso>, qrs: &[QrFiscal]) -> Classificacao {
    let t = normalizar(texto);
    let mut motivos = Vec::new();
    let nao_fiscal = ["NAO E DOCUMENTO FISCAL", "NAO TEM VALOR FISCAL", "SEM VALOR FISCAL", "CUPOM NAO FISCAL"]
        .iter()
        .any(|m| t.contains(m));

    let tem = |m: &str| t.contains(m);
    let texto_nfce = tem("NFC-E") || tem("NFCE") || tem("NOTA FISCAL DE CONSUMIDOR ELETRONICA") || tem("CONSUMIDOR ELETRONICA");
    let texto_nfse = tem("NFS-E") || tem("NFSE") || tem("DANFSE") || tem("NOTA FISCAL DE SERVICO") || tem("NOTA FISCAL ELETRONICA DE SERVICO");
    let texto_nfe = tem("DANFE") && (tem("DOCUMENTO AUXILIAR DA NOTA FISCAL ELETRONICA") || tem("NF-E")) && !texto_nfce;
    let pagina_oficial = tem("CONSULTA") && (tem("SEFAZ") || tem("SECRETARIA DA FAZENDA") || tem("PORTAL DA NFS-E"));

    let mut tipo = None;
    if let Some(c) = chave {
        tipo = Some(c.tipo);
        motivos.push(format!("Chave de acesso válida de {}.", c.tipo.nome()));
    } else if let Some(q) = qrs.iter().find(|q| q.tipo.is_some()) {
        tipo = q.tipo;
        motivos.push(format!("QR Code de {}.", q.tipo.map(|t| t.nome()).unwrap_or("documento fiscal")));
    } else if texto_nfse {
        tipo = Some(TipoDocumento::NFSe);
        motivos.push("O texto identifica uma nota fiscal de serviço.".into());
    } else if texto_nfce {
        tipo = Some(TipoDocumento::NFCe);
        motivos.push("O texto identifica um DANFE NFC-e.".into());
    } else if texto_nfe {
        tipo = Some(TipoDocumento::NFe);
        motivos.push("O texto identifica um DANFE de NF-e.".into());
    }

    let contingencia = chave.is_some_and(|c| c.contingencia() && c.tipo == TipoDocumento::NFCe)
        || tem("EMITIDA EM CONTINGENCIA")
        || tem("EMISSAO EM CONTINGENCIA");
    let leiaute = match tipo {
        _ if pagina_oficial && chave.is_some() && !tem("DANFE") => Leiaute::PaginaConsultaOficial,
        Some(TipoDocumento::NFCe) if contingencia => Leiaute::DanfeNfceContingencia,
        Some(TipoDocumento::NFCe) => Leiaute::DanfeNfce,
        Some(TipoDocumento::NFe) => Leiaute::DanfeNfe,
        Some(TipoDocumento::NFSe) if chave.is_some() || tem("DANFSE") || tem("NFSE.GOV.BR") => Leiaute::DanfseNacional,
        Some(TipoDocumento::NFSe) => Leiaute::NfseMunicipal,
        None if nao_fiscal => Leiaute::NaoFiscal,
        None => Leiaute::Desconhecido,
    };
    if contingencia && tipo == Some(TipoDocumento::NFCe) {
        motivos.push("NFC-e emitida em contingência: a autorização pode chegar depois.".into());
    }
    Classificacao { tipo, leiaute, motivos, nao_fiscal }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn por_texto() {
        assert_eq!(classificar("DANFE NFC-e - Documento Auxiliar da Nota Fiscal de Consumidor Eletrônica", None, &[]).tipo, Some(TipoDocumento::NFCe));
        assert_eq!(classificar("DANFE\nDOCUMENTO AUXILIAR DA NOTA FISCAL ELETRÔNICA\n0 - ENTRADA 1 - SAÍDA", None, &[]).tipo, Some(TipoDocumento::NFe));
        let s = classificar("PREFEITURA MUNICIPAL\nNOTA FISCAL DE SERVIÇOS ELETRÔNICA - NFS-e", None, &[]);
        assert_eq!(s.tipo, Some(TipoDocumento::NFSe));
        assert_eq!(s.leiaute, Leiaute::NfseMunicipal);
        let r = classificar("LANCHONETE\nTOTAL 44,00\n*** nao e documento fiscal ***", None, &[]);
        assert!(r.nao_fiscal);
        assert_eq!(r.leiaute, Leiaute::NaoFiscal);
    }
}
