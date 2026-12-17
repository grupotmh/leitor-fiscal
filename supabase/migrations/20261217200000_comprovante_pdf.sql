-- PDF gerado com os dados da página oficial da SEFAZ quando a nota é confirmada.
-- Fica no mesmo bucket privado, em <usuário>/comprovantes/<sha256 do original>.pdf.
alter table public.documentos_fiscais
  add column if not exists comprovante_caminho text
  check (comprovante_caminho is null or comprovante_caminho like '%/comprovantes/%.pdf');
