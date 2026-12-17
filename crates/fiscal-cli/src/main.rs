//! `leitor-fiscal`: lê notas fiscais de arquivos e imprime o resultado em JSON.
//!
//! Requer `tesseract` (com o idioma `por`) e `pdftoppm` (poppler-utils)
//! instalados. Exemplo:
//!
//! ```text
//! leitor-fiscal analisar nota.pdf foto.jpg --registro chaves.json
//! leitor-fiscal analisar cupom.webp --sem-consulta --resumo
//! ```

use fiscal_core::pipeline::{self, ConsultaOficial, Ocr, Opcoes, Rasterizador, RegistroChaves, TextoOcr};
use fiscal_core::sefaz::ResultadoConsulta;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

/// OCR com o executável do Tesseract em português.
struct Tesseract {
    idioma: String,
}

impl Ocr for Tesseract {
    fn reconhecer(&self, imagem: &[u8]) -> Result<TextoOcr, String> {
        let img = image::load_from_memory(imagem).map_err(|e| format!("imagem inválida: {e}"))?;
        // Cinza e, se a foto for pequena, ampliada: o Tesseract lê melhor.
        let mut cinza = img.to_luma8();
        // Fotos de cupom térmico: ampliar até ~2000 px de largura e esticar o
        // contraste faz o Tesseract ler muito melhor.
        if cinza.width() < 2000 {
            let k = (2000.0 / cinza.width() as f32).min(3.0);
            cinza = image::imageops::resize(&cinza, (cinza.width() as f32 * k) as u32, (cinza.height() as f32 * k) as u32, image::imageops::FilterType::CatmullRom);
        }
        esticar_contraste(&mut cinza);
        let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
        let entrada = dir.path().join("pagina.png");
        cinza.save(&entrada).map_err(|e| e.to_string())?;
        let saida = Command::new("tesseract")
            .arg(&entrada)
            .arg("stdout")
            .args(["-l", &self.idioma, "--psm", "4", "tsv"])
            .output()
            .map_err(|e| format!("não consegui rodar o tesseract: {e}"))?;
        if !saida.status.success() {
            return Err(String::from_utf8_lossy(&saida.stderr).to_string());
        }
        Ok(tsv_para_texto(&String::from_utf8_lossy(&saida.stdout)))
    }
}

/// Estica o histograma descartando 2% nas pontas (cupom desbotado fica legível).
fn esticar_contraste(g: &mut image::GrayImage) {
    let mut hist = [0u64; 256];
    for p in g.pixels() {
        hist[p.0[0] as usize] += 1;
    }
    let total: u64 = hist.iter().sum();
    let corte = total / 50;
    let (mut acc, mut lo) = (0u64, 0usize);
    while lo < 255 && acc + hist[lo] <= corte {
        acc += hist[lo];
        lo += 1;
    }
    let (mut acc, mut hi) = (0u64, 255usize);
    while hi > 0 && acc + hist[hi] <= corte {
        acc += hist[hi];
        hi -= 1;
    }
    if hi <= lo {
        return;
    }
    for p in g.pixels_mut() {
        let v = p.0[0] as i32;
        p.0[0] = (((v - lo as i32).max(0) * 255) / (hi - lo) as i32).min(255) as u8;
    }
}

/// Reconstrói as linhas a partir do TSV e calcula a confiança média.
fn tsv_para_texto(tsv: &str) -> TextoOcr {
    let mut linhas: BTreeMap<(u32, u32, u32, u32), Vec<String>> = BTreeMap::new();
    let (mut soma, mut n) = (0f64, 0u32);
    for l in tsv.lines().skip(1) {
        let c: Vec<&str> = l.split('\t').collect();
        if c.len() < 12 || c[0] != "5" {
            continue;
        }
        let conf: f64 = c[10].parse().unwrap_or(-1.0);
        let palavra = c[11].trim();
        if palavra.is_empty() {
            continue;
        }
        if conf >= 0.0 {
            soma += conf;
            n += 1;
        }
        let k = (c[1].parse().unwrap_or(0), c[2].parse().unwrap_or(0), c[3].parse().unwrap_or(0), c[4].parse().unwrap_or(0));
        linhas.entry(k).or_default().push(palavra.to_string());
    }
    let texto = linhas.values().map(|p| p.join(" ")).collect::<Vec<_>>().join("\n");
    let confianca = if n == 0 { 0 } else { (soma / n as f64).round().clamp(0.0, 100.0) as u8 };
    TextoOcr { texto, confianca }
}

/// Páginas do PDF em PNG com o `pdftoppm`.
struct Pdftoppm {
    dpi: u32,
}

impl Rasterizador for Pdftoppm {
    fn paginas(&self, pdf: &[u8], max_paginas: usize) -> Result<Vec<Vec<u8>>, String> {
        let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
        let entrada = dir.path().join("doc.pdf");
        std::fs::write(&entrada, pdf).map_err(|e| e.to_string())?;
        let prefixo = dir.path().join("p");
        let st = Command::new("pdftoppm")
            .args(["-r", &self.dpi.to_string(), "-png", "-f", "1", "-l", &max_paginas.to_string()])
            .arg(&entrada)
            .arg(&prefixo)
            .output()
            .map_err(|e| format!("não consegui rodar o pdftoppm: {e}"))?;
        if !st.status.success() {
            return Err(String::from_utf8_lossy(&st.stderr).to_string());
        }
        let mut arquivos: Vec<PathBuf> = std::fs::read_dir(dir.path())
            .map_err(|e| e.to_string())?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "png"))
            .collect();
        arquivos.sort();
        arquivos.iter().map(|p| std::fs::read(p).map_err(|e| e.to_string())).collect()
    }
}

