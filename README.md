# Leitor fiscal (Rust) — anexar notas no lançamento de despesas

O funcionário anexa a nota (PDF, PNG, JPEG ou WebP). O leitor identifica se é
NF-e, NFC-e ou NFS-e e valida a chave de acesso. Depois lê o QR Code e o texto
(nativo do PDF ou por OCR em português) e, quando o QR Code traz um endereço
oficial, confere os dados na página pública. Com isso preenche o formulário de
lançamento. O arquivo original fica guardado sem alteração.

Só usa ferramentas gratuitas e de código aberto. Não usa API paga nem exige
certificado digital.

## Como funciona

```
Navegador do funcionário (Netlify, site estático)
 ├─ fiscal-wasm (Rust → WebAssembly)
 │    formato · texto do PDF (lopdf) · QR Code (rqrr) · chave · extração · status
 ├─ pdf.js        → páginas do PDF em imagem (QR Code e OCR)
 ├─ tesseract.js  → OCR com idioma "por" (Tesseract em WebAssembly)
 └─ Supabase      → login, arquivo original (Storage), documentos, itens, lançamentos
        │
        └─ POST /.netlify/functions/consulta-fiscal   (só quando o QR tem URL oficial)
             Função Rust: domínios fiscais autorizados, HTTPS com certificado
             verificado, sem CAPTCHA, resposta assinada (HMAC) para o banco
```

A leitura e o OCR rodam no aparelho do funcionário, sem custo de servidor. Só a
consulta à página oficial passa pela função, porque o navegador não pode chamar
o site da SEFAZ diretamente.

## Pastas

| Pasta | O que é |
|---|---|
| `crates/fiscal-core` | Núcleo em Rust puro, usado no navegador, na função e na linha de comando |
| `crates/fiscal-wasm` | Ponte WebAssembly para o navegador |
| `crates/fiscal-consulta` | Busca segura da página oficial (reqwest + rustls) |
| `crates/fiscal-cli` | `leitor-fiscal`: linha de comando com Tesseract e pdftoppm (lotes e testes) |
| `netlify/functions/consulta-fiscal` | Função Netlify em Rust |
| `supabase/migrations` | Tabelas, regras de acesso (RLS), unicidade da chave e bucket do original |
| `supabase/tests` | Testes da migração num Postgres comum |
| `web/` | Formulário de lançamento (`lancamento.html`) e módulo `leitor-fiscal.js` |
| `testdata/` | Notas de teste (fictícias, marcadas "sem valor fiscal") |

## Os 14 pontos pedidos

1. **Formatos aceitos:** PDF, PNG, JPEG e WebP, reconhecidos pela assinatura do arquivo e não pela extensão (`formato.rs`). Arquivos de até 15 MB.
2. **Texto do PDF:** o texto nativo sai com `lopdf` (`pdf.rs`). Página sem texto legível vira imagem (pdf.js ou pdftoppm) e vai para o OCR. A página também vira imagem para a leitura do QR Code.
3. **QR Code:** lido com **rqrr** (`qr.rs`). Se a primeira tentativa falhar, o leitor tenta de novo com a imagem binarizada (Otsu) e em outras escalas.
4. **OCR:** **Tesseract** com o idioma `por`. No navegador é o tesseract.js; na linha de comando, o executável `tesseract`.
5. **Tipo e leiaute:**
   - Tipos: NF-e (55), NFC-e (65) e NFS-e.
   - Leiautes: DANFE, DANFE NFC-e normal e de contingência, DANFSe nacional, NFS-e municipal, página de consulta e cupom não fiscal (`classificar.rs`).
6. **Chave de acesso** (`chave.rs`):
   - NF-e e NFC-e têm 44 posições, com dígito módulo 11, UF, mês, modelo, tipo de emissão e CNPJ/CPF do emitente.
   - A NFS-e nacional tem 50 posições.
   - O CNPJ alfanumérico (IN RFB 2.229/2024) é aceito.
7. **Consulta oficial:**
   - Só domínios de SEFAZ, SVRS, Portal NF-e e Portal da NFS-e (`sefaz.rs`), por HTTPS na porta 443.
   - Sem IP, sem usuário/senha na URL e no máximo 3 redirecionamentos, todos conferidos.
   - Certificado verificado (TLS 1.2 ou superior), tempo limite e corpo de no máximo 2 MiB.
   - **CAPTCHA não é contornado**: o resultado vira "captcha" e o leitor usa os dados do próprio documento.
8. **Extração** (`extrair.rs`): fornecedor, CNPJ, número, série, data de emissão, valor total, desconto, itens e forma de pagamento (códigos `tPag`). Cada campo registra a origem e a confiança.
9. **Comparação:** os dados da nota são confrontados com os da página oficial (`comparar.rs`). São graves as diferenças em chave, CNPJ, número, data e valor.
10. **Plano B:** se a consulta falhar, der CAPTCHA ou não encontrar a nota, ficam os dados do texto e do OCR, com o motivo registrado.
11. **Status** (`status.rs` e `pipeline.rs`):
    - **Confirmado na SEFAZ**
    - **Dados extraídos**
    - **Divergência encontrada**
    - **Revisão manual necessária**
