//! Chave de acesso: NF-e e NFC-e (44 posições) e NFS-e do padrão nacional
//! (50 posições), com dígito verificador módulo 11.
//!
//! Aceita CNPJ alfanumérico (Receita Federal, IN RFB 2.229/2024): nas posições
//! do CNPJ cada caractere vale `código ASCII − 48`, no cálculo do CNPJ e no
//! dígito da chave.

use crate::texto::so_alfanumerico;
use crate::tipos::TipoDocumento;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChaveAcesso {
    /// A chave sem espaços nem pontuação.
    pub valor: String,
    pub tipo: TipoDocumento,
    pub campos: CamposChave,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "leiaute", rename_all = "snake_case")]
pub enum CamposChave {
    /// NF-e (modelo 55) e NFC-e (modelo 65).
    Dfe {
        codigo_uf: u8,
        uf: String,
        ano: u16,
        mes: u8,
        /// CNPJ do emitente (ou CPF, quando a chave traz `000` + CPF).
        documento_emitente: String,
        emitente_cpf: bool,
        modelo: u8,
        serie: u32,
        numero: u64,
        tipo_emissao: u8,
        codigo_numerico: String,
        digito: u8,
    },
    /// NFS-e do padrão nacional.
    NfseNacional {
        codigo_municipio: String,
        ambiente_gerador: u8,
        tipo_inscricao: u8,
        inscricao_federal: String,
        numero: u64,
        ano: u16,
        mes: u8,
        codigo_numerico: String,
        digito: u8,
    },
}

impl ChaveAcesso {
    pub fn documento_emitente(&self) -> &str {
        match &self.campos {
            CamposChave::Dfe { documento_emitente, .. } => documento_emitente,
            CamposChave::NfseNacional { inscricao_federal, .. } => inscricao_federal,
        }
    }

    pub fn numero(&self) -> u64 {
        match &self.campos {
            CamposChave::Dfe { numero, .. } | CamposChave::NfseNacional { numero, .. } => *numero,
        }
    }

    pub fn serie(&self) -> Option<u32> {
        match &self.campos {
            CamposChave::Dfe { serie, .. } => Some(*serie),
            CamposChave::NfseNacional { .. } => None,
        }
    }

    /// `(ano, mês)` de emissão gravado na chave.
    pub fn ano_mes(&self) -> (u16, u8) {
        match &self.campos {
            CamposChave::Dfe { ano, mes, .. } | CamposChave::NfseNacional { ano, mes, .. } => (*ano, *mes),
        }
    }

    pub fn uf(&self) -> Option<&str> {
        match &self.campos {
            CamposChave::Dfe { uf, .. } => Some(uf),
            CamposChave::NfseNacional { .. } => None,
        }
    }

    pub fn contingencia(&self) -> bool {
        matches!(&self.campos, CamposChave::Dfe { tipo_emissao, .. } if *tipo_emissao != 1)
    }