struct ConsultaHttp {
    rt: tokio::runtime::Runtime,
    cfg: fiscal_consulta::Config,
}

impl ConsultaOficial for ConsultaHttp {
    fn consultar(&self, url: &str, chave: Option<&str>) -> ResultadoConsulta {
        self.rt.block_on(fiscal_consulta::consultar(url, chave, &self.cfg))
    }
}

struct SemConsulta;
impl ConsultaOficial for SemConsulta {
    fn consultar(&self, _: &str, _: Option<&str>) -> ResultadoConsulta {
        ResultadoConsulta::NaoConsultado { motivo: "consulta desligada (--sem-consulta)".into() }
    }
}

/// Registro local de chaves e arquivos já lançados (JSON). No sistema real
/// quem garante isso é a restrição de unicidade no Supabase.
struct Registro {
    caminho: Option<PathBuf>,
    itens: RefCell<BTreeMap<String, String>>,
}

impl Registro {
    fn abrir(caminho: Option<PathBuf>) -> Self {
        let itens = caminho
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Registro { caminho, itens: RefCell::new(itens) }
    }

    fn gravar(&self, chave: Option<&str>, sha: &str, origem: &str) {
        let mut it = self.itens.borrow_mut();
        if let Some(c) = chave {
            it.insert(format!("chave:{c}"), origem.into());
        }
        it.insert(format!("arquivo:{sha}"), origem.into());
        if let Some(p) = &self.caminho {
            let _ = std::fs::write(p, serde_json::to_string_pretty(&*it).unwrap_or_default());
        }
    }
}

impl RegistroChaves for Registro {
    fn ja_lancada(&self, chave: Option<&str>, sha256: &str) -> Option<String> {
        let it = self.itens.borrow();
        if let Some(c) = chave {
            if let Some(o) = it.get(&format!("chave:{c}")) {
                return Some(format!("Esta nota (mesma chave de acesso) já foi lançada em \"{o}\"."));
            }
        }
        it.get(&format!("arquivo:{sha256}")).map(|o| format!("Este mesmo arquivo já foi enviado em \"{o}\"."))
    }
}

fn uso() -> ! {
    eprintln!("uso: leitor-fiscal analisar <arquivo>... [--sem-consulta] [--registro chaves.json] [--resumo] [--idioma por]");
    std::process::exit(2)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) != Some("analisar") {
        uso();
    }
    let mut arquivos = Vec::new();
    let (mut consultar, mut resumo, mut registro, mut idioma) = (true, false, None, "por".to_string());
    let mut it = args.iter().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--sem-consulta" => consultar = false,
            "--resumo" => resumo = true,
            "--registro" => registro = Some(PathBuf::from(it.next().unwrap_or_else(|| uso()))),
            "--idioma" => idioma = it.next().unwrap_or_else(|| uso()).clone(),
            s if s.starts_with("--") => uso(),
            s => arquivos.push(PathBuf::from(s)),
        }
    }
    if arquivos.is_empty() {
        uso();
    }
    let ocr = Tesseract { idioma };
    let raster = Pdftoppm { dpi: 200 };
    let http = ConsultaHttp { rt: tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("runtime"), cfg: fiscal_consulta::Config::do_ambiente() };
    let reg = Registro::abrir(registro);
    let opcoes = Opcoes { consultar_oficial: consultar, ..Default::default() };
    let mut saida = Vec::new();
    let mut erro = false;
    for p in &arquivos {
        let nome = p.file_name().and_then(|n| n.to_str()).unwrap_or("arquivo").to_string();
        let bytes = match std::fs::read(p) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("{}: {e}", p.display());
                erro = true;
                continue;
            }
        };
        let consulta: &dyn ConsultaOficial = if consultar { &http } else { &SemConsulta };
        match pipeline::analisar_arquivo(&bytes, &nome, &opcoes, &ocr, &raster, consulta, &reg) {
            Ok(r) => {
                if !r.bloqueado {
                    reg.gravar(r.chave.as_ref().map(|c| c.valor.as_str()), &r.arquivo.as_ref().map(|a| a.sha256.clone()).unwrap_or_default(), &nome);
                }
                if resumo {
                    println!("{}", linha_resumo(Path::new(&nome), &r));
                }
                saida.push(serde_json::to_value(&r).expect("serializa"));
            }
            Err(e) => {
                eprintln!("{nome}: {e}");
                erro = true;
            }
        }
    }
    if !resumo {
        println!("{}", serde_json::to_string_pretty(&saida).expect("json"));
    }
    if erro {
        std::process::exit(1);
    }
}

fn linha_resumo(p: &Path, r: &pipeline::Resultado) -> String {
    let l = &r.lancamento;
    format!(
        "{} | {} | {} | {} | {} | {} | {}",
        p.display(),
        r.status_descricao,
        r.tipo.map(|t| t.nome()).unwrap_or("?"),
        l.fornecedor.as_deref().unwrap_or("?"),
        l.valor.map(fiscal_core::dinheiro::formatar_brl).unwrap_or_else(|| "?".into()),
        l.data.as_deref().unwrap_or("?"),
        r.motivos.last().map(String::as_str).unwrap_or("")
    )
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn tsv() {
        let t = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n\
5\t1\t1\t1\t1\t1\t0\t0\t1\t1\t90\tVALOR\n5\t1\t1\t1\t1\t2\t0\t0\t1\t1\t80\tTOTAL\n5\t1\t1\t1\t2\t1\t0\t0\t1\t1\t70\t10,00\n";
        let r = tsv_para_texto(t);
        assert_eq!(r.texto, "VALOR TOTAL\n10,00");
        assert_eq!(r.confianca, 80);
    }
}
