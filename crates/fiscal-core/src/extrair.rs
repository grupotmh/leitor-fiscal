//! Extração dos campos do documento a partir de texto (nativo do PDF, OCR ou
//! página oficial): fornecedor, CNPJ, número, série, data de emissão, valor
//! total, desconto, itens e forma de pagamento.
//!
//! As regras procuram os rótulos obrigatórios dos leiautes (DANFE NF-e,
//! DANFE NFC-e, DANFSe e páginas de consulta). Cada campo guarda a origem e
//! uma confiança heurística, para o front destacar o que conferir.

use crate::chave::{self, cnpj_valido, cpf_valido};
use crate::dinheiro::{parse_decimal, parse_dinheiro};
use crate::texto::{linhas, normalizar, so_alfanumerico};
use crate::tipos::{Campo, DadosDocumento, FormaPagamento, Item, Origem, Pagamento};
use regex::Regex;
use rust_decimal::Decimal;
use std::sync::OnceLock;

struct Re {
    dinheiro: Regex,
    cnpj_mascara: Regex,
    cnpj_rotulo: Regex,
    cpf_rotulo: Regex,
    numero: Vec<Regex>,
    serie: Regex,
    data_rotulo: Regex,
    data_hora: Regex,
    data_iso: Regex,
    data: Regex,
    item_cupom: Regex,
    item_portal: Regex,
    item_danfe: Regex,
}

fn re() -> &'static Re {
    static R: OnceLock<Re> = OnceLock::new();
    R.get_or_init(|| Re {
        dinheiro: Regex::new(r"(?:R\$\s*)?(-?\d{1,3}(?:\.\d{3})+,\d{2}|-?\d+,\d{2}|-?\d+\.\d{2})\b").unwrap(),
        cnpj_mascara: Regex::new(r"\b([0-9A-Z]{2}\.[0-9A-Z]{3}\.[0-9A-Z]{3}\s?/\s?[0-9A-Z]{4}\s?-\s?\d{2})\b").unwrap(),
        cnpj_rotulo: Regex::new(r"CNPJ\s*(?:DO EMITENTE)?\s*:?\s*([0-9A-Z]{14})\b").unwrap(),
        cpf_rotulo: Regex::new(r"CPF\s*:?\s*(\d{3}\.?\d{3}\.?\d{3}-?\d{2})\b").unwrap(),
        numero: vec![
            Regex::new(r"NFC-?E\s*N[O.]*\s*:?\s*(\d{1,3}(?:\.\d{3}){1,2}|\d{1,9})\b").unwrap(),
            Regex::new(r"NUMERO DA NFS-?E\s*:?\s*(\d{1,15})\b").unwrap(),
            Regex::new(r"NFS-?E\s*N[O.]*\s*:?\s*(\d{1,15})\b").unwrap(),
            Regex::new(r"NUMERO DA NOTA\s*:?\s*(\d{1,15})\b").unwrap(),
            Regex::new(r"\bN[O.]\s*:?\s*(\d{3}\.\d{3}\.\d{3})\b").unwrap(),
            Regex::new(r"\bN[O.]\s*:?\s*(\d{1,9})\s+SERIE").unwrap(),
            Regex::new(r"\bNUMERO\s*:?\s*(\d{1,3}(?:\.\d{3}){1,2}|\d{1,15})\b").unwrap(),
            Regex::new(r"\bCUPOM\s*N[O.]*\s*:?\s*(\d{1,12})\b").unwrap(),
        ],
        serie: Regex::new(r"\bSERIE\s*:?\s*(\d{1,3})\b").unwrap(),
        data_rotulo: Regex::new(r"(?:DATA (?:E HORA )?(?:DE |DA )?)?EMISSAO\s*:?\s*(\d{2}/\d{2}/\d{4})(?:\s*(?:AS\s*|-\s*)?(\d{2}:\d{2}(?::\d{2})?))?").unwrap(),
        data_hora: Regex::new(r"(\d{2}/\d{2}/\d{4})\s+(\d{2}:\d{2}(?::\d{2})?)").unwrap(),
        data_iso: Regex::new(r"(\d{4})-(\d{2})-(\d{2})T(\d{2}:\d{2}(?::\d{2})?)").unwrap(),
        data: Regex::new(r"\b(\d{2}/\d{2}/\d{4})\b").unwrap(),
        item_cupom: Regex::new(
            r"^(?:(?P<cod>\d{1,14})\s+)?(?P<desc>[A-Z][A-Z0-9 ./%&+()-]*?)\s+(?P<qtd>\d+(?:[.,]\d{1,4})?)\s*(?P<un>[A-Z]{1,3})?\s*[X*]\s*(?:R\$\s*)?(?P<vu>\d{1,3}(?:\.\d{3})*,\d{2,4}|\d+[.,]\d{2,4})\s+(?:R\$\s*)?(?P<vt>\d{1,3}(?:\.\d{3})*,\d{2}|\d+[.,]\d{2})$",
        )
        .unwrap(),
        item_portal: Regex::new(
            r"(?P<desc>[^()]+?)\s*\(CODIGO:\s*(?P<cod>[^)]*)\)\s*QTDE\.?:\s*(?P<qtd>[\d.,]+)\s*UN:\s*(?P<un>\S+)\s*VL\.?\s*UNIT\.?:\s*(?P<vu>[\d.,]+)\s*VL\.?\s*TOTAL:?\s*(?P<vt>[\d.,]+)",
        )
        .unwrap(),
        item_danfe: Regex::new(
            r"^(?P<cod>\S+)\s+(?P<desc>.+?)\s+\d{8}\s+\d{3,4}\s+\d{4}\s+(?P<un>[A-Z]{1,6})\s+(?P<qtd>[\d.,]+)\s+(?P<vu>[\d.,]+)\s+(?P<vt>[\d.,]+)",
        )
        .unwrap(),
    })
}

