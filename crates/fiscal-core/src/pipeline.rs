//! Orquestração: junta texto, QR Code, chave, consulta oficial e
//! duplicidade num [`Resultado`] pronto para preencher o lançamento.
//!
//! [`consolidar`] é puro (sem rede, sem OCR) e é a mesma função usada no
//! navegador (WebAssembly) e na linha de comando. [`analisar_arquivo`] faz o
//! caminho completo quando há implementações de OCR, rasterização, consulta
//! e registro de chaves (como na linha de comando).

use crate::chave::{self, ChaveAcesso};
use crate::classificar::{classificar, Classificacao};
use crate::comparar::{comparar, Divergencia};
use crate::formato::{self, Formato};
use crate::pdf;
use crate::qr;
use crate::qr_fiscal::{self, QrFiscal};
use crate::sefaz::{self, DadosOficiais, ResultadoConsulta};
use crate::status::Status;
use crate::texto::normalizar;
use crate::tipos::{Campo, DadosDocumento, FormaPagamento, Leiaute, Origem, TipoDocumento};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

/// Confiança mínima do OCR para aceitar os dados sem revisão.
pub const CONFIANCA_MINIMA_OCR: u8 = 60;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfoArquivo {
    pub nome: String,
    pub formato: Formato,
    pub tamanho: usize,
    /// SHA-256 do arquivo original, que é guardado sem alteração.
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextoLido {
    pub origem: Origem,
    pub texto: String,
    /// Para OCR, a confiança média informada pelo Tesseract (0–100).
    pub confianca: u8,
    pub pagina: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct EntradaConsolidacao {
    pub arquivo: Option<InfoArquivo>,
    pub textos: Vec<TextoLido>,
    pub qr_conteudos: Vec<String>,
    pub consulta: Option<ResultadoConsulta>,
    /// A chave (ou o arquivo) já existe em outro lançamento.
    pub duplicado: bool,
    pub duplicado_detalhe: Option<String>,
}

/// Sugestão para o formulário de lançamento financeiro.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SugestaoLancamento {
    pub fornecedor: Option<String>,
    pub cnpj: Option<String>,
    pub numero_documento: Option<String>,
    pub data: Option<String>,
    pub valor: Option<Decimal>,
    pub desconto: Option<Decimal>,
    pub forma_pagamento: Option<FormaPagamento>,
    pub categoria: String,
    pub descricao: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Resultado {
    pub arquivo: Option<InfoArquivo>,
    pub status: Status,
    pub status_descricao: String,
    /// Por que chegou nesse status, em linguagem simples.
    pub motivos: Vec<String>,
    /// `true` impede salvar o lançamento (documento já lançado).
    pub bloqueado: bool,
    pub tipo: Option<TipoDocumento>,
    pub leiaute: Leiaute,
    pub chave: Option<ChaveAcesso>,
    pub qr_codes: Vec<QrFiscal>,
    /// URL oficial (já validada) que pode ser consultada pela função.
    pub url_consulta: Option<String>,
    /// Dados lidos do documento (texto nativo, OCR, QR e chave).
    pub documento: DadosDocumento,
    pub oficial: Option<DadosOficiais>,
    pub consulta: ResultadoConsulta,
    pub divergencias: Vec<Divergencia>,
    /// Dados finais para o lançamento: os oficiais quando confirmados.
    pub dados: DadosDocumento,
    pub lancamento: SugestaoLancamento,
    pub avisos: Vec<String>,
}

/// Junta tudo e decide o status. Não faz rede nem OCR.
pub fn consolidar(e: EntradaConsolidacao) -> Resultado {
    let mut avisos: Vec<String> = Vec::new();
    let mut motivos: Vec<String> = Vec::new();

    // QR Codes fiscais.
    let qrs: Vec<QrFiscal> = e.qr_conteudos.iter().filter_map(|c| qr_fiscal::interpretar(c)).collect();

    // Melhor texto: nativo primeiro, depois OCR (todas as páginas juntas).
    let mut textos = e.textos.clone();
    textos.sort_by_key(|t| match t.origem {
        Origem::TextoNativo => 0,
        Origem::Ocr => 1,
        _ => 2,
    });
    let origem_texto = textos.first().map(|t| t.origem).unwrap_or(Origem::Ocr);
    let conf_texto = if textos.is_empty() {
        0
    } else {
        (textos.iter().filter(|t| t.origem == origem_texto).map(|t| t.confianca as u32).sum::<u32>()
            / textos.iter().filter(|t| t.origem == origem_texto).count().max(1) as u32) as u8
    };
    let texto: String = textos.iter().filter(|t| t.origem == origem_texto).map(|t| t.texto.as_str()).collect::<Vec<_>>().join("\n");
    // Quando o texto nativo é pobre, o OCR complementa.
    let texto_ocr: String = textos.iter().filter(|t| t.origem == Origem::Ocr).map(|t| t.texto.as_str()).collect::<Vec<_>>().join("\n");

    let mut doc = crate::extrair::extrair(&texto, origem_texto, conf_texto.max(1));
    if origem_texto != Origem::Ocr && !texto_ocr.is_empty() {
        let complemento = crate::extrair::extrair(&texto_ocr, Origem::Ocr, textos.iter().find(|t| t.origem == Origem::Ocr).map(|t| t.confianca).unwrap_or(50));
        completar(&mut doc, complemento);
    }

    // Chave: QR Code > texto. Chave com dígito inválido nunca é aceita.
    let chave: Option<ChaveAcesso> = qrs
        .iter()
        .find_map(|q| q.chave.clone())
        .or_else(|| doc.chave.as_deref().and_then(|c| chave::validar(c).ok()))
        .or_else(|| {
            // Chave digitada pelo funcionário (foto sem QR nem chave legíveis).
            let digitada = e.textos.iter().filter(|t| t.origem == Origem::Usuario).find_map(|t| chave::encontrar(&t.texto).into_iter().next())?;
            avisos.push("Chave de acesso digitada pelo funcionário. Confira com a nota.".into());
            Some(digitada)
        })
        .or_else(|| chave::encontrar(&texto_ocr).into_iter().next())
        .or_else(|| {
            // Um dígito mal lido: recupera só se bater com CNPJ, série e número da própria nota.
            let pistas = chave::Pistas {
                cnpj: doc.cnpj.as_ref().map(|c| c.valor.clone()),
                serie: doc.serie.as_ref().map(|c| c.valor),
                numero: doc.numero.as_ref().map(|c| c.valor),
            };
            let c = chave::recuperar(&format!("{texto}\n{texto_ocr}"), &pistas)?;
            avisos.push("A chave de acesso tinha um dígito mal lido e foi corrigida conferindo CNPJ, série e número da nota. Confira.".into());
            Some(c)
        });
    if let Some(c) = &chave {
        // Data ilegível ou de outro mês: procura no texto uma data do mês da chave.
        let (a, m) = c.ano_mes();
        let do_mes = doc.data_emissao.as_ref().is_some_and(|d| d.valor.starts_with(&format!("{a:04}-{m:02}")));
        if !do_mes {
            if let Some(v) = crate::extrair::data_do_mes(&format!("{texto}\n{texto_ocr}"), a, m) {
                doc.data_emissao = Some(Campo::novo(v, origem_texto, 70));
            }
        }
        aplicar_chave(&mut doc, c, &mut avisos);
    }
    for q in &qrs {
        if doc.valor_total.is_none() {
            if let Some(v) = q.valor_total {
                doc.valor_total = Some(Campo::novo(v, Origem::QrCode, 90));
            }
        }
    }

    let todo_texto = format!("{texto}\n{texto_ocr}");
    let class: Classificacao = classificar(&todo_texto, chave.as_ref(), &qrs);
    motivos.extend(class.motivos.iter().cloned());

    // URL oficial para consulta (validada pela lista de domínios fiscais).
    let url_consulta = qrs.iter().filter_map(|q| q.url.as_deref()).find_map(|u| sefaz::url_autorizada(&sefaz::https_oficial(u), &[]).ok()).map(|u| u.to_string());
    for q in &qrs {
        if let Some(u) = &q.url {
            if let Err(m) = sefaz::url_autorizada(&sefaz::https_oficial(u), &[]) {
                avisos.push(format!("O QR Code aponta para um endereço que não será consultado: {m}."));
            }
        }
    }
    if let (Some(c), Some(u)) = (&chave, url_consulta.as_deref().and_then(|u| url::Url::parse(u).ok())) {
        if let (Some(uf_ch), Some(uf_url)) = (c.uf(), sefaz::uf_do_dominio(&u)) {
            if uf_ch != uf_url {
                avisos.push(format!("A chave é de {uf_ch}, mas o QR Code aponta para a SEFAZ de {uf_url}."));
            }
        }
    }

    let consulta = e.consulta.clone().unwrap_or_else(|| ResultadoConsulta::NaoConsultado {
        motivo: if url_consulta.is_some() { "consulta não solicitada".into() } else { "o documento não tem QR Code com endereço oficial".into() },
    });
    let oficial = match &consulta {
        ResultadoConsulta::Encontrado(o) => {
            // A página precisa mostrar a mesma chave do documento.
            let mesma = match (&chave, &o.dados.chave) {
                (Some(c), Some(oc)) => &c.valor == oc,
                (None, Some(_)) => true,
                _ => false,
            };
            if mesma && o.chave_confere {
                Some(o.clone())
            } else {
                avisos.push("A página oficial não mostrou a mesma chave de acesso do documento.".into());
                None
            }
        }
        _ => None,
    };
    match &consulta {
        ResultadoConsulta::Captcha { .. } => motivos.push("A consulta oficial pede CAPTCHA; o leitor não contorna isso e usou os dados do próprio documento.".into()),
        ResultadoConsulta::Indisponivel { detalhe } => motivos.push(format!("Consulta oficial indisponível ({detalhe}); usados os dados do próprio documento.")),
        ResultadoConsulta::NaoEncontrado { detalhe, .. } => motivos.push(format!("Consulta oficial sem confirmação: {detalhe}.")),
        _ => {}
    }

    let divergencias = oficial.as_ref().map(|o| comparar(&doc, &o.dados)).unwrap_or_default();
    let dados = match &oficial {
        Some(o) => mesclar_oficial(&doc, &o.dados),
        None => doc.clone(),
    };

    // ---------- Decisão do status ----------
    let homologacao = qrs.iter().any(|q| q.homologacao());
    let situacao_ruim = oficial.as_ref().and_then(|o| o.situacao.as_deref()).filter(|s| *s != "Autorizada");
    let ocr_fraco = origem_texto == Origem::Ocr && conf_texto < CONFIANCA_MINIMA_OCR;
    let precisa_chave = matches!(class.tipo, Some(TipoDocumento::NFe) | Some(TipoDocumento::NFCe));

    let mut manual: Vec<String> = Vec::new();
    if e.duplicado {
        manual.push(e.duplicado_detalhe.clone().unwrap_or_else(|| "Este documento já foi lançado.".into()));
    }
    if homologacao {
        manual.push("O QR Code é de ambiente de homologação (teste): o documento não tem valor fiscal.".into());
    }
    if let Some(s) = situacao_ruim {
        manual.push(format!("A página oficial informa a situação \"{s}\"."));
    }
    if class.nao_fiscal {
        manual.push("O próprio documento diz que não tem valor fiscal.".into());
    }
    if dados.valor_total.is_none() {
        manual.push("Não foi possível ler o valor total.".into());
    }
    if dados.data_emissao.is_none() {
        manual.push("Não foi possível ler a data de emissão.".into());
    }
    if dados.cnpj.is_none() && dados.fornecedor.is_none() {
        manual.push("Não foi possível identificar o fornecedor.".into());
    }
    if precisa_chave && chave.is_none() {
        manual.push("A chave de acesso não foi lida: sem ela não dá para garantir que a nota não foi lançada antes.".into());
    }
    if class.tipo.is_none() {
        manual.push("O arquivo não parece ser NF-e, NFC-e nem NFS-e.".into());
    }
    if ocr_fraco && oficial.is_none() {
        manual.push(format!("A leitura por OCR ficou com confiança baixa ({conf_texto}%). Confira os campos."));
    }

    let graves = divergencias.iter().any(|d| d.grave);
    let bloqueio = e.duplicado || homologacao || situacao_ruim.is_some() || class.nao_fiscal;
    let confirmado = oficial.as_ref().is_some_and(|o| o.chave_confere && o.dados.valor_total.is_some());
    let status = if bloqueio {
        Status::RevisaoManual
    } else if graves {
        Status::DivergenciaEncontrada
    } else if !manual.is_empty() {
        Status::RevisaoManual
    } else if confirmado {
        Status::ConfirmadoSefaz
    } else {
        Status::DadosExtraidos
    };
    motivos.extend(manual);
    if graves {
        motivos.push("Há diferença entre o documento e a página oficial: confira antes de lançar.".into());
    }
    if status == Status::ConfirmadoSefaz {
        motivos.push(match class.tipo {
            Some(TipoDocumento::NFSe) => "Confirmado no portal oficial da NFS-e com a mesma chave e os mesmos valores.".into(),
            _ => "Confirmado na página pública da SEFAZ com a mesma chave e os mesmos valores.".into(),
        });
    } else if status == Status::DadosExtraidos {
        motivos.push("Dados lidos do próprio documento, sem confirmação oficial.".into());
    }
    avisos.extend(dados.avisos.iter().cloned());
    avisos.dedup();

    let lancamento = sugerir(&dados, chave.as_ref(), &todo_texto);
    Resultado {
        arquivo: e.arquivo,
        status,
        status_descricao: status.descricao().into(),
        motivos,
        bloqueado: e.duplicado,
        tipo: class.tipo,
        leiaute: class.leiaute,
        chave,
        qr_codes: qrs,
        url_consulta,
        documento: doc,
        oficial,
        consulta,
        divergencias,
        dados,
        lancamento,
        avisos,
    }
}

fn completar(base: &mut DadosDocumento, extra: DadosDocumento) {
    macro_rules! se_vazio {
        ($($f:ident),*) => { $( if base.$f.is_none() { base.$f = extra.$f.clone(); } )* };
    }
    se_vazio!(fornecedor, cnpj, numero, serie, data_emissao, valor_total, desconto, chave);
    if base.pagamentos.is_empty() {
        base.pagamentos = extra.pagamentos;
    }
    if base.itens.is_empty() {
        base.itens = extra.itens;
    }
}

/// CNPJ, número e série gravados na chave valem mais que o texto lido.
fn aplicar_chave(doc: &mut DadosDocumento, c: &ChaveAcesso, avisos: &mut Vec<String>) {
    doc.chave = Some(c.valor.clone());
    let emit = c.documento_emitente().to_string();
    match &doc.cnpj {
        Some(x) if x.valor != emit => {
            avisos.push(format!("O CNPJ lido no texto ({}) é diferente do CNPJ da chave ({emit}); vale o da chave.", x.valor));
            doc.cnpj = Some(Campo::novo(emit, Origem::ChaveAcesso, 98));
        }
        None => doc.cnpj = Some(Campo::novo(emit, Origem::ChaveAcesso, 98)),
        _ => {}
    }
    match &doc.numero {
        Some(n) if n.valor != c.numero() => {
            avisos.push(format!("O número lido ({}) é diferente do número da chave ({}); vale o da chave.", n.valor, c.numero()));
            doc.numero = Some(Campo::novo(c.numero(), Origem::ChaveAcesso, 98));
        }
        None => doc.numero = Some(Campo::novo(c.numero(), Origem::ChaveAcesso, 98)),
        _ => {}
    }
    if let Some(s) = c.serie() {
        if doc.serie.as_ref().is_none_or(|x| x.valor != s) {
            doc.serie = Some(Campo::novo(s, Origem::ChaveAcesso, 98));
        }
    }
    if let Some(d) = &doc.data_emissao {
        let (a, m) = c.ano_mes();
        if !d.valor.starts_with(&format!("{a:04}-{m:02}")) {
            avisos.push(format!("A data lida ({}) não é do mês gravado na chave ({m:02}/{a}).", &d.valor[..d.valor.len().min(10)]));
        }
    }
}

/// Dados finais: o oficial vale; o que a página não trouxe vem do documento.
fn mesclar_oficial(doc: &DadosDocumento, of: &DadosDocumento) -> DadosDocumento {
    let mut r = of.clone();
    completar(&mut r, doc.clone());
    r.avisos = Vec::new();
    r
}

fn sugerir(d: &DadosDocumento, chave: Option<&ChaveAcesso>, texto: &str) -> SugestaoLancamento {
    let t = normalizar(&format!(
        "{} {} {}",
        d.fornecedor.as_ref().map(|f| f.valor.as_str()).unwrap_or(""),
        d.itens.iter().map(|i| i.descricao.as_str()).collect::<Vec<_>>().join(" "),
        texto
    ));
    let cat = [
        (&["POSTO", "COMBUST", "GASOLINA", "ETANOL", "DIESEL"][..], "Combustível"),
        (&["HOTEL", "POUSADA", "HOSPED", "DIARIA"][..], "Hospedagem"),
        (&["PEDAGIO", "CONCESSIONARIA RODOV", "PRACA"][..], "Pedágio"),
        (&["ESTACION", "PARK"][..], "Estacionamento"),
        (&["UBER", "TAXI", "99 TECNOLOGIA", "99APP", "CABIFY"][..], "Táxi / app"),
        (&["RESTAURANTE", "LANCHONETE", "BUFFET", "REFEICAO", "PADARIA", "CAFE", "PIZZ", "CHURRASC", "LANCHE"][..], "Alimentação"),
        (&["PAPELARIA", "MATERIAL DE ESCRITORIO", "KALUNGA"][..], "Material de escritório"),
    ]
    .iter()
    .find(|(ks, _)| ks.iter().any(|k| t.contains(k)))
    .map(|(_, c)| *c)
    .unwrap_or("Outros");
    let fornecedor = d.fornecedor.as_ref().map(|f| f.valor.clone());
    SugestaoLancamento {
        descricao: match (&fornecedor, chave) {
            (Some(f), Some(c)) => format!("{} · {} nº {}", f, c.tipo.nome(), c.numero()),
            (Some(f), None) => f.clone(),
            (None, Some(c)) => format!("{} nº {}", c.tipo.nome(), c.numero()),
            (None, None) => "Despesa com nota fiscal".into(),
        },
        fornecedor,
        cnpj: d.cnpj.as_ref().map(|c| c.valor.clone()),
        numero_documento: d.numero.as_ref().map(|n| n.valor.to_string()),
        data: d.data_emissao.as_ref().map(|x| x.valor[..x.valor.len().min(10)].to_string()),
        valor: d.valor_total.as_ref().map(|v| v.valor),
        desconto: d.desconto.as_ref().map(|v| v.valor),
        forma_pagamento: d.pagamentos.first().map(|p| p.forma),
        categoria: cat.into(),
    }
}

// ---------------------------------------------------------------------------
// Caminho completo, com OCR e consulta plugáveis (linha de comando e testes).
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextoOcr {
    pub texto: String,
    pub confianca: u8,
}

/// OCR de uma imagem (PNG/JPEG/WebP). Implementações: tesseract.js no
/// navegador, executável `tesseract -l por` na linha de comando.
pub trait Ocr {
    fn reconhecer(&self, imagem: &[u8]) -> Result<TextoOcr, String>;
}

/// Converte páginas de PDF em imagens PNG (pdf.js ou `pdftoppm`).
pub trait Rasterizador {
    fn paginas(&self, pdf: &[u8], max_paginas: usize) -> Result<Vec<Vec<u8>>, String>;
}

/// Busca a página pública oficial (já validada por [`sefaz::url_autorizada`]).
pub trait ConsultaOficial {
    fn consultar(&self, url: &str, chave: Option<&str>) -> ResultadoConsulta;
}

/// Verifica duplicidade (no banco, a chave de acesso é única).
pub trait RegistroChaves {
    fn ja_lancada(&self, chave: Option<&str>, sha256: &str) -> Option<String>;
}

#[derive(Debug, Clone)]
pub struct Opcoes {
    pub consultar_oficial: bool,
    pub max_paginas: usize,
}

impl Default for Opcoes {
    fn default() -> Self {
        Opcoes { consultar_oficial: true, max_paginas: 3 }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ErroLeitura {
    #[error(transparent)]
    Formato(#[from] formato::ErroFormato),
    #[error("{0}")]
    Arquivo(String),
}

pub fn analisar_arquivo(
    bytes: &[u8],
    nome: &str,
    opcoes: &Opcoes,
    ocr: &dyn Ocr,
    raster: &dyn Rasterizador,
    consulta: &dyn ConsultaOficial,
    registro: &dyn RegistroChaves,
) -> Result<Resultado, ErroLeitura> {
    let formato = formato::detectar(bytes)?;
    let arquivo = InfoArquivo { nome: nome.to_string(), formato, tamanho: bytes.len(), sha256: formato::sha256_hex(bytes) };
    let mut entrada = EntradaConsolidacao { arquivo: Some(arquivo.clone()), ..Default::default() };
    let mut avisos_extra = Vec::new();
    if let Some(a) = formato::conferir_extensao(nome, formato) {
        avisos_extra.push(a);
    }

    let imagens: Vec<Vec<u8>> = if formato == Formato::Pdf {
        let tp = pdf::extrair_texto(bytes).map_err(ErroLeitura::Arquivo)?;
        for p in tp.paginas.iter().filter(|p| p.texto_util) {
            entrada.textos.push(TextoLido { origem: Origem::TextoNativo, texto: p.texto.clone(), confianca: 100, pagina: Some(p.numero) });
        }
        // As páginas viram imagem para ler o QR Code e, se preciso, OCR.
        let imgs = raster.paginas(bytes, opcoes.max_paginas.min(pdf::MAX_PAGINAS)).unwrap_or_else(|e| {
            avisos_extra.push(format!("Não consegui converter o PDF em imagem: {e}"));
            Vec::new()
        });
        let precisa_ocr = tp.paginas.iter().all(|p| !p.texto_util);
        if precisa_ocr {
            for (i, img) in imgs.iter().enumerate() {
                if let Ok(t) = ocr.reconhecer(img) {
                    entrada.textos.push(TextoLido { origem: Origem::Ocr, texto: t.texto, confianca: t.confianca, pagina: Some(i as u32 + 1) });
                }
            }
        }
        imgs
    } else {
        let t = ocr.reconhecer(bytes).map_err(ErroLeitura::Arquivo)?;
        entrada.textos.push(TextoLido { origem: Origem::Ocr, texto: t.texto, confianca: t.confianca, pagina: None });
        vec![bytes.to_vec()]
    };
    for img in &imagens {
        if let Ok(qs) = qr::ler_de_bytes(img) {
            for q in qs {
                if !entrada.qr_conteudos.contains(&q) {
                    entrada.qr_conteudos.push(q);
                }
            }
        }
    }

    // Primeira passada: descobre chave e URL oficial.
    let previa = consolidar(entrada.clone());
    if let Some(det) = registro.ja_lancada(previa.chave.as_ref().map(|c| c.valor.as_str()), &arquivo.sha256) {
        entrada.duplicado = true;
        entrada.duplicado_detalhe = Some(det);
    }
    if opcoes.consultar_oficial && !entrada.duplicado {
        if let Some(u) = &previa.url_consulta {
            entrada.consulta = Some(consulta.consultar(u, previa.chave.as_ref().map(|c| c.valor.as_str())));
        }
    }
    let mut r = consolidar(entrada);
    r.avisos.extend(avisos_extra);
    Ok(r)
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::sefaz;
    use std::str::FromStr;

    const CHAVE: &str = "41261200000000000191650010000001231123456780";

    fn texto_cupom(total: &str) -> String {
        format!(
            "AUTO POSTO EXEMPLO LTDA\nCNPJ: 00.000.000/0001-91\nDANFE NFC-e - Documento Auxiliar da Nota Fiscal de Consumidor Eletrônica\n1 GASOLINA COMUM 38,500 L x 6,39 246,02\nValor a pagar R$ {total}\nFORMA DE PAGAMENTO\nCartão de Crédito {total}\nNFC-e nº 000000123 Série 001 14/12/2026 08:12:45"
        )
    }

    fn entrada(total: &str, consulta: Option<ResultadoConsulta>) -> EntradaConsolidacao {
        EntradaConsolidacao {
            arquivo: None,
            textos: vec![TextoLido { origem: Origem::Ocr, texto: texto_cupom(total), confianca: 88, pagina: None }],
            qr_conteudos: vec![format!("https://www.fazenda.pr.gov.br/nfce/qrcode?p={CHAVE}|2|1|1|ABC")],
            consulta,
            duplicado: false,
            duplicado_detalhe: None,
        }
    }

    fn pagina_oficial(total: &str) -> ResultadoConsulta {
        let html = format!(
            "<html><body><div class='txtTopo'>AUTO POSTO EXEMPLO LTDA</div><div>CNPJ: 00.000.000/0001-91</div>\
             <div>Valor a pagar R$: {total}</div><div>Emissão: 14/12/2026 08:12:45</div><div>Situação: Autorizada</div>\
             <div>4126 1200 0000 0000 0191 6500 1000 0001 2311 2345 6780</div></body></html>"
        );
        sefaz::analisar_pagina(&html, "https://www.fazenda.pr.gov.br/nfce/qrcode?p=x", Some(CHAVE))
    }

    #[test]
    fn chave_digitada_pelo_funcionario() {
        let e = EntradaConsolidacao {
            textos: vec![
                TextoLido { origem: Origem::Ocr, texto: "POSTO TOP GAS LTDA\nDANFE NFC-e\nValor a Pagar R$ 335,24".into(), confianca: 60, pagina: None },
                TextoLido { origem: Origem::Usuario, texto: "Chave de acesso: 4126 0303 0686 6100 0147 6500 2000 1484 5513 2689 4968".into(), confianca: 100, pagina: None },
            ],
            ..Default::default()
        };
        let r = consolidar(e);
        assert_eq!(r.chave.unwrap().valor, "41260303068661000147650020001484551326894968");
        assert!(r.avisos.iter().any(|a| a.contains("digitada")));
    }

    #[test]
    fn sem_consulta_fica_dados_extraidos() {
        let r = consolidar(entrada("246,02", None));
        assert_eq!(r.status, Status::DadosExtraidos, "{:?}", r.motivos);
        assert_eq!(r.chave.as_ref().unwrap().valor, CHAVE);
        assert!(r.url_consulta.is_some());
        assert_eq!(r.lancamento.valor, Some(Decimal::from_str("246.02").unwrap()));
        assert_eq!(r.lancamento.categoria, "Combustível");
        assert!(r.oficial.is_none());
    }

    #[test]
    fn confirmado_so_com_pagina_oficial_igual() {
        let r = consolidar(entrada("246,02", Some(pagina_oficial("246,02"))));
        assert_eq!(r.status, Status::ConfirmadoSefaz, "{:?}", r.motivos);
        assert_eq!(r.oficial.as_ref().unwrap().situacao.as_deref(), Some("Autorizada"));
    }

    #[test]
    fn divergencia_de_valor() {
        let r = consolidar(entrada("264,02", Some(pagina_oficial("246,02"))));
        assert_eq!(r.status, Status::DivergenciaEncontrada);
        assert!(r.divergencias.iter().any(|d| d.campo == "valor total" && d.grave));
        // O dado final para o lançamento é o oficial.
        assert_eq!(r.dados.valor_total.unwrap().valor, Decimal::from_str("246.02").unwrap());
    }

    #[test]
    fn captcha_cai_para_dados_extraidos() {
        let r = consolidar(entrada("246,02", Some(ResultadoConsulta::Captcha { url: "https://www.fazenda.pr.gov.br/x".into() })));
        assert_eq!(r.status, Status::DadosExtraidos);
        assert!(r.motivos.iter().any(|m| m.contains("CAPTCHA")));
    }

    #[test]
    fn indisponivel_usa_ocr() {
        let r = consolidar(entrada("246,02", Some(ResultadoConsulta::Indisponivel { detalhe: "tempo esgotado".into() })));
        assert_eq!(r.status, Status::DadosExtraidos);
        assert_eq!(r.dados.valor_total.unwrap().origem, Origem::Ocr);
    }

    #[test]
    fn duplicado_bloqueia() {
        let mut e = entrada("246,02", Some(pagina_oficial("246,02")));
        e.duplicado = true;
        let r = consolidar(e);
        assert!(r.bloqueado);
        assert_eq!(r.status, Status::RevisaoManual);
    }

    #[test]
    fn homologacao_nao_vale() {
        let mut e = entrada("246,02", None);
        e.qr_conteudos = vec![format!("https://www.fazenda.pr.gov.br/nfce/qrcode?p={CHAVE}|2|2|1|ABC")];
        assert_eq!(consolidar(e).status, Status::RevisaoManual);
    }

    #[test]
    fn pagina_com_outra_chave_nao_confirma() {
        let html = "<html><body><div>Valor a pagar R$: 246,02</div><div>Situação: Autorizada</div></body></html>";
        let c = sefaz::analisar_pagina(html, "https://www.fazenda.pr.gov.br/x", Some(CHAVE));
        let r = consolidar(entrada("246,02", Some(c)));
        assert_ne!(r.status, Status::ConfirmadoSefaz);
    }

    #[test]
    fn nunca_inventa_codigo_100() {
        for consulta in [None, Some(pagina_oficial("246,02")), Some(ResultadoConsulta::Captcha { url: "https://x.fazenda.pr.gov.br".into() })] {
            let json = serde_json::to_string(&consolidar(entrada("246,02", consulta))).unwrap();
            assert!(!json.contains("cStat") && !json.contains("\"100\"") && !json.to_lowercase().contains("autorizado o uso"), "{json}");
        }
    }

    #[test]
    fn ocr_fraco_pede_revisao() {
        let mut e = entrada("246,02", None);
        e.textos[0].confianca = 40;
        assert_eq!(consolidar(e).status, Status::RevisaoManual);
    }
}
