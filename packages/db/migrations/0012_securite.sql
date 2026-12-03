-- =============================================================================
-- grenOS 0012 — Fermer l'usurpation d'opérateur, et les RPC trop ouvertes
-- (audit de sécurité du 3 décembre 2026)
--
-- LA FAILLE. `is_operator()` comparait l'adresse du jeton à la table
-- `operators`, et rien d'autre. Or :
--   - l'inscription par adresse + mot de passe est ouverte sur ce projet ;
--   - le déclencheur `auto_confirmer` (sur auth.users, posé pour une autre
--     application du même projet) confirme d'office toute adresse inscrite ;
--   - l'une des deux adresses opérateur n'avait encore AUCUN compte.
-- Il suffisait donc de s'inscrire sous cette adresse, avec un mot de passe
-- de son choix, pour obtenir un jeton « confirmé » portant l'adresse d'un
-- opérateur : tout lire, créer des missions que le worker exécute.
--
-- LE CORRECTIF, en deux verrous :
--   1. `is_operator()` exige une identité GOOGLE portant l'adresse opérateur
--      (Google a vérifié la boîte), et AUCUNE autre identité sur le compte :
--      un compte fabriqué par mot de passe puis rattaché plus tard à Google
--      (la pré-usurpation) reste dehors.
--   2. `auto_confirmer_compte()` ne confirme plus jamais une adresse
--      opérateur : elle devra prouver sa boîte comme tout le monde.
-- =============================================================================

create or replace function public.is_operator() returns boolean
language sql
stable
security definer
set search_path = public
as $$
  select exists (
    select 1
    from public.operators o
    join auth.identities i
      on i.user_id = auth.uid()
     and i.provider = 'google'
     and lower(i.identity_data ->> 'email') = lower(o.email)
    where lower(o.email) = lower(coalesce(auth.jwt() ->> 'email', ''))
  )
  and not exists (
    select 1 from auth.identities autre
    where autre.user_id = auth.uid() and autre.provider <> 'google'
  );
$$;

revoke all on function public.is_operator() from public;
grant execute on function public.is_operator() to authenticated, anon;

create or replace function public.auto_confirmer_compte() returns trigger
language plpgsql
security definer
set search_path = public
as $$
begin
  if exists (select 1 from public.operators o where lower(o.email) = lower(new.email)) then
    return new;
  end if;
  new.email_confirmed_at := coalesce(new.email_confirmed_at, now());
  return new;
end;
$$;

-- -----------------------------------------------------------------------------
-- Fonctions de déclencheur : jamais appelables par l'API.
-- -----------------------------------------------------------------------------
revoke all on function public.auto_confirmer_compte() from public, anon, authenticated;
revoke all on function public.apply_run_verdict()     from public, anon, authenticated;
revoke all on function public.resolve_run_task()      from public, anon, authenticated;

-- -----------------------------------------------------------------------------
-- L'autre application du projet : deux fonctions SECURITY DEFINER prenaient
-- un `p_eleve_id` sans vérifier qu'il appartient à l'appelant. N'importe qui,
-- même sans compte, pouvait réécrire la maîtrise et la feuille de route de
-- n'importe quel élève. Même garde que `rechercher_documents` ; la clé de
-- service (son serveur) garde l'accès.
-- -----------------------------------------------------------------------------
create or replace function public.garde_eleve(p_eleve_id uuid) returns void
language plpgsql
stable
security definer
set search_path = public
as $$
begin
  if coalesce(auth.role(), '') = 'service_role'
     or coalesce(current_setting('request.jwt.claims', true), '') = '' then
    return;  -- serveur, ou appel interne à la base
  end if;
  if not exists (select 1 from public.profils where user_id = auth.uid() and eleve_id = p_eleve_id) then
    raise exception 'acces refuse' using errcode = '42501';
  end if;
end;
$$;
revoke all on function public.garde_eleve(uuid) from public, anon;
grant execute on function public.garde_eleve(uuid) to authenticated;

do $$
declare
  f text;
  def text;
begin
  foreach f in array array['public.recalculer_maitrise(uuid)', 'public.construire_roadmap(uuid, integer)'] loop
    def := pg_get_functiondef(f::regprocedure);
    if position('garde_eleve' in def) = 0 then
      -- La garde en première instruction du corps.
      def := regexp_replace(def, '(\nbegin\s*\n)', E'\\1  perform public.garde_eleve(p_eleve_id);\n', 'i');
      execute def;
    end if;
  end loop;
end $$;

revoke all on function public.recalculer_maitrise(uuid)          from public, anon;
revoke all on function public.construire_roadmap(uuid, integer)  from public, anon;
grant execute on function public.recalculer_maitrise(uuid)         to authenticated, service_role;
grant execute on function public.construire_roadmap(uuid, integer) to authenticated, service_role;

-- La recherche filtre déjà sur auth.uid() ; un visiteur anonyme n'a rien à y faire.
revoke all on function public.rechercher_documents(uuid, text, integer, uuid) from public, anon;
revoke all on function public.rechercher_souvenirs(uuid, text, integer)       from public, anon;
revoke all on function public.eleve_ids_utilisateur()                         from public, anon;
grant execute on function public.rechercher_documents(uuid, text, integer, uuid) to authenticated, service_role;
grant execute on function public.rechercher_souvenirs(uuid, text, integer)       to authenticated, service_role;
grant execute on function public.eleve_ids_utilisateur()                         to authenticated, service_role;

-- -----------------------------------------------------------------------------
-- search_path figé (lint 0011) : une fonction sans lui résout ses noms dans le
-- schéma de l'appelant.
-- -----------------------------------------------------------------------------
alter function public.intervalle_revision(numeric) set search_path = public;
alter function public.titrer_conversation()   set search_path = public;
alter function public.touch_modifie_le()      set search_path = public;
alter function public.touch_updated_at()      set search_path = public;