/// Corrige confusões comuns do OCR em cupons térmicos (só para texto de OCR):
/// rótulos ("VALOR LOTUL" → "VALOR TOTAL") e letras no lugar de zeros nos
/// centavos ("145, UU" → "145,00").
pub fn corrigir_ocr(l: &str) -> String {
    static R: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    let rs = R.get_or_init(|| {
        vec![
            (Regex::new(r"\b[S5]U[BG8][TLI][O0U][TLI][AU][LI1]\b").unwrap(), "SUBTOTAL"),
            (Regex::new(r"\bVA[LI1][O0U][RK]\s+[TLI][O0U][TLI][AU][LI1]\b").unwrap(), "VALOR TOTAL"),
            (Regex::new(r"\bVA[LI1][O0U][RK]\s+A\s+PA[GC][AU][RK]\b").unwrap(), "VALOR A PAGAR"),
            (Regex::new(r"\b[EF][MN][IL1][S5][S5][AO0][OUV0]\b").unwrap(), "EMISSAO"),
            (Regex::new(r"\b[FP][AO]R[MN]A\s+D[EL]\s+[FP][AE][GC6][AE][MN][EL][NM][TL][OU0]\b").unwrap(), "FORMA DE PAGAMENTO"),
            (Regex::new(r"\bCR[EF]D[IL1][TLI][OU0]\b").unwrap(), "CREDITO"),
            (Regex::new(r"\bD[EF]B[IL1][TLI][OU0]\b").unwrap(), "DEBITO"),
            (Regex::new(r"\bCNP[JI1]\b").unwrap(), "CNPJ"),
        ]
    });
    static C: OnceLock<Regex> = OnceLock::new();
    let centavos = C.get_or_init(|| Regex::new(r"(\d),\s?([0-9OUQD])([0-9OUQD])\b").unwrap());
    let mut out = l.to_string();
    for (r, troca) in rs {
        out = r.replace_all(&out, *troca).into_owned();
    }
    centavos
        .replace_all(&out, |c: &regex::Captures| {
            let dig = |s: &str| s.replace(['O', 'U', 'Q', 'D'], "0");
            format!("{},{}{}", &c[1], dig(&c[2]), dig(&c[3]))
        })
        .into_owned()
}

/// Valor que mais se repete entre subtotal, pagamentos e itens.
fn valor_provavel(norm: &[String]) -> Option<(Decimal, usize)> {
    let mut cand: Vec<Decimal> = Vec::new();
    for l in norm {
        if l.contains("SUBTOTAL") || l.contains("CREDITO") || l.contains("DEBITO") || l.contains("DINHEIRO") || l.contains("PIX") || l.contains("VALOR PAGO") {
            cand.extend(valores_na_linha(l).last().copied());
        }
    }
    let mut melhor: Option<(Decimal, usize)> = None;
    for c in &cand {
        let n = cand.iter().filter(|x| *x == c).count();
        if melhor.is_none_or(|(_, m)| n > m) {
            melhor = Some((*c, n));
        }
    }
    melhor
}

/// Procura no texto uma data de emissão do mês gravado na chave de acesso.
pub fn data_do_mes(texto: &str, ano: u16, mes: u8) -> Option<String> {
    let norm: Vec<String> = linhas(texto).iter().map(|l| normalizar(l)).collect();
    let prefixo = format!("{ano:04}-{mes:02}");
    for l in &norm {
        for c in re().data_hora.captures_iter(l) {
            if let Some(v) = iso(&c[1], Some(&c[2])) {
                if v.starts_with(&prefixo) {
                    return Some(v);
                }
            }
        }
    }
    norm.iter().flat_map(|l| re().data.captures_iter(l).filter_map(|c| iso(&c[1], None)).collect::<Vec<_>>()).find(|v| v.starts_with(&prefixo))
}

/// Linhas que nunca são o fornecedor.
const NAO_FORNECEDOR: &[&str] = &[
    "DOCUMENTO", "DANFE", "TESTE", "VALOR FISCAL", "CNPJ", "CONSULTA", "NFC-E", "NFS-E", "SEFAZ", "SECRETARIA",
    "AUXILIAR", "NOTA FISCAL", "PREFEITURA", "CHAVE", "PROTOCOLO", "CONSUMIDOR", "EMISSAO", "RECIBO", "CUPOM",
    "ENDERECO", "INSCRICAO", "IE:", "I.E.", "FONE:", "TEL:", "TEL.", "TELEFONE", "WWW", "HTTP", "***", "---",
];

