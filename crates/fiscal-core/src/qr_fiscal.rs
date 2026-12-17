//! Interpretação do conteúdo de QR Codes fiscais.
//!
//! - NFC-e versão 2 e 3: `...?p=CHAVE|VERSAO|AMBIENTE|...`. Na contingência
//!   off-line, o QR traz também o dia da emissão e o valor total.
//! - NFC-e versão 1 (antiga): parâmetros `chNFe`, `tpAmb`, `vNF`, `dhEmi`...
//! - NFS-e nacional: URL do portal com a chave de 50 posições.

use crate::chave::{self, ChaveAcesso};
use crate::dinheiro::parse_dinheiro;
use crate::tipos::TipoDocumento;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QrFiscal {
    /// Conteúdo bruto do QR Code.
    pub conteudo: String,
    /// URL pública, quando o QR traz uma.
    pub url: Option<String>,
    pub chave: Option<ChaveAcesso>,
    pub tipo: Option<TipoDocumento>,
    /// Versão do QR Code da NFC-e (1, 2 ou 3).
    pub versao: Option<u8>,
    /// Ambiente: 1 = produção, 2 = homologação (teste, sem valor fiscal).
    pub ambiente: Option<u8>,
    /// Só na contingência off-line: dia da emissão e valor total.
    pub dia_emissao: Option<u8>,
    pub valor_total: Option<Decimal>,
}

impl QrFiscal {
    pub fn homologacao(&self) -> bool {
        self.ambiente == Some(2)
    }
}

/// Interpreta o conteúdo de um QR Code. Devolve `None` se não for fiscal.
pub fn interpretar(conteudo: &str) -> Option<QrFiscal> {
    let limpo = crate::qr::limpar(conteudo);
    let conteudo = limpo.as_str();
    let mut q = QrFiscal {
        conteudo: conteudo.to_string(),
        url: None,
        chave: None,
        tipo: None,
        versao: None,
        ambiente: None,
        dia_emissao: None,
        valor_total: None,
    };
    let url = Url::parse(conteudo).ok().filter(|u| u.scheme() == "https" || u.scheme() == "http");
    if let Some(u) = &url {
        q.url = Some(u.to_string());
        let pares: Vec<(String, String)> = u.query_pairs().map(|(k, v)| (k.to_lowercase(), v.into_owned())).collect();
        let pegar = |k: &str| pares.iter().find(|(kk, _)| kk == k).map(|(_, v)| v.clone());
        if let Some(p) = pegar("p") {
            preencher_v2(&mut q, &p);
        } else if let Some(ch) = pegar("chnfe") {
            q.chave = chave::validar(&ch).ok();
            q.versao = Some(1);
            q.ambiente = pegar("tpamb").and_then(|a| a.parse().ok());
            q.valor_total = pegar("vnf").and_then(|v| parse_dinheiro(&v));
        } else if let Some(ch) = pegar("chave").or_else(|| pegar("chacesso")).or_else(|| pegar("chavenfse")) {
            q.chave = chave::validar(&ch).ok();
        }
        if q.chave.is_none() {
            // Chave no caminho da URL ou em qualquer parte do texto.
            q.chave = chave::encontrar(conteudo).into_iter().next();
        }
    } else if conteudo.contains('|') {
        preencher_v2(&mut q, conteudo);
    } else {
        q.chave = chave::validar(conteudo).ok();
    }
    q.tipo = q.chave.as_ref().map(|c| c.tipo).or_else(|| {
        q.url.as_deref().and_then(|u| {
            let h = Url::parse(u).ok()?.host_str()?.to_lowercase();
            if h.ends_with("nfse.gov.br") {
                Some(TipoDocumento::NFSe)
            } else if u.to_lowercase().contains("nfce") {
                Some(TipoDocumento::NFCe)
            } else {
                None
            }
        })
    });
    (q.chave.is_some() || q.tipo.is_some()).then_some(q)
}

fn preencher_v2(q: &mut QrFiscal, p: &str) {
    let partes: Vec<&str> = p.split('|').map(str::trim).collect();
    q.chave = partes.first().and_then(|c| chave::validar(c).ok());
    q.versao = partes.get(1).and_then(|v| v.parse().ok());
    q.ambiente = partes.get(2).and_then(|v| v.parse().ok());
    // Off-line (versão 2): chave|2|amb|dia|vNF|digVal|cIdToken|hash.
    // Off-line (versão 3): chave|3|amb|dia|vNF|tpIdDest|idDest|assinatura.
    let offline = q.chave.as_ref().is_some_and(|c| c.contingencia());
    if offline && partes.len() >= 5 {
        q.dia_emissao = partes[3].parse().ok().filter(|d: &u8| (1..=31).contains(d));
        q.valor_total = parse_dinheiro(partes[4]);
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::str::FromStr;

    const CHAVE: &str = "41261200000000000191650010000001231123456780";

    #[test]
    fn nfce_v2_online() {
        let c = format!("https://www.fazenda.pr.gov.br/nfce/qrcode?p={CHAVE}|2|1|1|ABCDEF0123");
        let q = interpretar(&c).unwrap();
        assert_eq!(q.tipo, Some(TipoDocumento::NFCe));
        assert_eq!(q.chave.unwrap().valor, CHAVE);
        assert_eq!(q.versao, Some(2));
        assert_eq!(q.ambiente, Some(1));
        assert_eq!(q.valor_total, None);
    }

    #[test]
    fn nfce_v2_offline_traz_valor() {
        // tpEmis 9 (contingência off-line) na posição 35.
        let corpo = "4126120000000000019165001000000123912345678";
        let ch = format!("{corpo}{}", chave::dv_mod11(corpo.as_bytes()));
        let c = format!("https://www.fazenda.pr.gov.br/nfce/qrcode?p={ch}|2|1|14|141.68|6a6f|1|HASH");
        let q = interpretar(&c).unwrap();
        assert_eq!(q.dia_emissao, Some(14));
        assert_eq!(q.valor_total, Some(Decimal::from_str("141.68").unwrap()));
    }

    #[test]
    fn homologacao() {
        let c = format!("https://www.fazenda.pr.gov.br/nfce/qrcode?p={CHAVE}|2|2|1|ABC");
        assert!(interpretar(&c).unwrap().homologacao());
    }

    #[test]
    fn versao_1() {
        let c = format!("https://www.sefaz.rs.gov.br/NFCE/NFCE-COM.aspx?chNFe={CHAVE}&nVersao=100&tpAmb=1&vNF=25.00&cHashQRCode=AB");
        let q = interpretar(&c).unwrap();
        assert_eq!(q.versao, Some(1));
        assert_eq!(q.valor_total, Some(Decimal::from_str("25.00").unwrap()));
    }

    #[test]
    fn nao_fiscal() {
        assert!(interpretar("https://exemplo.com/promo").is_none());
        assert!(interpretar("WIFI:S:loja;T:WPA;P:123;;").is_none());
    }
}
