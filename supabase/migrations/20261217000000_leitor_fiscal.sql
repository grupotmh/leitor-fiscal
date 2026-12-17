-- Leitor fiscal: documentos fiscais anexados pelos funcionários, itens,
-- lançamentos financeiros e o arquivo original preservado no Storage.
--
-- Garantias no banco (não dependem do navegador):
-- * uma chave de acesso só pode ser lançada uma vez (UNIQUE);
-- * o mesmo arquivo (SHA-256) só entra uma vez;
-- * valores em numeric(14,2), nunca ponto flutuante;
-- * "confirmado_sefaz" só é aceito com a confirmação assinada pela função
--   de consulta oficial (HMAC), com a mesma chave e o mesmo valor;
-- * o arquivo original não pode ser alterado nem apagado pelo funcionário.

create extension if not exists pgcrypto;

-- ---------------------------------------------------------------- perfis
create table if not exists public.perfis (
  id uuid primary key references auth.users (id) on delete cascade,
  nome text not null,
  papel text not null default 'colaborador' check (papel in ('colaborador', 'gestor', 'financeiro')),
  criado_em timestamptz not null default now()
);
alter table public.perfis enable row level security;

create or replace function public.eh_financeiro()
returns boolean language sql stable security definer set search_path = public as $$
  select exists (select 1 from public.perfis where id = auth.uid() and papel = 'financeiro');
$$;

create policy "perfil: ver o próprio ou financeiro" on public.perfis
  for select using (id = auth.uid() or public.eh_financeiro());

-- ------------------------------------------------- segredo da confirmação
-- Fica num esquema sem acesso pela API. Preencha uma vez no SQL Editor:
--   insert into privado.config (chave, valor) values ('consulta_hmac', '<mesmo valor de CONSULTA_HMAC_SECRET na Netlify>');
create schema if not exists privado;
revoke all on schema privado from anon, authenticated;
create table if not exists privado.config (chave text primary key, valor text not null);
revoke all on privado.config from anon, authenticated;

-- ---------------------------------------------------------------- tipos
do $$ begin
  create type public.status_documento as enum ('confirmado_sefaz', 'dados_extraidos', 'divergencia_encontrada', 'revisao_manual');
exception when duplicate_object then null; end $$;
do $$ begin
  create type public.tipo_documento as enum ('NF-e', 'NFC-e', 'NFS-e');
exception when duplicate_object then null; end $$;

-- ------------------------------------------------------ documentos fiscais
create table if not exists public.documentos_fiscais (
  id uuid primary key default gen_random_uuid(),
  enviado_por uuid not null default auth.uid() references auth.users (id),
  -- Arquivo original no bucket documentos-fiscais: <uid>/<sha256>.<ext>
  arquivo_caminho text not null unique,
  arquivo_nome text not null,
  arquivo_mime text not null check (arquivo_mime in ('application/pdf', 'image/png', 'image/jpeg', 'image/webp')),
  arquivo_tamanho integer not null check (arquivo_tamanho > 0 and arquivo_tamanho <= 15728640),
  arquivo_sha256 char(64) not null unique check (arquivo_sha256 ~ '^[0-9a-f]{64}$'),
  tipo public.tipo_documento,
  leiaute text,
  chave_acesso varchar(50) unique check (chave_acesso is null or chave_acesso ~ '^([0-9A-Z]{44}|[0-9A-Z]{50})$'),
  status public.status_documento not null,
  cnpj_emitente varchar(14),
  fornecedor text,
  numero bigint,
  serie integer,
  data_emissao timestamp,
  valor_total numeric(14, 2) check (valor_total is null or valor_total >= 0),
  desconto numeric(14, 2) check (desconto is null or desconto >= 0),
  forma_pagamento text,
  -- Texto exatamente como lido na página oficial; nunca deduzido.
  situacao_oficial text,
  url_consulta text,
  -- Confirmação assinada pela função consulta-fiscal (quando houve).
  confirmacao jsonb,
  -- Resultado completo do leitor (motivos, divergências, origem de cada campo).
  resultado jsonb not null,
  criado_em timestamptz not null default now()
);

