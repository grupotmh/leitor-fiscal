-- DANFE oficial: o PDF salvo pelo "Imprimir" da página da SEFAZ, anexado pelo
-- funcionário depois da confirmação (o site confere chave e valor antes de aceitar).
-- Fica no mesmo bucket privado, em <usuário>/danfe/<sha256 do original>.pdf.
alter table public.documentos_fiscais
  add column if not exists danfe_caminho text
  check (danfe_caminho is null or danfe_caminho like '%/danfe/%.pdf');