    /// A chave em grupos de 4, como sai impressa.
    pub fn formatada(&self) -> String {
        self.valor
            .as_bytes()
            .chunks(4)
            .map(|c| std::str::from_utf8(c).unwrap_or(""))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ErroChave {
    #[error("a chave deve ter 44 (NF-e/NFC-e) ou 50 (NFS-e) posições; tem {0}")]
    Tamanho(usize),
    #[error("caractere inválido na posição {0}")]
    Caractere(usize),
    #[error("código de UF {0} não existe")]
    Uf(u8),
    #[error("mês {0} inválido na chave")]
    Mes(u8),
    #[error("modelo {0} não é NF-e (55) nem NFC-e (65)")]
    Modelo(u8),
    #[error("CNPJ/CPF do emitente inválido na chave")]
    Documento,
    #[error("tipo de emissão {0} inválido")]
    TipoEmissao(u8),
    #[error("código do município inválido na chave da NFS-e")]
    Municipio,
    #[error("dígito verificador não confere (esperado {esperado}, encontrado {encontrado})")]
    Digito { esperado: u8, encontrado: u8 },
}

const UFS: &[(u8, &str)] = &[
    (11, "RO"), (12, "AC"), (13, "AM"), (14, "RR"), (15, "PA"), (16, "AP"), (17, "TO"),
    (21, "MA"), (22, "PI"), (23, "CE"), (24, "RN"), (25, "PB"), (26, "PE"), (27, "AL"),
    (28, "SE"), (29, "BA"), (31, "MG"), (32, "ES"), (33, "RJ"), (35, "SP"), (41, "PR"),
    (42, "SC"), (43, "RS"), (50, "MS"), (51, "MT"), (52, "GO"), (53, "DF"),
];

pub fn uf_de_codigo(c: u8) -> Option<&'static str> {
    UFS.iter().find(|(k, _)| *k == c).map(|(_, s)| *s)
}

fn valor_char(c: u8) -> u32 {
    (c as u32).saturating_sub(48)
}

/// Dígito módulo 11 com pesos 2..9 da direita para a esquerda (chave da NF-e).
pub fn dv_mod11(corpo: &[u8]) -> u8 {
    let mut soma = 0u32;
    let mut peso = 2u32;
    for &c in corpo.iter().rev() {
        soma += valor_char(c) * peso;
        peso = if peso == 9 { 2 } else { peso + 1 };
    }
    let r = soma % 11;
    if r < 2 { 0 } else { (11 - r) as u8 }
}

/// Valida CNPJ numérico ou alfanumérico (14 posições, sem máscara).
pub fn cnpj_valido(cnpj: &str) -> bool {
    let b = cnpj.as_bytes();
    if b.len() != 14 {
        return false;
    }
    if !b[..12].iter().all(|c| c.is_ascii_digit() || c.is_ascii_uppercase()) || !b[12..].iter().all(u8::is_ascii_digit) {
        return false;
    }
    if b.iter().all(|&c| c == b[0]) {
        return false;
    }
    let dv = |parte: &[u8], pesos: &[u32]| -> u8 {
        let soma: u32 = parte.iter().zip(pesos).map(|(&c, p)| valor_char(c) * p).sum();
        let r = soma % 11;
        if r < 2 { 0 } else { (11 - r) as u8 }
    };
    let p1 = [5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2];
    let p2 = [6, 5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2];
    dv(&b[..12], &p1) == b[12] - b'0' && dv(&b[..13], &p2) == b[13] - b'0'
}

/// Valida CPF (11 dígitos, sem máscara).
pub fn cpf_valido(cpf: &str) -> bool {
    let b = cpf.as_bytes();
    if b.len() != 11 || !b.iter().all(u8::is_ascii_digit) || b.iter().all(|&c| c == b[0]) {
        return false;
    }
    let dv = |n: usize| -> u8 {
        let soma: u32 = (0..n).map(|i| (b[i] - b'0') as u32 * (n as u32 + 1 - i as u32)).sum();
        let r = (soma * 10) % 11;
        if r == 10 { 0 } else { r as u8 }
    };
    dv(9) == b[9] - b'0' && dv(10) == b[10] - b'0'
}

/// Valida uma chave de acesso (aceita espaços e pontuação no meio).
pub fn validar(entrada: &str) -> Result<ChaveAcesso, ErroChave> {
    let v = so_alfanumerico(entrada);
    match v.len() {
        44 => validar_dfe(v),
        50 => validar_nfse(v),
        n => Err(ErroChave::Tamanho(n)),
    }
}

fn num<T: std::str::FromStr>(s: &str) -> T
where
    T::Err: std::fmt::Debug,
{
    s.parse().expect("já conferido que são dígitos")
}

fn validar_dfe(v: String) -> Result<ChaveAcesso, ErroChave> {
    let b = v.as_bytes();
    for (i, c) in b.iter().enumerate() {
        let no_cnpj = (6..18).contains(&i);
        let ok = c.is_ascii_digit() || (no_cnpj && c.is_ascii_uppercase());
        if !ok {
            return Err(ErroChave::Caractere(i + 1));
        }
    }
    let codigo_uf: u8 = num(&v[0..2]);
    let uf = uf_de_codigo(codigo_uf).ok_or(ErroChave::Uf(codigo_uf))?;
    let ano: u16 = 2000 + num::<u16>(&v[2..4]);
    let mes: u8 = num(&v[4..6]);
    if !(1..=12).contains(&mes) {
        return Err(ErroChave::Mes(mes));
    }
    let doc = &v[6..20];
    let (documento_emitente, emitente_cpf) = if cnpj_valido(doc) {
        (doc.to_string(), false)
    } else if doc.starts_with("000") && cpf_valido(&doc[3..]) {
        (doc[3..].to_string(), true)
    } else {
        return Err(ErroChave::Documento);
    };
    let modelo: u8 = num(&v[20..22]);
    if modelo != 55 && modelo != 65 {
        return Err(ErroChave::Modelo(modelo));
    }
    let tipo_emissao: u8 = num(&v[34..35]);
    if !(1..=9).contains(&tipo_emissao) {
        return Err(ErroChave::TipoEmissao(tipo_emissao));
    }
    let digito = b[43] - b'0';
    let esperado = dv_mod11(&b[..43]);
    if esperado != digito {
        return Err(ErroChave::Digito { esperado, encontrado: digito });
    }
    Ok(ChaveAcesso {
        tipo: if modelo == 55 { TipoDocumento::NFe } else { TipoDocumento::NFCe },
        campos: CamposChave::Dfe {
            codigo_uf,
            uf: uf.to_string(),
            ano,
            mes,
            documento_emitente,
            emitente_cpf,
            modelo,
            serie: num(&v[22..25]),
            numero: num(&v[25..34]),
            tipo_emissao,
            codigo_numerico: v[35..43].to_string(),
            digito,
        },
        valor: v,
    })
}

/// NFS-e do padrão nacional: município (7), ambiente gerador (1), tipo de
/// inscrição (1), inscrição federal (14), número (13), AAMM (4), código
/// numérico (9) e dígito (1), módulo 11.
fn validar_nfse(v: String) -> Result<ChaveAcesso, ErroChave> {
    let b = v.as_bytes();
    for (i, c) in b.iter().enumerate() {
        let na_inscricao = (9..23).contains(&i);
        if !(c.is_ascii_digit() || (na_inscricao && c.is_ascii_uppercase())) {
            return Err(ErroChave::Caractere(i + 1));
        }
    }
    let codigo_municipio = v[0..7].to_string();
    if !(b'1'..=b'5').contains(&b[0]) {
        return Err(ErroChave::Municipio);
    }
    let ambiente_gerador: u8 = num(&v[7..8]);
    let tipo_inscricao: u8 = num(&v[8..9]);
    let insc = &v[9..23];
    let inscricao_federal = match tipo_inscricao {
        1 if insc.starts_with("000") && cpf_valido(&insc[3..]) => insc[3..].to_string(),
        2 if cnpj_valido(insc) => insc.to_string(),
        _ => return Err(ErroChave::Documento),
    };
    let ano: u16 = 2000 + num::<u16>(&v[36..38]);
    let mes: u8 = num(&v[38..40]);
    if !(1..=12).contains(&mes) {
        return Err(ErroChave::Mes(mes));
    }
    let digito = b[49] - b'0';
    let esperado = dv_mod11(&b[..49]);
    if esperado != digito {
        return Err(ErroChave::Digito { esperado, encontrado: digito });
    }
    Ok(ChaveAcesso {
        tipo: TipoDocumento::NFSe,
        campos: CamposChave::NfseNacional {
            codigo_municipio,
            ambiente_gerador,
            tipo_inscricao,
            inscricao_federal,
            numero: num(&v[23..36]),
            ano,
            mes,
            codigo_numerico: v[40..49].to_string(),
            digito,
        },
        valor: v,
    })
}

/// Procura chaves válidas num texto livre (OCR ou PDF), aceitando a chave
/// quebrada em grupos de 4 com espaços ou pontos. Só devolve chaves cujo
/// dígito confere.
pub fn encontrar(texto: &str) -> Vec<ChaveAcesso> {
    let mut achadas: Vec<ChaveAcesso> = Vec::new();
    // Junta sequências de dígitos/letras separadas por um espaço ou ponto.
    let mut seq = String::new();
    let mut seqs = Vec::new();
    let chars: Vec<char> = texto.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if c.is_ascii_alphanumeric() {
            seq.push(c.to_ascii_uppercase());
        } else if (c == ' ' || c == '.' || c == '-') && !seq.is_empty() && chars.get(i + 1).is_some_and(|n| n.is_ascii_alphanumeric()) {
            continue;
        } else if c == '\n' && seq.ends_with(|p: char| p.is_ascii_digit()) && chars.get(i + 1).is_some_and(|n| n.is_ascii_digit()) {
            // Chave impressa em duas linhas.
            continue;
        } else if !seq.is_empty() {
            seqs.push(std::mem::take(&mut seq));
        }
    }
    if !seq.is_empty() {
        seqs.push(seq);
    }
    for s in seqs.iter().filter(|s| s.len() >= 44) {
        if !achadas.is_empty() {
            break;
        }
        let b = s.as_bytes();
        for tam in [50usize, 44] {
            if b.len() < tam {
                continue;
            }
            for ini in 0..=(b.len() - tam) {
                let cand = &s[ini..ini + tam];
                if let Ok(c) = validar(cand) {
                    if !achadas.iter().any(|a| a.valor == c.valor) {
                        achadas.push(c);
                    }
                }
            }
        }
    }
    if achadas.is_empty() {
        // Letras que o OCR confundiu com dígitos (O→0, I→1, S→5...).
        for s in &seqs {
            let d = so_digitos(s);
            if d.len() >= 44 && d.len() * 10 >= s.len() * 9 {
                for ini in 0..=(d.len() - 44) {
                    if let Ok(c) = validar(&d[ini..ini + 44]) {
                        if !achadas.iter().any(|a| a.valor == c.valor) {
                            achadas.push(c);
                        }
                    }
                }
            }
        }
    }
    achadas
}

