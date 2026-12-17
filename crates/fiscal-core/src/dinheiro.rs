//! Valores monetários e quantidades em decimal exato (nunca `f64`).

use rust_decimal::{Decimal, RoundingStrategy};
use std::str::FromStr;

/// Converte um número escrito no padrão brasileiro (`1.234,56`) ou com ponto
/// decimal (`1234.56`, usado no QR Code de contingência) em [`Decimal`].
///
/// Aceita prefixo `R$`, espaços e sinal negativo. Devolve `None` se o texto
/// não for um número.
pub fn parse_decimal(texto: &str) -> Option<Decimal> {
    let mut s: String = texto
        .trim()
        .trim_start_matches("R$")
        .trim_start_matches("r$")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    if s.is_empty() {
        return None;
    }
    let negativo = s.starts_with('-');
    if negativo {
        s.remove(0);
    }
    if s.is_empty() || !s.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ',') {
        return None;
    }
    let normal = if s.contains(',') {
        // Padrão brasileiro: ponto separa milhar, vírgula separa decimal.
        if s.matches(',').count() > 1 {
            return None;
        }
        let (int, frac) = s.split_once(',').expect("tem vírgula");
        if !milhar_valido(int) || frac.is_empty() {
            return None;
        }
        format!("{}.{}", int.replace('.', ""), frac)
    } else if s.matches('.').count() == 1 {
        let (int, frac) = s.split_once('.').expect("tem ponto");
        // "1.234" é milhar no padrão brasileiro; "12.5" e "12.50" são decimais.
        if frac.len() == 3 && !int.is_empty() && int.len() <= 3 {
            format!("{int}{frac}")
        } else {
            s.clone()
        }
    } else if s.contains('.') {
        if !milhar_valido(&s) {
            return None;
        }
        s.replace('.', "")
    } else {
        s.clone()
    };
    let mut d = Decimal::from_str(&normal).ok()?;
    if negativo {
        d.set_sign_negative(true);
    }
    Some(d)
}

fn milhar_valido(int: &str) -> bool {
    if int.is_empty() {
        return false;
    }
    if !int.contains('.') {
        return int.chars().all(|c| c.is_ascii_digit());
    }
    let partes: Vec<&str> = int.split('.').collect();
    !partes[0].is_empty()
        && partes[0].len() <= 3
        && partes[1..].iter().all(|p| p.len() == 3 && p.chars().all(|c| c.is_ascii_digit()))
}

/// Valor monetário: decimal arredondado a 2 casas (meio para longe do zero).
pub fn parse_dinheiro(texto: &str) -> Option<Decimal> {
    parse_decimal(texto).map(arredondar_centavos)
}

pub fn arredondar_centavos(v: Decimal) -> Decimal {
    v.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero)
}

/// Formata no padrão brasileiro, com 2 casas: `R$ 1.234,56`.
pub fn formatar_brl(v: Decimal) -> String {
    let v = arredondar_centavos(v);
    let neg = v.is_sign_negative() && !v.is_zero();
    let s = format!("{:.2}", v.abs());
    let (int, frac) = s.split_once('.').unwrap_or((&s, "00"));
    let mut com_milhar = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            com_milhar.push('.');
        }
        com_milhar.push(c);
    }
    format!("{}R$ {},{}", if neg { "-" } else { "" }, com_milhar, frac)
}

#[cfg(test)]
mod testes {
    use super::*;
    use rust_decimal_macros_free::d;

    mod rust_decimal_macros_free {
        use rust_decimal::Decimal;
        use std::str::FromStr;
        pub fn d(s: &str) -> Decimal {
            Decimal::from_str(s).unwrap()
        }
    }

    #[test]
    fn formatos_brasileiros() {
        assert_eq!(parse_dinheiro("R$ 1.234,56"), Some(d("1234.56")));
        assert_eq!(parse_dinheiro("141,68"), Some(d("141.68")));
        assert_eq!(parse_dinheiro("0,10"), Some(d("0.10")));
        assert_eq!(parse_dinheiro("12.345.678,90"), Some(d("12345678.90")));
        assert_eq!(parse_dinheiro("-5,00"), Some(d("-5.00")));
    }

    #[test]
    fn ponto_decimal_do_qr_offline() {
        assert_eq!(parse_dinheiro("141.68"), Some(d("141.68")));
        assert_eq!(parse_dinheiro("12.5"), Some(d("12.5")));
        // Ponto com três casas é milhar no padrão brasileiro.
        assert_eq!(parse_dinheiro("1.234"), Some(d("1234")));
    }

    #[test]
    fn rejeita_lixo() {
        assert_eq!(parse_dinheiro("abc"), None);
        assert_eq!(parse_dinheiro("1,2,3"), None);
        assert_eq!(parse_dinheiro("12.34.5,00"), None);
        assert_eq!(parse_dinheiro(""), None);
    }

    #[test]
    fn soma_exata_sem_float() {
        // 0,1 + 0,2 é 0,3 exatamente, ao contrário de f64.
        let s = parse_dinheiro("0,10").unwrap() + parse_dinheiro("0,20").unwrap();
        assert_eq!(s, d("0.30"));
    }

    #[test]
    fn formata() {
        assert_eq!(formatar_brl(d("1234.5")), "R$ 1.234,50");
        assert_eq!(formatar_brl(d("0.005")), "R$ 0,01");
        assert_eq!(formatar_brl(d("-12")), "-R$ 12,00");
    }
}