/// Rótulos do valor total, do mais para o menos confiável.
const ROTULOS_TOTAL: &[(&str, u8)] = &[
    ("VALOR A PAGAR", 95),
    ("VALOR LIQUIDO DA NFS-E", 92),
    ("VALOR LIQUIDO DA NOTA", 92),
    ("VALOR TOTAL DA NOTA", 92),
    ("VALOR TOTAL DA NFS-E", 90),
    ("VALOR TOTAL DO SERVICO", 85),
    ("VALOR TOTAL DOS SERVICOS", 85),
    ("VALOR DO SERVICO", 80),
    ("VALOR DOS SERVICOS", 80),
    ("TOTAL A PAGAR", 88),
    ("VALOR TOTAL", 82),
    ("VALOR PAGO", 75),
    ("TOTAL", 70),
];

const LINHA_NAO_TOTAL: &[&str] = &["TRIBUT", "APROX", "SUBTOTAL", "ITENS", "QTD", "QUANT", "IBPT", "ICMS", "LEI 12", "DESCONTO", "TROCO", "ACRESCIMO"];

/// Extrai os campos de um texto. `confianca_base` é 0–100 e vem da origem
/// (por exemplo, a confiança média do OCR).
pub fn extrair(texto: &str, origem: Origem, confianca_base: u8) -> DadosDocumento {
    let orig: Vec<String> = linhas(texto);
    let norm: Vec<String> = orig.iter().map(|l| if origem == Origem::Ocr { corrigir_ocr(&normalizar(l)) } else { normalizar(l) }).collect();
    let base = confianca_base.min(100);
    let conf = |c: u8| -> u8 { ((c as u16 * base as u16) / 100) as u8 };
    let mut d = DadosDocumento { chave: chave::encontrar(texto).into_iter().next().map(|c| c.valor), ..Default::default() };

    // CNPJ / CPF do emitente.
    let (doc, idx_doc) = documento_emitente(&norm);
    if let Some(cnpj) = doc {
        d.cnpj = Some(Campo::novo(cnpj, origem, conf(95)));
    }

    // Nome ilegível (OCR fraco) não vira sugestão: melhor vazio que errado.
    d.fornecedor = fornecedor(&orig, &norm, idx_doc).map(|f| Campo::novo(f, origem, conf(75))).filter(|f| f.confianca >= 35);

    for (i, r) in re().numero.iter().enumerate() {
        if let Some(n) = norm.iter().find_map(|l| r.captures(l)) {
            if let Ok(v) = n[1].replace('.', "").parse::<u64>() {
                d.numero = Some(Campo::novo(v, origem, conf(if i < 4 { 90 } else { 70 })));
                break;
            }
        }
    }
    if let Some(s) = norm.iter().find_map(|l| re().serie.captures(l)) {
        if let Ok(v) = s[1].parse::<u32>() {
            d.serie = Some(Campo::novo(v, origem, conf(85)));
        }
    }

    d.data_emissao = data_emissao(&norm).map(|(v, c)| Campo::novo(v, origem, conf(c)));

    if let Some((v, c)) = valor_total(&norm) {
        // Conferência: subtotal e pagamento costumam repetir o total. Se dois
        // ou mais deles concordam num valor diferente, o OCR errou o total.
        match valor_provavel(&norm) {
            Some((p, n)) if n >= 2 && p != v => {
                d.valor_total = Some(Campo::novo(p, origem, conf(60)));
                d.avisos.push(format!("O total lido ({}) não bate com subtotal/pagamento; usado {}. Confira na nota.", crate::dinheiro::formatar_brl(v), crate::dinheiro::formatar_brl(p)));
            }
            _ => d.valor_total = Some(Campo::novo(v, origem, conf(c))),
        }
    } else if let Some((v, n)) = valor_provavel(&norm) {
        // Sem o rótulo legível: usa o valor que mais se repete (subtotal,
        // pagamento, itens), com confiança baixa, para o funcionário conferir.
        d.valor_total = Some(Campo::novo(v, origem, conf(if n >= 2 { 55 } else { 35 })));
        d.avisos.push("O valor total não estava legível; o valor sugerido veio do subtotal/pagamento. Confira na nota.".into());
    }
    d.desconto = desconto(&norm).map(|v| Campo::novo(v, origem, conf(80)));
    d.pagamentos = pagamentos(&norm);
    // Uma forma de pagamento só, sem valor legível: é o total da nota.
    if let ([p], Some(t)) = (d.pagamentos.as_mut_slice(), d.valor_total.as_ref()) {
        if p.valor.is_none() {
            p.valor = Some(t.valor);
        }
    }
    d.itens = itens(&norm, &mut d.avisos);

    conferir_soma(&mut d);
    d
}

fn documento_emitente(norm: &[String]) -> (Option<String>, Option<usize>) {
    let excluir = ["DESTINAT", "TOMADOR", "CONSUMIDOR", "CLIENTE", "ADQUIRENTE", "REMETENTE"];
    let mut candidatos: Vec<(usize, String)> = Vec::new();
    for (i, l) in norm.iter().enumerate() {
        if excluir.iter().any(|e| l.contains(e)) {
            continue;
        }
        for c in re().cnpj_mascara.captures_iter(l) {
            candidatos.push((i, so_alfanumerico(&c[1])));
        }
        for c in re().cnpj_rotulo.captures_iter(l) {
            candidatos.push((i, c[1].to_string()));
        }
    }
    if let Some((i, c)) = candidatos.into_iter().find(|(_, c)| cnpj_valido(c)) {
        return (Some(c), Some(i));
    }
    // Emitente pessoa física (comum em NFS-e de autônomo).
    for (i, l) in norm.iter().enumerate() {
        if excluir.iter().any(|e| l.contains(e)) {
            continue;
        }
        if let Some(c) = re().cpf_rotulo.captures(l) {
            let cpf = so_alfanumerico(&c[1]);
            if cpf_valido(&cpf) {
                return (Some(cpf), Some(i));
            }
        }
    }
    (None, None)
}

