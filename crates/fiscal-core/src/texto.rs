//! Utilidades de texto: normalização para comparar e procurar rótulos.

use unicode_normalization::UnicodeNormalization;

/// Remove acentos, passa para maiúsculas e junta espaços repetidos.
/// Mantém quebras de linha.
pub fn normalizar(s: &str) -> String {
    let sem_acento: String = s
        .nfd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .collect();
    sem_acento
        .to_uppercase()
        .replace(['º', '°', 'ª'], "O")
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Linhas não vazias, já sem espaços nas pontas.
pub fn linhas(s: &str) -> Vec<String> {
    s.lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect()
}

/// Só dígitos e letras maiúsculas (para CNPJ alfanumérico e chaves).
pub fn so_alfanumerico(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_uppercase()).collect()
}

pub fn so_digitos(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_digit()).collect()
}

/// Mede se um texto parece legível: proporção de letras e dígitos entre os
/// caracteres não brancos, e quantidade mínima de caracteres úteis.
pub fn texto_util(s: &str) -> bool {
    let nao_branco: Vec<char> = s.chars().filter(|c| !c.is_whitespace()).collect();
    if nao_branco.len() < 40 {
        return false;
    }
    let bons = nao_branco.iter().filter(|c| c.is_alphanumeric() || ",.:/-$%()".contains(**c)).count();
    bons * 100 / nao_branco.len() >= 85
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn normaliza() {
        assert_eq!(normalizar("Emissão:  14/12  Nº"), "EMISSAO: 14/12 NO");
        assert_eq!(so_alfanumerico("12.ABC.345/0001-90"), "12ABC345000190");
    }

    #[test]
    fn legibilidade() {
        assert!(!texto_util("���� ��� ���"));
        assert!(texto_util("RESTAURANTE SABOR DO OESTE LTDA CNPJ 00.000.000/0003-53 Valor a pagar R$ 141,68"));
    }
}