-- Sem chave de acesso (NFS-e municipal), evita repetir emitente + número.
create unique index if not exists documentos_sem_chave_unicos
  on public.documentos_fiscais (tipo, cnpj_emitente, numero, coalesce(serie, 0))
  where chave_acesso is null and cnpj_emitente is not null and numero is not null;

create index if not exists documentos_enviado_por on public.documentos_fiscais (enviado_por, criado_em desc);

-- Valida a confirmação oficial: só a função de consulta sabe assinar.
create or replace function public.validar_status_documento()
returns trigger language plpgsql security definer set search_path = public, privado as $$
declare
  segredo text;
  esperado text;
begin
  if new.status = 'confirmado_sefaz' or new.situacao_oficial is not null then
    select valor into segredo from privado.config where chave = 'consulta_hmac';
    if segredo is null then
      raise exception 'Confirmação oficial indisponível: segredo da consulta não configurado';
    end if;
    if new.confirmacao is null
       or new.confirmacao->>'chave' is distinct from new.chave_acesso
       or (new.confirmacao->>'valor_total')::numeric is distinct from new.valor_total
       or (new.confirmacao->>'consultado_em')::timestamptz < now() - interval '24 hours' then
      raise exception 'Status "confirmado na SEFAZ" exige confirmação oficial com a mesma chave e o mesmo valor';
    end if;
    esperado := encode(hmac(
      (new.confirmacao->>'chave') || '|' || (new.confirmacao->>'valor_total') || '|' ||
      coalesce(new.confirmacao->>'situacao', '') || '|' || (new.confirmacao->>'consultado_em'),
      segredo, 'sha256'), 'hex');
    if esperado is distinct from new.confirmacao->>'assinatura' then
      raise exception 'Assinatura da confirmação oficial inválida';
    end if;
    if new.situacao_oficial is distinct from nullif(new.confirmacao->>'situacao', '') then
      raise exception 'A situação oficial precisa ser a mesma lida na página oficial';
    end if;
  end if;
  -- O funcionário não muda o status depois de enviado; o financeiro pode.
  if tg_op = 'UPDATE' and not public.eh_financeiro() then
    raise exception 'Só o financeiro altera um documento já enviado';
  end if;
  return new;
end $$;

drop trigger if exists validar_status_documento on public.documentos_fiscais;
create trigger validar_status_documento before insert or update on public.documentos_fiscais
  for each row execute function public.validar_status_documento();

alter table public.documentos_fiscais enable row level security;
create policy "documento: enviar o próprio" on public.documentos_fiscais
  for insert with check (enviado_por = auth.uid() and arquivo_caminho like auth.uid()::text || '/%');
create policy "documento: ver o próprio ou financeiro" on public.documentos_fiscais
  for select using (enviado_por = auth.uid() or public.eh_financeiro());
create policy "documento: financeiro revisa" on public.documentos_fiscais
  for update using (public.eh_financeiro()) with check (public.eh_financeiro());
-- Sem política de DELETE: o registro e o original ficam preservados.

-- ---------------------------------------------------------------- itens
create table if not exists public.documento_itens (
  id bigint generated always as identity primary key,
  documento_id uuid not null references public.documentos_fiscais (id) on delete cascade,
  ordem integer not null,
  descricao text not null,
  codigo text,
  quantidade numeric(15, 4),
  unidade text,
  valor_unitario numeric(15, 4),
  valor_total numeric(14, 2),
  unique (documento_id, ordem)
);
alter table public.documento_itens enable row level security;
create policy "item: do próprio documento" on public.documento_itens
  for insert with check (exists (select 1 from public.documentos_fiscais d where d.id = documento_id and d.enviado_por = auth.uid()));