fn parece_nome(l: &str) -> bool {
    let letras = l.chars().filter(|c| c.is_alphabetic()).count();
    letras >= 4 && l.len() <= 90 && !NAO_FORNECEDOR.iter().any(|m| l.contains(m)) && letras * 2 >= l.chars().filter(|c| !c.is_whitespace()).count()
}

fn fornecedor(orig: &[String], norm: &[String], idx_doc: Option<usize>) -> Option<String> {
    let rotulos = ["NOME/RAZAO SOCIAL", "RAZAO SOCIAL", "NOME EMPRESARIAL", "EMITENTE:", "PRESTADOR DE SERVICOS:", "NOME:"];
    for (i, l) in norm.iter().enumerate() {
        for r in rotulos {
            if let Some(p) = l.find(r) {
                // "NOME:" também aparece no bloco do consumidor e nas
                // informações complementares: esse não é o fornecedor.
                let antes = &norm[i.saturating_sub(3)..i];
                if l.contains("CONSUMIDOR") || l.contains("CPF") || l.contains("DESTINAT") || l.contains("TOMADOR")
                    || (r == "NOME:" && antes.iter().any(|a| a.contains("CONSUMIDOR") || a.contains("DESTINAT") || a.contains("TOMADOR")))
                {
                    continue;
                }
                let resto = orig[i].chars().skip(p + r.len()).collect::<String>();
                let resto = resto.trim_start_matches([':', ' ', '-']).trim();
                if resto.chars().filter(|c| c.is_alphabetic()).count() >= 3 {
                    return Some(limpar_nome(resto));
                }
                if norm.get(i + 1).is_some_and(|n| parece_nome(n)) {
                    return Some(limpar_nome(&orig[i + 1]));
                }
            }
        }
    }
    // Razão social perto do CNPJ (termina em LTDA, EIRELI, S/A, ME, EPP...).
    let perto: Vec<usize> = match idx_doc {
        Some(i) => (i.saturating_sub(3)..(i + 4).min(norm.len())).collect(),
        None => (0..norm.len().min(12)).collect(),
    };
    for j in perto {
        if tem_sufixo_empresa(&norm[j]) && parece_nome(&norm[j]) {
            return Some(limpar_nome(&orig[j]));
        }
    }
    if let Some(i) = idx_doc {
        // Nome na mesma linha antes do "CNPJ".
        if let Some(p) = norm[i].find("CNPJ") {
            let antes = norm[i][..p].trim().trim_end_matches(['-', ':', '|']).trim();
            if parece_nome(antes) {
                return Some(limpar_nome(&orig[i].chars().take(antes.chars().count()).collect::<String>()));
            }
        }
        for j in (i.saturating_sub(3)..i).rev() {
            if parece_nome(&norm[j]) {
                return Some(limpar_nome(&orig[j]));
            }
        }
    }
    norm.iter().take(6).position(|l| parece_nome(l)).map(|j| limpar_nome(&orig[j]))
}

fn tem_sufixo_empresa(l: &str) -> bool {
    let l = l.trim_end_matches(['.', ' ', '|', '-']);
    [" LTDA", " EIRELI", " S/A", " S.A", " SA", " ME", " EPP", " MEI", " SLU", " LTDA ME", " LTDA EPP"].iter().any(|s| l.ends_with(s))
        || l.contains(" LTDA ")
}

fn limpar_nome(s: &str) -> String {
    s.trim().trim_matches(['*', '-', ':', '|']).trim().to_string()
}

fn data_valida(dmy: &str) -> Option<(u16, u8, u8)> {
    let p: Vec<&str> = dmy.split('/').collect();
    let (d, m, a): (u8, u8, u16) = (p.first()?.parse().ok()?, p.get(1)?.parse().ok()?, p.get(2)?.parse().ok()?);
    let bissexto = (a % 4 == 0 && a % 100 != 0) || a % 400 == 0;
    let max = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if bissexto => 29,
        2 => 28,
        _ => return None,
    };
    ((2000..=2100).contains(&a) && d >= 1 && d <= max).then_some((a, m, d))
}

fn iso(dmy: &str, hora: Option<&str>) -> Option<String> {
    let (a, m, d) = data_valida(dmy)?;
    Some(match hora {
        Some(h) => format!("{a:04}-{m:02}-{d:02}T{h}"),
        None => format!("{a:04}-{m:02}-{d:02}"),
    })
}

fn data_emissao(norm: &[String]) -> Option<(String, u8)> {
    for l in norm {
        if let Some(c) = re().data_rotulo.captures(l) {
            if let Some(v) = iso(&c[1], c.get(2).map(|m| m.as_str())) {
                return Some((v, 92));
            }
        }
    }
    for l in norm {
        if let Some(c) = re().data_iso.captures(l) {
            let v = format!("{}-{}-{}T{}", &c[1], &c[2], &c[3], &c[4]);
            if data_valida(&format!("{}/{}/{}", &c[3], &c[2], &c[1])).is_some() {
                return Some((v, 85));
            }
        }
    }
    for l in norm {
        if l.contains("VALIDADE") || l.contains("VENCIMENTO") {
            continue;
        }
        if let Some(c) = re().data_hora.captures(l) {
            if let Some(v) = iso(&c[1], Some(&c[2])) {
                return Some((v, 75));
            }
        }
    }
    norm.iter()
        .filter(|l| !l.contains("VALIDADE") && !l.contains("VENCIMENTO"))
        .find_map(|l| re().data.captures(l).and_then(|c| iso(&c[1], None)))
        .map(|v| (v, 55))
}