/// O que o próprio documento mostra fora da chave e serve para conferir uma
/// correção: CNPJ do emitente, série e número.
#[derive(Debug, Clone, Default)]
pub struct Pistas {
    pub cnpj: Option<String>,
    pub serie: Option<u32>,
    pub numero: Option<u64>,
}

/// Recupera a chave de NF-e/NFC-e com UM dígito lido errado, faltando ou
/// sobrando. Só o dígito verificador não basta (quase toda posição teria uma
/// troca que passa), então a correção precisa também bater com CNPJ, série e
/// número impressos na nota, e ser a ÚNICA que passa. Senão, não arrisca.
pub fn recuperar(texto: &str, pistas: &Pistas) -> Option<ChaveAcesso> {
    let (Some(cnpj), Some(serie), Some(numero)) = (pistas.cnpj.as_deref(), pistas.serie, pistas.numero) else { return None };
    let confere = |c: &ChaveAcesso| c.valor.get(6..20) == Some(cnpj) && num::<u32>(&c.valor[22..25]) == serie && num::<u64>(&c.valor[25..34]) == numero;
    let mut seqs = Vec::new();
    let mut seq = String::new();
    let chars: Vec<char> = texto.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if c.is_ascii_alphanumeric() {
            seq.push(c.to_ascii_uppercase());
        } else if matches!(c, ' ' | '.' | '-') && !seq.is_empty() && chars.get(i + 1).is_some_and(|n| n.is_ascii_alphanumeric()) {
            continue;
        } else if !seq.is_empty() {
            seqs.push(std::mem::take(&mut seq));
        }
    }
    if !seq.is_empty() {
        seqs.push(seq);
    }
    let mut achadas: Vec<ChaveAcesso> = Vec::new();
    for s in &seqs {
        let d = so_digitos(s);
        if !(43..=47).contains(&d.len()) || d.len() * 10 < s.len() * 9 {
            continue;
        }
        let b = d.as_bytes();
        let mut tentar = |v: Vec<u8>| {
            if let Ok(c) = validar(&String::from_utf8(v).unwrap_or_default()) {
                if confere(&c) && !achadas.iter().any(|a| a.valor == c.valor) {
                    achadas.push(c);
                }
            }
        };
        match b.len() {
            43 => (0..=43).for_each(|pos| (b'0'..=b'9').for_each(|g| { let mut v = b.to_vec(); v.insert(pos, g); tentar(v) })),
            44 => (0..44).for_each(|pos| (b'0'..=b'9').filter(|g| *g != b[pos]).for_each(|g| { let mut v = b.to_vec(); v[pos] = g; tentar(v) })),
            n => (0..=(n - 45)).for_each(|ini| (0..45).for_each(|pos| { let mut v = b[ini..ini + 45].to_vec(); v.remove(pos); tentar(v) })),
        }
    }
    (achadas.len() == 1).then(|| achadas.remove(0))
}