create policy "item: ver se vê o documento" on public.documento_itens
  for select using (exists (select 1 from public.documentos_fiscais d where d.id = documento_id and (d.enviado_por = auth.uid() or public.eh_financeiro())));

-- -------------------------------------------------- lançamentos financeiros
create table if not exists public.lancamentos_financeiros (
  id uuid primary key default gen_random_uuid(),
  criado_por uuid not null default auth.uid() references auth.users (id),
  documento_id uuid unique references public.documentos_fiscais (id),
  viagem_id text,
  descricao text not null,
  categoria text not null,
  fornecedor text,
  cnpj varchar(14),
  data date not null,
  valor numeric(14, 2) not null check (valor > 0),
  desconto numeric(14, 2) check (desconto is null or desconto >= 0),
  forma_pagamento text,
  pago_com_dinheiro_proprio boolean not null default false,
  status_documento public.status_documento,
  observacao text,
  situacao text not null default 'enviado' check (situacao in ('enviado', 'aprovado', 'devolvido', 'reembolsado')),
  criado_em timestamptz not null default now()
);
alter table public.lancamentos_financeiros enable row level security;
create policy "lançamento: criar o próprio" on public.lancamentos_financeiros
  for insert with check (
    criado_por = auth.uid()
    and (documento_id is null or exists (select 1 from public.documentos_fiscais d where d.id = documento_id and d.enviado_por = auth.uid()))
  );
create policy "lançamento: ver o próprio ou financeiro" on public.lancamentos_financeiros
  for select using (criado_por = auth.uid() or public.eh_financeiro());
create policy "lançamento: financeiro decide" on public.lancamentos_financeiros
  for update using (public.eh_financeiro()) with check (public.eh_financeiro());

-- ------------------------------------------- verificação de duplicidade
-- Diz se a chave ou o arquivo já foram lançados, sem expor dados de outros.
create or replace function public.documento_ja_lancado(p_chave text, p_sha256 text)
returns jsonb language sql stable security definer set search_path = public as $$
  select coalesce(
    (select jsonb_build_object(
        'duplicado', true,
        'detalhe', case
          when d.enviado_por = auth.uid() then 'Você já lançou esta nota em ' || to_char(d.criado_em at time zone 'America/Sao_Paulo', 'DD/MM/YYYY') || '.'
          else 'Esta nota já foi lançada por outra pessoa em ' || to_char(d.criado_em at time zone 'America/Sao_Paulo', 'DD/MM/YYYY') || '.'
        end)
     from public.documentos_fiscais d
     where (p_chave is not null and d.chave_acesso = upper(p_chave)) or d.arquivo_sha256 = lower(p_sha256)
     order by d.criado_em limit 1),
    jsonb_build_object('duplicado', false));
$$;
revoke all on function public.documento_ja_lancado(text, text) from anon;
grant execute on function public.documento_ja_lancado(text, text) to authenticated;

-- -------------------------------------------------- arquivo original
insert into storage.buckets (id, name, public, file_size_limit, allowed_mime_types)
values ('documentos-fiscais', 'documentos-fiscais', false, 15728640, array['application/pdf', 'image/png', 'image/jpeg', 'image/webp'])
on conflict (id) do update set public = false, file_size_limit = excluded.file_size_limit, allowed_mime_types = excluded.allowed_mime_types;

create policy "original: enviar na própria pasta" on storage.objects
  for insert to authenticated
  with check (bucket_id = 'documentos-fiscais' and (storage.foldername(name))[1] = auth.uid()::text);
create policy "original: ver o próprio ou financeiro" on storage.objects
  for select to authenticated
  using (bucket_id = 'documentos-fiscais' and ((storage.foldername(name))[1] = auth.uid()::text or public.eh_financeiro()));
-- Sem UPDATE nem DELETE: o original fica como foi enviado.