fn valores_na_linha(l: &str) -> Vec<Decimal> {
    re().dinheiro.captures_iter(l).filter_map(|c| parse_dinheiro(&c[1])).collect()
}

fn valor_total(norm: &[String]) -> Option<(Decimal, u8)> {
    for (rotulo, conf) in ROTULOS_TOTAL {
        for (i, l) in norm.iter().enumerate() {
            // O OCR às vezes põe pontuação no meio do rótulo ("VALOR. TOTAL").
            let limpa: String = l.chars().map(|c| if c == '.' || c == ':' || c == ';' { ' ' } else { c }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
            let achou = if *rotulo == "TOTAL" { limpa.starts_with("TOTAL") } else { limpa.contains(rotulo) };
            if !achou || LINHA_NAO_TOTAL.iter().any(|x| limpa.contains(x) && !rotulo.contains(x)) {
                continue;
            }
            let mut v = valores_na_linha(l);
            if v.is_empty() {
                if let Some(prox) = norm.get(i + 1) {
                    v = valores_na_linha(prox);
                }
            }
            if let Some(x) = v.last().copied().filter(|x| !x.is_sign_negative()) {
                return Some((x, *conf));
            }
        }
    }
    None
}

fn desconto(norm: &[String]) -> Option<Decimal> {
    norm.iter().find_map(|l| {
        if !l.contains("DESCONTO") || l.contains("ACRESCIMO") {
            return None;
        }
        let p = l.find("DESCONTO").unwrap_or(0);
        valores_na_linha(&l[p..]).last().map(|v| v.abs())
    })
}

fn forma_de(l: &str) -> Option<FormaPagamento> {
    let tem = |s: &str| l.contains(s);
    Some(if tem("CREDITO") && !tem("CREDITO LOJA") {
        FormaPagamento::CartaoCredito
    } else if tem("DEBITO") {
        FormaPagamento::CartaoDebito
    } else if tem("PIX") {
        FormaPagamento::Pix
    } else if tem("DINHEIRO") {
        FormaPagamento::Dinheiro
    } else if tem("VALE REFEI") || tem("VR ") {
        FormaPagamento::ValeRefeicao
    } else if tem("VALE ALIMENT") || tem("VA ") {
        FormaPagamento::ValeAlimentacao
    } else if tem("COMBUSTIVEL") && tem("VALE") {
        FormaPagamento::ValeCombustivel
    } else if tem("BOLETO") {
        FormaPagamento::Boleto
    } else if tem("TRANSFER") || tem("TED") || tem("DOC ") {
        FormaPagamento::Transferencia
    } else if tem("DEPOSITO") {
        FormaPagamento::Deposito
    } else if tem("CHEQUE") {
        FormaPagamento::Cheque
    } else if tem("CREDITO LOJA") {
        FormaPagamento::CreditoLoja
    } else if tem("CARTAO") {
        FormaPagamento::Outros
    } else {
        return None;
    })
}

/// Linha que é só um valor ("141,68" ou "R$ 141,68").
fn so_valor(l: &str) -> bool {
    let t = l.trim().trim_start_matches("R$").trim();
    !t.is_empty() && t.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ',' || c == '-') && !valores_na_linha(t).is_empty()
}

fn pagamentos(norm: &[String]) -> Vec<Pagamento> {
    let mut out: Vec<Pagamento> = Vec::new();
    fn add(out: &mut Vec<Pagamento>, p: Pagamento) {
        if !out.iter().any(|o| o.forma == p.forma && o.valor == p.valor) {
            out.push(p);
        }
    }
    let secao = norm.iter().position(|l| l.contains("FORMA DE PAGAMENTO") || l.contains("FORMA PAGAMENTO") || l.contains("FORMAS DE PAGAMENTO"));
    if let Some(i) = secao {
        for (j, l) in norm.iter().enumerate().skip(i).take(8) {
            if l.contains("TROCO") || l.contains("CONSULTE") || l.contains("CHAVE") {
                break;
            }
            if let Some(f) = forma_de(l) {
                let valor = valores_na_linha(l).last().copied().or_else(|| norm.get(j + 1).filter(|n| so_valor(n)).and_then(|n| valores_na_linha(n).last().copied()));
                add(&mut out, Pagamento { forma: f, valor });
            }
        }
    }
    if out.is_empty() {
        for l in norm.iter().filter(|l| l.contains("PAG") || l.contains("PGTO") || l.starts_with("CARTAO") || l.contains("PAGO EM")) {
            if l.contains("A PAGAR") && forma_de(l).is_none() {
                continue;
            }
            if let Some(f) = forma_de(l) {
                add(&mut out, Pagamento { forma: f, valor: valores_na_linha(l).last().copied() });
            }
        }
    }
    out
}

