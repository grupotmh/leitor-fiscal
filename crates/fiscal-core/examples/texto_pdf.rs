//! Mostra o texto nativo que o leitor extrai de um PDF: `cargo run --example texto_pdf -- nota.pdf`
fn main() {
    let p = std::env::args().nth(1).expect("informe o PDF");
    let b = std::fs::read(&p).expect("ler arquivo");
    let t = fiscal_core::pdf::extrair_texto(&b).expect("PDF");
    for pg in t.paginas {
        println!("--- página {} (texto útil: {}) ---\n{}", pg.numero, pg.texto_util, pg.texto);
    }
}