/// Troca letras que o OCR costuma confundir com dígitos.
fn so_digitos(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'O' | 'D' | 'Q' => '0',
            'I' | 'L' | 'J' => '1',
            'Z' => '2',
            'S' => '5',
            'G' => '6',
            'T' => '7',
            'B' => '8',
            c => c,
        })
        .filter(|c| c.is_ascii_digit())
        .collect()
}

#[cfg(test)]
mod testes_reparo {
    use super::*;

    const CHAVE: &str = "41260303068661000147650020001484551326894968";

    fn pistas() -> Pistas {
        Pistas { cnpj: Some("03068661000147".into()), serie: Some(2), numero: Some(148455) }
    }

    #[test]
    fn letra_no_lugar_de_numero() {
        assert_eq!(encontrar("4126 O303 0686 61000147 6500 2000-1484 5513 2689 4968")[0].valor, CHAVE);
    }

    #[test]
    fn um_digito_errado_faltando_ou_sobrando() {
        assert!(encontrar("4126 0303 0686 6100 0147 6500 2000 1434 5513 2689 4968").is_empty());
        for lida in [
            "4126 0303 0686 6100 0147 6500 2000 1434 5513 2689 4968",
            "4126 0303 0686 6100 0147 6500 2000 148 5513 2689 4968",
            "4126 0303 0686 6100 0147 6500 2000 14884 5513 2689 4968",
            "4126 0303 0636 6100 0147 6500 2000 1484 5513 2689 4968",
        ] {
            assert_eq!(recuperar(lida, &pistas()).map(|c| c.valor).as_deref(), Some(CHAVE), "{lida}");
        }
    }

