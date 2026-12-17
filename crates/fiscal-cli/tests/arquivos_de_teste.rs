//! Testes de ponta a ponta com as notas de teste de `testdata/` (Tesseract e
//! pdftoppm de verdade). São pulados se as ferramentas não estiverem instaladas.

use std::process::Command;

fn tem(prog: &str) -> bool {
    Command::new(prog).arg("-v").output().is_ok()
}

fn analisar(arquivos: &[&str]) -> Vec<serde_json::Value> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata");
    let reg = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(reg.path(), "{}").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_leitor-fiscal"))
        .current_dir(dir)
        .arg("analisar")
        .args(arquivos)
        .args(["--sem-consulta", "--registro"])
        .arg(reg.path())
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn nfce_em_pdf_com_qr_code() {
    if !tem("tesseract") || !tem("pdftoppm") {
        eprintln!("tesseract/pdftoppm ausentes: teste pulado");
        return;
    }
    let r = analisar(&["7_NFCe_teste_restaurante.pdf", "7_NFCe_teste_restaurante.pdf"]);
    let a = &r[0];
    assert_eq!(a["tipo"], "NFC-e");
    assert_eq!(a["chave"]["valor"], "42261200000000000353650010000045671876543211");
    assert!(a["qr_codes"][0]["url"].as_str().unwrap().starts_with("https://sat.sef.sc.gov.br/"));
    assert_eq!(a["dados"]["valor_total"]["valor"], "141.68");
    assert_eq!(a["dados"]["itens"].as_array().unwrap().len(), 3);
    assert_eq!(a["dados"]["pagamentos"][0]["forma"], "cartao_debito");
    // É um documento de teste "sem valor fiscal": nunca pode sair confirmado.
    assert_eq!(a["status"], "revisao_manual");
    // O mesmo arquivo de novo é bloqueado como duplicado.
    assert_eq!(r[1]["bloqueado"], true);
}

#[test]
fn cupom_fotografado_com_ocr() {
    if !tem("tesseract") {
        eprintln!("tesseract ausente: teste pulado");
        return;
    }
    let r = analisar(&["1_combustivel_posto.jpg"]);
    let d = &r[0]["dados"];
    assert_eq!(d["valor_total"]["valor"], "246.02");
    assert_eq!(d["valor_total"]["origem"], "ocr");
    assert_eq!(d["cnpj"]["valor"], "00000000000191");
    assert_eq!(d["data_emissao"]["valor"], "2026-12-14T08:12:45");
    assert_eq!(r[0]["lancamento"]["categoria"], "Combustível");
    assert_ne!(r[0]["status"], "confirmado_sefaz");
}
