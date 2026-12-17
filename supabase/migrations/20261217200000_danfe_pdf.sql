-- DANFE NFC-e (PDF) gerado com os dados da página oficial da SEFAZ quando a nota
-- é confirmada. Fica no mesmo bucket privado, em <usuário>/danfe/<sha256 do original>.pdf.
alter table public.documentos_fiscais
  add column if not exists danfe_caminho text
  check (danfe_caminho is null or danfe_caminho like '%/danfe/%.pdf');
