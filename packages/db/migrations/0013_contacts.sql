-- =============================================================================
-- grenOS 0013 — L'espace contact du site (3 décembre 2026)
--
-- grenos.vercel.app/contact : un bug, une demande ou une proposition, un titre,
-- un texte, et jusqu'à trois images. Aucun compte, aucune adresse demandée.
--
-- RIEN NE S'Y INJECTE :
--   - le visiteur ne peut qu'AJOUTER une ligne, et seulement ces colonnes :
--     genre, titre, texte, images, langue. Il ne relit rien, pas même la sienne ;
--   - le déclencheur `contacts_neutraliser` change « < » et « > » en « ‹ » « › »
--     (une balise n'est plus une balise, où que le texte soit un jour affiché),
--     retire les caractères de contrôle, et refuse un nom d'image qui ne soit
--     pas « <uuid>.jpg|png|webp » ;
--   - au plus vingt messages par dizaine de minutes, tous visiteurs confondus ;
--   - les images vont dans un bucket PRIVÉ, `contact` : 5 Mo, JPEG, PNG ou WebP
--     seulement — pas de SVG, qui peut porter du script. Le site les redessine
--     avant l'envoi (métadonnées et position GPS retirées).
-- Seuls les opérateurs (is_operator, 0012) lisent les messages et les images.
-- =============================================================================

create table if not exists public.contacts (
  id uuid primary key default gen_random_uuid(),
  genre text not null check (genre in ('bug', 'demande', 'proposition')),
  titre text not null check (char_length(titre) between 3 and 120),
  texte text not null check (char_length(texte) between 10 and 5000),
  images text[] not null default '{}' check (cardinality(images) <= 3),
  langue text check (langue in ('fr', 'en')),
  cree_le timestamptz not null default now(),
  traite boolean not null default false
);

alter table public.contacts enable row level security;

create or replace function public.contacts_neutraliser() returns trigger
language plpgsql
security definer
set search_path = public
as $$
declare
  image text;
begin
  -- Au plus un an : les vieux messages partent à chaque nouveau message.
  delete from public.contacts where cree_le < now() - interval '12 months';
  if (select count(*) from public.contacts where cree_le > now() - interval '10 minutes') >= 20 then
    raise exception 'trop de messages en ce moment, reessayez plus tard' using errcode = '54000';
  end if;
  new.id := gen_random_uuid();
  new.cree_le := now();
  new.traite := false;
  new.titre := btrim(regexp_replace(translate(new.titre, '<>', '‹›'), '[[:cntrl:]]', ' ', 'g'));
  new.texte := btrim(regexp_replace(translate(new.texte, '<>', '‹›'), '[\x01-\x08\x0b\x0c\x0e-\x1f\x7f]', '', 'g'));
  foreach image in array coalesce(new.images, '{}') loop
    if image !~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\.(jpg|png|webp)$' then
      raise exception 'image refusee' using errcode = '22023';
    end if;
  end loop;
  return new;
end;
$$;
revoke all on function public.contacts_neutraliser() from public, anon, authenticated;

drop trigger if exists contacts_neutraliser on public.contacts;
create trigger contacts_neutraliser before insert on public.contacts
  for each row execute function public.contacts_neutraliser();

drop policy if exists contacts_envoyer on public.contacts;
create policy contacts_envoyer on public.contacts
  for insert to anon, authenticated
  with check (true);

drop policy if exists contacts_lire_operateurs on public.contacts;
create policy contacts_lire_operateurs on public.contacts
  for select to authenticated
  using (public.is_operator());

revoke all on public.contacts from anon, authenticated;
grant insert (genre, titre, texte, images, langue) on public.contacts to anon, authenticated;
grant select on public.contacts to authenticated;

insert into storage.buckets (id, name, public, file_size_limit, allowed_mime_types)
values ('contact', 'contact', false, 5242880, array['image/jpeg', 'image/png', 'image/webp'])
on conflict (id) do update set public = false, file_size_limit = 5242880,
  allowed_mime_types = array['image/jpeg', 'image/png', 'image/webp'];

drop policy if exists contact_deposer on storage.objects;
create policy contact_deposer on storage.objects
  for insert to anon, authenticated
  with check (
    bucket_id = 'contact'
    and name ~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\.(jpg|png|webp)$'
  );

drop policy if exists contact_lire_operateurs on storage.objects;
create policy contact_lire_operateurs on storage.objects
  for select to authenticated
  using (bucket_id = 'contact' and public.is_operator());
