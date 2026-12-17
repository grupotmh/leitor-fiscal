//! Detecção e decodificação de QR Codes com `rqrr` (Rust puro).
//!
//! Fotos de cupom costumam vir grandes, tortas ou com pouco contraste. Por
//! isso a leitura tenta algumas variações da imagem: tamanho original,
//! reduzida, ampliada e binarizada pelo método de Otsu.

use image::{imageops::FilterType, DynamicImage, GrayImage, Luma};

/// Lado máximo, em pixels, das imagens analisadas.
const LADO_MAXIMO: u32 = 2200;

/// Decodifica todos os QR Codes encontrados nos bytes de uma imagem PNG,
/// JPEG ou WebP. Devolve os conteúdos sem repetição.
pub fn ler_de_bytes(bytes: &[u8]) -> Result<Vec<String>, String> {
    let img = image::load_from_memory(bytes).map_err(|e| format!("não consegui abrir a imagem: {e}"))?;
    Ok(ler(&img))
}

/// Decodifica os QR Codes de uma imagem já carregada.
pub fn ler(img: &DynamicImage) -> Vec<String> {
    let mut cinza = img.to_luma8();
    let maior = cinza.width().max(cinza.height());
    if maior > LADO_MAXIMO {
        let k = LADO_MAXIMO as f32 / maior as f32;
        cinza = image::imageops::resize(&cinza, (cinza.width() as f32 * k) as u32, (cinza.height() as f32 * k) as u32, FilterType::Triangle);
    }
    let mut achados: Vec<String> = Vec::new();
    let tentar = |g: &GrayImage, achados: &mut Vec<String>| {
        for conteudo in decodificar(g) {
            if !achados.contains(&conteudo) {
                achados.push(conteudo);
            }
        }
    };
    tentar(&cinza, &mut achados);
    if !achados.is_empty() {
        return achados;
    }
    let bin = binarizar_otsu(&cinza);
    tentar(&bin, &mut achados);
    if achados.is_empty() {
        let raio = (cinza.width().min(cinza.height()) / 30).max(8);
        tentar(&binarizar_local(&cinza, raio, 10), &mut achados);
    }
    if !achados.is_empty() {
        return achados;
    }
    let (w, h) = cinza.dimensions();
    for fator in [1.5f32, 2.0, 0.75, 0.5] {
        let (nw, nh) = ((w as f32 * fator) as u32, (h as f32 * fator) as u32);
        if nw < 120 || nh < 120 || nw.max(nh) > LADO_MAXIMO * 2 {
            continue;
        }
        let r = image::imageops::resize(&cinza, nw, nh, FilterType::Triangle);
        tentar(&r, &mut achados);
        if achados.is_empty() {
            tentar(&binarizar_otsu(&r), &mut achados);
        }
        if achados.is_empty() {
            let raio = (r.width().min(r.height()) / 30).max(8);
            tentar(&binarizar_local(&r, raio, 10), &mut achados);
        }
        if !achados.is_empty() {
            break;
        }
    }
    achados
}

/// Leitura rápida para quadros de vídeo da câmera: uma variação por quadro
/// (0 = original, 1 = Otsu, 2 = binarização local). A câmera manda vários
/// quadros por segundo, então cada um pode ser barato.
pub fn ler_rapido(img: &DynamicImage, variante: u8) -> Vec<String> {
    let mut g = img.to_luma8();
    let maior = g.width().max(g.height());
    if maior > 900 {
        let k = 900.0 / maior as f32;
        g = image::imageops::resize(&g, (g.width() as f32 * k) as u32, (g.height() as f32 * k) as u32, FilterType::Triangle);
    }
    match variante % 3 {
        0 => decodificar(&g),
        1 => decodificar(&binarizar_otsu(&g)),
        _ => {
            let raio = (g.width().min(g.height()) / 30).max(8);
            decodificar(&binarizar_local(&g, raio, 10))
        }
    }
}

