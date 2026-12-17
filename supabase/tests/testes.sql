-- Testes da migração (rode após stub_supabase.sql e a migração).
\set ON_ERROR_STOP 0
grant select, insert, update on all tables in schema public to authenticated;
grant select, insert on storage.objects to authenticated;
insert into auth.users values ('11111111-1111-1111-1111-111111111111', 'ana@x'), ('22222222-2222-2222-2222-222222222222', 'fin@x');
insert into public.perfis values ('11111111-1111-1111-1111-111111111111', 'Ana', 'colaborador'), ('22222222-2222-2222-2222-222222222222', 'Fin', 'financeiro');
insert into privado.config values ('consulta_hmac', 'segredo-de-teste');

set role authenticated;
set request.jwt.claim.sub = '11111111-1111-1111-1111-111111111111';

\echo '--- 1. dados extraídos entra'
insert into public.documentos_fiscais (arquivo_caminho, arquivo_nome, arquivo_mime, arquivo_tamanho, arquivo_sha256, tipo, chave_acesso, status, valor_total, resultado)
values ('11111111-1111-1111-1111-111111111111/aaa.pdf', 'nota.pdf', 'application/pdf', 1000, repeat('a', 64), 'NFC-e', '41261200000000000191650010000001231123456780', 'dados_extraidos', 246.02, '{}');

\echo '--- 2. mesma chave de novo: deve FALHAR (duplicate key)'
insert into public.documentos_fiscais (arquivo_caminho, arquivo_nome, arquivo_mime, arquivo_tamanho, arquivo_sha256, tipo, chave_acesso, status, valor_total, resultado)
values ('11111111-1111-1111-1111-111111111111/bbb.jpg', 'foto.jpg', 'image/jpeg', 1000, repeat('b', 64), 'NFC-e', '41261200000000000191650010000001231123456780', 'dados_extraidos', 246.02, '{}');

\echo '--- 3. confirmado sem assinatura: deve FALHAR'
insert into public.documentos_fiscais (arquivo_caminho, arquivo_nome, arquivo_mime, arquivo_tamanho, arquivo_sha256, tipo, chave_acesso, status, valor_total, resultado)
values ('11111111-1111-1111-1111-111111111111/ccc.pdf', 'n.pdf', 'application/pdf', 1000, repeat('c', 64), 'NFC-e', '42261200000000000353650010000045671876543211', 'confirmado_sefaz', 141.68, '{}');

\echo '--- 4. confirmado com assinatura válida: deve ENTRAR'
\set ts `date -u +%Y-%m-%dT%H:%M:%SZ`
\set ass `printf '%s' "42261200000000000353650010000045671876543211|141.68|Autorizada|$(date -u +%Y-%m-%dT%H:%M:%SZ)" | openssl dgst -sha256 -hmac segredo-de-teste | sed 's/.*= //'`
insert into public.documentos_fiscais (arquivo_caminho, arquivo_nome, arquivo_mime, arquivo_tamanho, arquivo_sha256, tipo, chave_acesso, status, valor_total, situacao_oficial, url_consulta, confirmacao, resultado)
values ('11111111-1111-1111-1111-111111111111/ddd.pdf', 'n.pdf', 'application/pdf', 1000, repeat('d', 64), 'NFC-e', '42261200000000000353650010000045671876543211', 'confirmado_sefaz', 141.68, 'Autorizada', 'https://sat.sef.sc.gov.br/x',
  jsonb_build_object('chave', '42261200000000000353650010000045671876543211', 'valor_total', '141.68', 'situacao', 'Autorizada', 'consultado_em', :'ts', 'assinatura', :'ass'), '{}');

\echo '--- 5. confirmado com valor adulterado: deve FALHAR'
insert into public.documentos_fiscais (arquivo_caminho, arquivo_nome, arquivo_mime, arquivo_tamanho, arquivo_sha256, tipo, chave_acesso, status, valor_total, situacao_oficial, confirmacao, resultado)
values ('11111111-1111-1111-1111-111111111111/eee.pdf', 'n.pdf', 'application/pdf', 1000, repeat('e', 64), 'NFC-e', '35261200000000000191650010000009991123456781', 'confirmado_sefaz', 999.00, 'Autorizada',
  jsonb_build_object('chave', '35261200000000000191650010000009991123456781', 'valor_total', '999.00', 'situacao', 'Autorizada', 'consultado_em', :'ts', 'assinatura', :'ass'), '{}');

\echo '--- 6. verificação de duplicidade (deve dizer duplicado true / false)'
select public.documento_ja_lancado('41261200000000000191650010000001231123456780', repeat('z', 64)) ->> 'duplicado' as dup_chave;
select public.documento_ja_lancado(null, repeat('a', 64)) ->> 'duplicado' as dup_arquivo;
select public.documento_ja_lancado('35261200000000000191650010000009991123456781', repeat('z', 64)) ->> 'duplicado' as nao_dup;

\echo '--- 7. funcionário não muda status (UPDATE afeta 0 linhas ou falha)'
update public.documentos_fiscais set status = 'confirmado_sefaz' where arquivo_sha256 = repeat('a', 64);

\echo '--- 8. pasta de outro usuário no Storage: deve FALHAR'
insert into storage.objects (bucket_id, name) values ('documentos-fiscais', '22222222-2222-2222-2222-222222222222/x.pdf');
\echo '--- 9. própria pasta: deve ENTRAR'
insert into storage.objects (bucket_id, name) values ('documentos-fiscais', '11111111-1111-1111-1111-111111111111/aaa.pdf');
\echo '--- 10. apagar o original: deve afetar 0 linhas'
delete from storage.objects where name like '11111111%';

\echo '--- 11. lançamento com valor em decimal exato'
insert into public.lancamentos_financeiros (documento_id, descricao, categoria, data, valor)
select id, 'Almoço', 'Alimentação', '2026-12-14', '0.10'::numeric + '0.20'::numeric from public.documentos_fiscais where arquivo_sha256 = repeat('a', 64);
select valor = 0.30 as soma_exata from public.lancamentos_financeiros;

\echo '--- 12. outro colaborador não vê os documentos da Ana'
set request.jwt.claim.sub = '33333333-3333-3333-3333-333333333333';
select count(*) as visiveis_para_outro from public.documentos_fiscais;
\echo '--- 13. financeiro vê tudo'
set request.jwt.claim.sub = '22222222-2222-2222-2222-222222222222';
select count(*) as visiveis_para_financeiro from public.documentos_fiscais;
reset role;