12. **Duplicidade e valores:**
    - No banco, `chave_acesso` e o SHA-256 do arquivo são `UNIQUE`. Notas sem chave (NFS-e municipal) não podem repetir emitente + número.
    - Os valores usam `rust_decimal` no Rust, `numeric(14,2)` no banco e texto decimal no JavaScript. Nunca `f64`.
13. **Nunca "autorizado" sem confirmação:**
    - O leitor não gera `cStat` nem "100". A situação só existe quando foi lida da página oficial.
    - O banco só aceita `confirmado_sefaz` com a confirmação **assinada pela função** (HMAC) e com a mesma chave e o mesmo valor.
    - Se o funcionário alterar o valor, o lançamento cai para revisão manual.
14. **Lançamento:**
    - O formulário vem preenchido e o funcionário confere antes de enviar.
    - O original sobe primeiro para o bucket privado `documentos-fiscais/<usuário>/<sha256>.<ext>`, que não aceita alteração nem exclusão.
    - O documento, os itens e o lançamento ficam ligados entre si.

## Instalação

### 1. Supabase
1. No SQL Editor, rode `supabase/migrations/20261217000000_leitor_fiscal.sql`.
2. Gere um segredo longo, de 32 caracteres ou mais, por exemplo com `openssl rand -hex 32`, e grave-o no banco:
   ```sql
   insert into privado.config (chave, valor) values ('consulta_hmac', '<segredo>');
   ```
3. Cadastre os perfis (`public.perfis`). Quem tiver `papel = 'financeiro'` vê e revisa tudo.

### 2. WebAssembly
```bash
rustup target add wasm32-unknown-unknown
cargo install wasm-pack
wasm-pack build crates/fiscal-wasm --target web --release --out-dir ../../web/pkg
```
O resultado fica em `web/pkg/`. Publique essa pasta junto com o site.

### 3. Netlify
1. Ligue o repositório. O `netlify.toml` já aponta o site para `web/` e as funções para `netlify/functions`.
2. Defina as variáveis de ambiente:
   - `SUPABASE_URL` e `SUPABASE_ANON_KEY`;
   - `CONSULTA_HMAC_SECRET`: o **mesmo** segredo gravado no passo 1;
   - `ORIGEM_PERMITIDA`, por exemplo `https://seu-portal.netlify.app`;
   - opcionais: `DOMINIOS_FISCAIS_EXTRAS`, com domínios `.gov.br` separados por vírgula, e `RAIZES_ICP_BRASIL_PEM`, quando algum órgão usar a cadeia ICP-Brasil.
3. Copie `web/config.example.js` para `web/config.js` e preencha.

### 4. Linha de comando (opcional)
Precisa de `tesseract-ocr`, `tesseract-ocr-por` e `poppler-utils`.
```bash
cargo build --release -p fiscal-cli
./target/release/leitor-fiscal analisar notas/*.pdf fotos/*.jpg --registro chaves.json --resumo
```

## Testes

```bash
cargo test --workspace      # 54 testes: núcleo, consulta, função e ponta a ponta com OCR real
cargo clippy --workspace --all-targets
# Banco (Postgres local):
psql -f supabase/tests/stub_supabase.sql && psql -f supabase/migrations/*.sql && psql -f supabase/tests/testes.sql
```

Os testes de banco comprovam que o banco:
- recusa a mesma chave duas vezes;
- recusa "confirmado" sem assinatura ou com valor adulterado e aceita com assinatura válida;
- bloqueia a pasta de outro usuário no Storage;
- impede apagar o original;
- soma decimais sem erro;
- esconde os documentos de outros colaboradores.

## Limitações conhecidas

- **WebAssembly não compilado aqui.** O ambiente onde fiz o projeto não baixa o alvo `wasm32`. O código da ponte compila e foi testado no alvo nativo, mas o primeiro `wasm-pack build` pode precisar de ajuste pequeno.
- **Consulta às SEFAZ reais não testada.** A rede deste ambiente bloqueia os sites `.gov.br`. A leitura da página foi testada com HTML no padrão dos portais de NFC-e, e cada estado tem leiaute próprio, então é esperado ajustar `sefaz.rs` estado a estado. Vários estados exigem CAPTCHA ou JavaScript para consultar: nesses casos o status fica "dados extraídos", por decisão de não contornar CAPTCHA.
- **NF-e (modelo 55) não tem QR Code.** A chave sai do texto do DANFE, mas a consulta pública da NF-e no Portal Nacional exige CAPTCHA. Por isso a NF-e fica em "dados extraídos", a menos que surja uma consulta pública sem CAPTCHA.
- **NFS-e:** a chave nacional de 50 posições usa dígito módulo 11, conforme o leiaute nacional; vale conferir com a nota técnica vigente. As NFS-e municipais não têm chave, e a duplicidade é controlada por emitente + número.
- **Funções Rust na Netlify** ainda são recurso experimental.
- **Lista de domínios fiscais:** está em `DOMINIOS_FISCAIS` e precisa de manutenção quando algum órgão mudar de endereço.
- **OCR no navegador:** o tesseract.js baixa o idioma português (cerca de 15 MB) na primeira vez. Fotos tremidas ou dobradas vão para revisão manual.