fn decodificar(g: &GrayImage) -> Vec<String> {
    let mut prep = rqrr::PreparedImage::prepare(g.clone());
    prep.detect_grids()
        .into_iter()
        .filter_map(|grid| grid.decode().ok().map(|(_, conteudo)| limpar(&conteudo)))
        .filter(|c| !c.is_empty())
        .collect()
}

/// Tira espaços e caracteres invisíveis das pontas (alguns sistemas de caixa
/// gravam um BOM U+FEFF antes do "http://").
pub fn limpar(conteudo: &str) -> String {
    conteudo
        .trim_matches(|c: char| c.is_whitespace() || c.is_control() || matches!(c, '\u{feff}' | '\u{200b}' | '\u{200c}' | '\u{200d}' | '\u{2060}'))
        .to_string()
}

/// Binarização local (média da vizinhança, via imagem integral): resiste a
/// fundo com manchas, sombra e iluminação desigual.
pub fn binarizar_local(g: &GrayImage, raio: u32, folga: i32) -> GrayImage {
    let (w, h) = g.dimensions();
    let largura = (w + 1) as usize;
    let mut ii = vec![0u64; largura * (h + 1) as usize];
    for y in 0..h {
        let mut soma = 0u64;
        for x in 0..w {
            soma += u64::from(g.get_pixel(x, y).0[0]);
            ii[(y as usize + 1) * largura + x as usize + 1] = ii[y as usize * largura + x as usize + 1] + soma;
        }
    }
    let em = |x: u32, y: u32| ii[y as usize * largura + x as usize];
    let mut out = g.clone();
    for y in 0..h {
        for x in 0..w {
            let (x0, y0, x1, y1) = (x.saturating_sub(raio), y.saturating_sub(raio), (x + raio + 1).min(w), (y + raio + 1).min(h));
            let soma = em(x1, y1) + em(x0, y0) - em(x1, y0) - em(x0, y1);
            let media = (soma / u64::from((x1 - x0) * (y1 - y0))) as i32;
            let v = i32::from(g.get_pixel(x, y).0[0]);
            out.put_pixel(x, y, Luma([if v < media - folga { 0 } else { 255 }]));
        }
    }
    out
}

/// Binarização global pelo limiar de Otsu.
pub fn binarizar_otsu(g: &GrayImage) -> GrayImage {
    let mut hist = [0u64; 256];
    for p in g.pixels() {
        hist[p.0[0] as usize] += 1;
    }
    let total: u64 = hist.iter().sum();
    let soma_total: u64 = hist.iter().enumerate().map(|(i, &n)| i as u64 * n).sum();
    let (mut soma_b, mut peso_b, mut melhor, mut limiar) = (0u64, 0u64, 0u128, 127u8);
    for (t, &n) in hist.iter().enumerate() {
        peso_b += n;
        if peso_b == 0 {
            continue;
        }
        let peso_f = total - peso_b;
        if peso_f == 0 {
            break;
        }
        soma_b += t as u64 * n;
        let media_b = soma_b as u128 * 1000 / peso_b as u128;
        let media_f = (soma_total - soma_b) as u128 * 1000 / peso_f as u128;
        let dif = media_b.abs_diff(media_f);
        let var = peso_b as u128 * peso_f as u128 * dif * dif;
        if var > melhor {
            melhor = var;
            limiar = t as u8;
        }
    }
    let mut out = g.clone();
    for p in out.pixels_mut() {
        *p = Luma([if p.0[0] > limiar { 255 } else { 0 }]);
    }
    out
}

#[cfg(test)]
mod testes_limpeza {
    #[test]
    fn tira_bom() {
        assert_eq!(super::limpar("\u{feff}http://www.fazenda.pr.gov.br/nfce/qrcode?p=1 \n"), "http://www.fazenda.pr.gov.br/nfce/qrcode?p=1");
    }
}