    #[test]
    fn sem_pistas_ou_ambiguo_nao_arrisca() {
        assert!(recuperar("4126 0303 0686 6100 0147 6500 2000 1434 5513 2689 4968", &Pistas::default()).is_none());
        // Erro no código numérico (não coberto pelas pistas): várias correções possíveis.
        assert!(recuperar("4126 0303 0686 6100 0147 6500 2000 1484 5573 2689 4968", &pistas()).is_none());
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    // Chaves montadas para teste com DV calculado (CNPJ 00.000.000/0001-91).
    const NFCE_PR: &str = "41261200000000000191650010000001231123456780";

    fn montar(corpo43: &str) -> String {
        format!("{corpo43}{}", dv_mod11(corpo43.as_bytes()))
    }

    #[test]
    fn nfce_valida() {
        let c = validar(NFCE_PR).expect("válida");
        assert_eq!(c.tipo, TipoDocumento::NFCe);
        assert_eq!(c.numero(), 123);
        assert_eq!(c.serie(), Some(1));
        assert_eq!(c.uf(), Some("PR"));
        assert_eq!(c.ano_mes(), (2026, 12));
        assert_eq!(c.documento_emitente(), "00000000000191");
    }

    #[test]
    fn aceita_espacos() {
        let com_espaco = "4126 1200 0000 0000 0191 6500 1000 0001 2311 2345 6780";
        assert_eq!(validar(com_espaco).unwrap().valor, NFCE_PR);
    }

    #[test]
    fn dv_errado() {
        let mut c = NFCE_PR.to_string();
        c.replace_range(43..44, "1");
        assert!(matches!(validar(&c), Err(ErroChave::Digito { .. })));
    }

    #[test]
    fn modelo_e_uf() {
        let nfe = montar("3526120000000000019155001000000777100000001");
        assert_eq!(validar(&nfe).unwrap().tipo, TipoDocumento::NFe);
        let uf_ruim = montar("9926120000000000019165001000000123112345678");
        assert_eq!(validar(&uf_ruim), Err(ErroChave::Uf(99)));
        let modelo_ruim = montar("4126120000000000019157001000000123112345678");
        assert_eq!(validar(&modelo_ruim), Err(ErroChave::Modelo(57)));
    }

    #[test]
    fn cnpj_e_cpf() {
        assert!(cnpj_valido("00000000000191"));
        assert!(cnpj_valido("11222333000181"));
        assert!(!cnpj_valido("11222333000182"));
        assert!(!cnpj_valido("11111111111111"));
        // Exemplo de CNPJ alfanumérico publicado pela Receita.
        assert!(cnpj_valido("12ABC34501DE35"));
        assert!(cpf_valido("52998224725"));
        assert!(!cpf_valido("52998224724"));
    }

    #[test]
    fn chave_com_cnpj_alfanumerico() {
        let corpo = format!("412612{}65001000000123112345678", "12ABC34501DE35");
        let chave = montar(&corpo);
        let c = validar(&chave).expect("alfanumérico válido");
        assert_eq!(c.documento_emitente(), "12ABC34501DE35");
    }

    #[test]
    fn nfse_nacional() {
        // Curitiba (4106902), ambiente 1, CNPJ, número 13 posições, 2612.
        let corpo = format!("4106902{}{}{}{}{}", "1", "2", "11222333000181", "0000000000042", "2612");
        let corpo = format!("{corpo}123456789");
        let chave = montar(&corpo);
        assert_eq!(chave.len(), 50);
        let c = validar(&chave).expect("NFS-e válida");
        assert_eq!(c.tipo, TipoDocumento::NFSe);
        assert_eq!(c.numero(), 42);
        assert_eq!(c.documento_emitente(), "11222333000181");
    }

    #[test]
    fn encontra_no_texto() {
        let t = format!("Consulte pela chave\n{}\nobrigado", "4126 1200 0000 0000 0191 6500 1000 0001 2311 2345 6780");
        let v = encontrar(&t);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].valor, NFCE_PR);
        assert!(encontrar("CNPJ 00.000.000/0001-91 total 12,00").is_empty());
    }
}