fn item_de(c: &regex::Captures) -> Option<Item> {
    let qtd = parse_decimal(c.name("qtd")?.as_str());
    let vu = parse_decimal(c.name("vu")?.as_str());
    let vt = parse_dinheiro(c.name("vt")?.as_str());
    let desc = c.name("desc")?.as_str().trim().to_string();
    if desc.chars().filter(|x| x.is_alphabetic()).count() < 2 {
        return None;
    }
    Some(Item {
        descricao: desc,
        codigo: c.name("cod").map(|m| m.as_str().trim().to_string()).filter(|s| !s.is_empty()),
        quantidade: qtd,
        unidade: c.name("un").map(|m| m.as_str().to_string()),
        valor_unitario: vu,
        valor_total: vt,
    })
}

/// Junta a linha da descrição com a linha de quantidade/valores quando o PDF
/// ou o OCR separou as colunas ("001 BUFFET" / "2 X 54,90 109,80").
fn juntar_linhas_de_item(norm: &[String]) -> Vec<String> {
    static QTD: OnceLock<Regex> = OnceLock::new();
    let qtd = QTD.get_or_init(|| Regex::new(r"^(?:\d+(?:[.,]\d{1,4})?\s*[A-Z]{0,3}\s*)?[X*]\s*(?:R\$\s*)?\d").unwrap());
    let mut out = Vec::with_capacity(norm.len());
    let mut i = 0;
    while i < norm.len() {
        let l = &norm[i];
        let tem_letra = l.chars().any(|c| c.is_ascii_alphabetic());
        if let Some(prox) = norm.get(i + 1) {
            if tem_letra && valores_na_linha(l).is_empty() && qtd.is_match(prox) && !l.starts_with("TOTAL") && !l.starts_with("VALOR") {
                out.push(format!("{l} {prox}"));
                i += 2;
                continue;
            }
            // "1 GASOLINA COMUM 38,500 L" / "X R$ 6,39 R$ 246,02"
            if tem_letra && prox.starts_with('X') && qtd.is_match(prox) {
                out.push(format!("{l} {prox}"));
                i += 2;
                continue;
            }
        }
        out.push(l.clone());
        i += 1;
    }
    out
}

fn itens(norm: &[String], avisos: &mut Vec<String>) -> Vec<Item> {
    let mut out = Vec::new();
    let juntas = juntar_linhas_de_item(norm);
    for l in &juntas {
        if LINHA_NAO_TOTAL[..3].iter().any(|x| l.contains(x)) || l.starts_with("TOTAL") || l.starts_with("VALOR") {
            continue;
        }
        let it = re()
            .item_portal
            .captures(l)
            .and_then(|c| item_de(&c))
            .or_else(|| re().item_danfe.captures(l).and_then(|c| item_de(&c)))
            .or_else(|| re().item_cupom.captures(l).and_then(|c| item_de(&c)));
        if let Some(it) = it {
            if let (Some(q), Some(u), Some(t)) = (it.quantidade, it.valor_unitario, it.valor_total) {
                let calc = q * u;
                let tolerancia = (t.abs() / Decimal::from(100)).max(Decimal::new(2, 2));
                if (calc - t).abs() > tolerancia {
                    avisos.push(format!("Item \"{}\": quantidade × valor unitário não bate com o total.", it.descricao));
                }
            }
            out.push(it);
        }
    }
    out
}

