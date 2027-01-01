# TASK.md — ce qui est planifié, dans l'ordre

> Tenu par Claude. Mis à jour le 2027-01-01. Une session qui reprend
> le travail lit d'abord ce fichier, puis `CLAUDE.md` (local, RÈGLE N°1 :
> plug and play pour un non-développeur).
>
> Le 9 décembre, Grenofar a fait retirer tout le reste : il ne reste ici que
> Supabase et ce qui en dépend. L'historique est dans Git.

## EN COURS — 1er janvier 2027 : l'audit de sécurité

Fait (branche `claude/securite-janvier`) : mot de passe obligatoire sur un
grenOS installé, règle polkit réduite, GrenLink éteint par défaut, pare-feu sur
un grenOS neuf, AppArmor, flux GitHub et clé de signature.

RESTE :
1. **À la main, par Grenofar** : déplacer les trois secrets dans
   l'environnement « publication », puis les effacer du dépôt
   (docs/PUBLICATION.md). Tant que ce n'est pas fait, une branche les lit encore.
2. Supabase : le demander au support (fichiers orphelins), seul à pouvoir lever
   le 402. En attendant, `scripts/passer-a-github.sh` remet un vieux PC à jour.
3. L'app iPhone GrenLink doit envoyer son jeton avec les fichiers : en
   attendant, le PC demande à chaque envoi.
4. X11 : tout programme de la session lit le clavier, donc le mot de passe.
   Aucun réglage ne le corrige ; il faudrait passer à Wayland.

## Supabase

**3 décembre — Supabase bloqué EN ENTIER ; le site le dit (/actualite).**
- MESURÉ : avec la vraie clé publique, la base répond 402 elle aussi (une
  fausse clé reçoit 401 et trompe). Muets : le formulaire /contact du site
  (migration 0013), le compteur de téléchargements, la passerelle. Le tableau
  de bord ne liste plus les buckets (« Failed to fetch buckets »).
- Facturation de l'organisation : du 30 au 30 (30 nov. → 30 déc. 2026). La
  restriction s'était remise dès le 30 novembre : attendre le 30 décembre ne
  garantit rien, le stockage pesant toujours 2,3 Go ce jour-là.
- Grenofar a effacé en SQL les fiches des 545 `.deb` du bucket `apt` (8
  fichiers, 16 ko restent dans `storage.objects`). D'après Supabase, les
  fichiers restent stockés, orphelins : si le 402 dure, seul le support (ou
  Pro) les retire.
- passerelle-supabase.yml : toutes les heures (41e minute) depuis la PR #7 ;
  l'horaire de six heures n'avait jamais été lancé par GitHub.
- SITE (dépôt grenos-web-download) : /actualite (problèmes en rouge,
  nouveautés en vert, annonces en bleu ; bouton « Actualité » dans
  l'en-tête ; /actualite.md pour les IA), /tempcorr de nouveau en ligne (la
  commande de passage, publique), /contact en maintenance (`EN_MAINTENANCE`
  dans app/contact/page.tsx). Le créateur de clé est en tête du
  téléchargement, « Recommandé ».
- QUAND SUPABASE RÉPOND : la passerelle se pose seule dans l'heure ;
  remettre `EN_MAINTENANCE = false`, retirer les cartes réglées de
  /actualite, puis /tempcorr une fois les vieux PC passés.

**2 décembre — Supabase bloqué : le dépôt APT passe sur GitHub.**
(Grenofar : « fais qu'il y a les dernières maj, les paquets tu peux pas les
mettre sur git ? »)
- CAUSE, mesurée en SQL : le bucket `apt` portait 545 `.deb` (2 305 Mo) pour
  1 Go gratuit ; chaque publication ajoutait ses paquets sans retirer les
  anciens. Supabase a bloqué TOUT le stockage (HTTP 402,
  exceed_storage_size_quota) : clé de signature illisible pour la CI, dépôt
  APT, nouveautes.json, catalogue et releases/index.json muets. La base SQL
  répond encore ; effacer en SQL est interdit (protect_objects_delete) et ne
  libérerait rien (fichiers orphelins) ; l'API refuse tout. Le blocage se lève
  au prochain cycle de facturation ou en passant à Pro.
- FAIT (PR #3) : dépôt « plat » dans la pré-version GitHub `depot-apt`
  (make-apt-repo.sh), clé dans le secret `APT_SIGNING_KEY` (nouvelle clé),
  publication + ménage des vieilles versions (apt-menage.py, 7 cas), essai de
  mise à jour sur le dépôt de la construction (file:) puis, sur main, sur
  l'adresse GitHub. Vérifié ici : apt lit un dépôt plat signé et télécharge ;
  GitHub sert « /./fichier » (302 vers release-assets).
- PR #4 (autre session) : depot-menage.yml vide le bucket `apt` toutes les 6 h
  dès que l'API répond (garde l'index et 2 versions, ~17 Mo).
- FAIT, la passerelle (Grenofar : « vide Supabase […] fais un nouveau paquet
  de mise à jour dans Supabase, comme ça quand j'installerai, ensuite les
  prochaines mises à jour se feront depuis GitHub ») : le paquet emporte la
  nouvelle clé, appliquer-systeme rebranche une source Supabase sur GitHub (en
  tête du script) ; passerelle-supabase.yml (toutes les heures) vide le bucket
  `apt` et y publie les derniers paquets GitHub signés par l'ANCIENNE clé dès
  que Supabase répond, puis s'arrête (passerelle.json). Clé créée le
  2 décembre : empreinte 8787C78E300B1EEBE04DA2D481021E48CC85CAC5.
- FAIT : le catalogue du magasin est publié dans depot-apt (magasin.json) ;
  grenget, grenplace, pont.py et le site le lisent là.
- FAIT : depot-menage.yml et la passerelle partagent le groupe de
  concurrence « supabase-apt » : jamais en même temps.
- [à voir] releases/index.json (le noyau Rust) vit encore sur Supabase.

**Toujours vrai** : Supabase (projet `tpqzhzuoyqpfairatdrw`, plan gratuit) se
met en pause après ~7 jours sans activité : « Restore » dans le tableau de
bord, données conservées. Plafond de dépense activé : jamais facturé.
Encore 402 le 9 décembre au matin (stockage).