/// Confere se a soma dos itens menos o desconto chega perto do total.
/// Não muda nenhum valor; só registra aviso.
fn conferir_soma(d: &mut DadosDocumento) {
    let (Some(total), false) = (d.valor_total.as_ref().map(|c| c.valor), d.itens.is_empty()) else { return };
    let soma: Decimal = d.itens.iter().filter_map(|i| i.valor_total).sum();
    let desc = d.desconto.as_ref().map(|c| c.valor).unwrap_or_default();
    let liquido = soma - desc;
    if liquido != total && (liquido - total).abs() > Decimal::new(1, 2) {
        d.avisos.push(format!(
            "A soma dos itens ({}) menos descontos não fecha com o total ({}): pode haver taxa de serviço, acréscimo ou item não lido.",
            crate::dinheiro::formatar_brl(liquido),
            crate::dinheiro::formatar_brl(total)
        ));
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::str::FromStr;

    fn d(s: &str) -> Decimal {
        Decimal::from_str(s).unwrap()
    }

    const CUPOM: &str = "\
*** DOCUMENTO DE TESTE - SEM VALOR FISCAL ***
RESTAURANTE SABOR DO OESTE LTDA
CNPJ: 00.000.000/0001-91
Av. Exemplo, 1000 - Centro - Chapecó/SC
DANFE NFC-e - Documento Auxiliar da
Nota Fiscal de Consumidor Eletrônica
Cód Descrição Qtd Vl.Total
001 BUFFET LIVRE 2 x 54,90 109,80
002 REFRIGERANTE LATA 2 x 7,00 14,00
003 AGUA S/ GAS 1 x 5,00 5,00
Qtd. total de itens 5
Valor total R$ 128,80
Taxa de serviço R$ 12,88
Desconto R$ 0,00
Valor a pagar R$ 141,68
FORMA DE PAGAMENTO Valor pago R$
Cartão de Débito 141,68
Consulte pela Chave de Acesso em
4126 1200 0000 0000 0191 6500 1000 0001 2311 2345 6780
NFC-e nº 000000123 Série 001 14/12/2026 12:47:10
";

    #[test]
    fn nome_do_consumidor_nao_e_fornecedor() {
        let t = "POSTO CANAL CAPITAL VERDE\nPOSTO CANAL CAPITAL VERDE LTDA\nCNPJ: 04.675.614/0001-24 IE: 9030924751\nValor a Pagar R$ 343,81\nCONSUMIDOR NAO IDENTIFICADO\nNOME: VENDA A CONSUMIDOR\nCPF/CNPJ:\n";
        let r = extrair(t, Origem::Ocr, 60);
        assert_eq!(r.fornecedor.unwrap().valor, "POSTO CANAL CAPITAL VERDE LTDA");
        let t2 = "VENDA A CONSUMIDOR;CPF/CNPJ: ;PLACA: KM:0;;#B:9\nPOSTO CANAL CAPITAL VERDE LTDA\nCNPJ: 04.675.614/0001-24\nValor a pagar R$: 343,81\nNome: VENDA A CONSUMIDOR\n";
        let r2 = extrair(t2, Origem::Oficial, 100);
        assert_eq!(r2.fornecedor.unwrap().valor, "POSTO CANAL CAPITAL VERDE LTDA");
    }

    #[test]
    fn razao_social_perto_do_cnpj() {
        let t = "a AUTO RETA\nHOGE\nPADARIA DU POSTO\nCNPJ: 58.514.412/0001-20 - IE: 9111514213\nPADARIA E CONVENIENCIA DU POSTO LTDA\nAV HERMES VISSOTO, 1.590 - CENTRO\nVALOR A PAGAR 43,00\nFORMA DE PAGAMENTO\nDinheiro 4300.\n";
        let r = extrair(t, Origem::Ocr, 60);
        assert_eq!(r.fornecedor.unwrap().valor, "PADARIA E CONVENIENCIA DU POSTO LTDA");
        assert_eq!(r.pagamentos[0].valor, Some(d("43.00")));
    }

    #[test]
    fn total_conferido_com_subtotal_e_pagamento() {
        let t = "Subtotal R$ 145,00\nValor Total R$ 145,60\nTEF - VISA CREDITO - STONE 145,00\n";
        let r = extrair(t, Origem::Ocr, 60);
        assert_eq!(r.valor_total.unwrap().valor, d("145.00"));
    }

    #[test]
    fn cupom_nfce() {
        let r = extrair(CUPOM, Origem::TextoNativo, 100);
        assert_eq!(r.fornecedor.unwrap().valor, "RESTAURANTE SABOR DO OESTE LTDA");
        assert_eq!(r.cnpj.unwrap().valor, "00000000000191");
        assert_eq!(r.numero.unwrap().valor, 123);
        assert_eq!(r.serie.unwrap().valor, 1);
        assert_eq!(r.data_emissao.unwrap().valor, "2026-12-14T12:47:10");
        assert_eq!(r.valor_total.unwrap().valor, d("141.68"));
        assert_eq!(r.desconto.unwrap().valor, d("0.00"));
        assert_eq!(r.pagamentos, vec![Pagamento { forma: FormaPagamento::CartaoDebito, valor: Some(d("141.68")) }]);
        assert_eq!(r.itens.len(), 3);
        assert_eq!(r.itens[0].descricao, "BUFFET LIVRE");
        assert_eq!(r.itens[0].quantidade, Some(d("2")));
        assert_eq!(r.itens[0].valor_total, Some(d("109.80")));
        assert_eq!(r.chave.as_deref(), Some("41261200000000000191650010000001231123456780"));
        // A taxa de serviço faz a soma dos itens não fechar: deve avisar.
        assert!(r.avisos.iter().any(|a| a.contains("não fecha")));
    }

    #[test]
    fn danfe_nfe_numero_com_pontos() {
        let t = "DANFE\nDOCUMENTO AUXILIAR DA NOTA FISCAL ELETRÔNICA\nNº 000.004.567 SÉRIE 1\nCOMERCIAL ABC LTDA\nCNPJ 11.222.333/0001-81\nDATA DA EMISSÃO 03/11/2026\nVALOR TOTAL DA NOTA 1.250,00\nDESTINATÁRIO CNPJ 00.000.000/0001-91";
        let r = extrair(t, Origem::Ocr, 80);
        assert_eq!(r.numero.unwrap().valor, 4567);
        assert_eq!(r.cnpj.unwrap().valor, "11222333000181");
        assert_eq!(r.valor_total.as_ref().unwrap().valor, d("1250.00"));
        assert_eq!(r.data_emissao.unwrap().valor, "2026-11-03");
        assert_eq!(r.fornecedor.unwrap().valor, "COMERCIAL ABC LTDA");
        // Confiança reduzida pela base do OCR.
        assert!(r.valor_total.unwrap().confianca < 90);
    }

    #[test]
    fn nfse_valor_liquido() {
        let t = "PREFEITURA MUNICIPAL DE CURITIBA\nNOTA FISCAL DE SERVIÇOS ELETRÔNICA - NFS-e\nNúmero da NFS-e: 42\nPRESTADOR DE SERVIÇOS\nRazão Social: CONSULTORIA EXEMPLO S/S\nCNPJ: 11.222.333/0001-81\nTOMADOR CNPJ 00.000.000/0001-91\nData de emissão: 05/12/2026\nValor do serviço R$ 1.000,00\nValor Líquido da NFS-e R$ 940,00";
        let r = extrair(t, Origem::TextoNativo, 100);
        assert_eq!(r.numero.unwrap().valor, 42);
        assert_eq!(r.valor_total.unwrap().valor, d("940.00"));
        assert_eq!(r.fornecedor.unwrap().valor, "CONSULTORIA EXEMPLO S/S");
        assert_eq!(r.cnpj.unwrap().valor, "11222333000181");
    }

    #[test]
    fn item_do_portal_sefaz() {
        let t = "BUFFET LIVRE (Código: 001) Qtde.:2 UN: UN Vl. Unit.: 54,90 Vl. Total 109,80";
        let r = extrair(t, Origem::Oficial, 100);
        assert_eq!(r.itens.len(), 1);
        assert_eq!(r.itens[0].codigo.as_deref(), Some("001"));
        assert_eq!(r.itens[0].unidade.as_deref(), Some("UN"));
    }

    #[test]
    fn data_invalida_ignorada() {
        let r = extrair("Emissão: 31/02/2026\nTOTAL 10,00", Origem::Ocr, 90);
        assert!(r.data_emissao.is_none());
        assert_eq!(r.valor_total.unwrap().valor, d("10.00"));
    }
}

#[cfg(test)]
mod testes_colunas {
    use super::*;
    use std::str::FromStr;

    /// Texto nativo como o lopdf extrai de um DANFE NFC-e em colunas.
    const COLUNAS: &str = "RESTAURANTE SABOR DO OESTE LTDA\nCNPJ: 00.000.000/0003-53\nCód Descrição\nQtd Vl.Total\n001 BUFFET LIVRE\n2 x 54,90 109,80\n002 REFRIGERANTE LATA\n2 x 7,00 14,00\nValor a pagar R$\n141,68\nForma de pagamento\nValor pago R$\nCartão de Débito\n141,68\n4226 1200 0000 0000 0353 65\n00 1000 0045 6718 7654 3211\nNFC-e nº 000004567 Série 001 14/12/2026 12:47:10";

    #[test]
    fn colunas_separadas() {
        let r = extrair(COLUNAS, Origem::TextoNativo, 100);
        assert_eq!(r.itens.len(), 2, "{:?}", r.itens);
        assert_eq!(r.itens[1].descricao, "REFRIGERANTE LATA");
        assert_eq!(r.valor_total.unwrap().valor, Decimal::from_str("141.68").unwrap());
        assert_eq!(r.pagamentos[0].valor, Some(Decimal::from_str("141.68").unwrap()));
        assert_eq!(r.chave.as_deref(), Some("42261200000000000353650010000045671876543211"));
    }

    #[test]
    fn ocr_de_posto() {
        let t = "AUTO POSTO EXEMPLO LTDA\nCNPJ 00.000.000/0001-91\nNFC-e N. 000.123 SERIE 1\n14/12/2026 08:12:45\n1 GASOLINA COMUM 38,500 L\nx R$ 6,39 R$ 246,02\nVALOR. TOTAL R$ 246,02\nForma pgto: CARTAO CREDITO 246,02";
        let r = extrair(t, Origem::Ocr, 90);
        assert_eq!(r.numero.unwrap().valor, 123);
        assert_eq!(r.valor_total.unwrap().valor, Decimal::from_str("246.02").unwrap());
        assert_eq!(r.itens.len(), 1, "{:?}", r.itens);
        assert_eq!(r.itens[0].quantidade, Some(Decimal::from_str("38.500").unwrap()));
        assert_eq!(r.pagamentos[0].forma, FormaPagamento::CartaoCredito);
    }

    #[test]
    fn hotel_nao_confunde_com_telefone() {
        let t = "HOTEL CENTRAL EXEMPLO\nCNPJ 00.000.000/0004-34\nTEL: (51) 3333-0000\nVALOR TOTAL R$ 328,65";
        assert_eq!(extrair(t, Origem::Ocr, 90).fornecedor.unwrap().valor, "HOTEL CENTRAL EXEMPLO");
    }
}

#[cfg(test)]
mod testes_ocr_real {
    use super::*;
    use std::str::FromStr;

    /// Trecho real de OCR (Tesseract, psm 4) de um cupom térmico fotografado.
    const OCR: &str = "B161019001 ETANOL HIDRATADO COMUM B\n34 341 ! 3 99 145.06\nSubtutal R$ 145,00\nValor lotul RÉ 145, UU\nFORMA DL FAbAMENTU VALOR PASU (kS)\nVEI VISA CREDUIO STONE 145,00\nEnissav: 21/64/2026 14:59:55\n1502601956862364 21/05/2026 14:59,57";

    #[test]
    fn corrige_rotulos_e_centavos() {
        assert_eq!(corrigir_ocr("VALOR LOTUL RE 145, UU"), "VALOR TOTAL RE 145,00");
        assert_eq!(corrigir_ocr("SUBTUTAL R$ 145,00"), "SUBTOTAL R$ 145,00");
        let r = extrair(OCR, Origem::Ocr, 60);
        assert_eq!(r.valor_total.unwrap().valor, Decimal::from_str("145.00").unwrap());
    }

    #[test]
    fn data_do_mes_da_chave() {
        assert_eq!(data_do_mes(OCR, 2026, 5).as_deref(), Some("2026-05-21T14:59"));
    }
}
