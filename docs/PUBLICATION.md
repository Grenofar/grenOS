# Publier grenOS sans se faire voler les clés

Une machine grenOS installe tout ce que signe **une** clé. Celui qui l'a est
administrateur de toutes les machines. Cette page dit où elle est, qui peut
s'en servir, et comment la changer.

## Où sont les clés

| Secret | Ce qu'il ouvre |
|---|---|
| `APT_SIGNING_KEY` | signer les mises à jour de grenOS et de grenOS Serveur |
| `SUPABASE_SERVICE_ROLE_KEY` | toute la base, et l'**ancienne** clé de signature (bucket `signing`) |
| `DISCORD_TOKEN` | parler au nom du bot |

Les trois vont dans l'environnement GitHub **« publication »**, et nulle part
ailleurs. GitHub n'ouvre cet environnement qu'à la branche `main`.

Pourquoi pas un secret du dépôt : il se lit depuis **n'importe quelle branche**.
Une condition `if: github.ref == 'refs/heads/main'` n'y change rien, puisqu'elle
est écrite dans le fichier que la branche peut réécrire.

`scripts/verif-actions.py` refuse un flux qui lit un secret hors de cet
environnement, ou qui nomme une action par une étiquette (`@v4`) au lieu de son
empreinte. Il tourne à chaque envoi (`securite.yml`).

## Vérifier une image téléchargée

Chaque version publiée porte `SHA256SUMS.asc` : les empreintes de l'image et de
la machine VirtualBox, signées par la clé des mises à jour.

```sh
curl -LO https://github.com/Grenofar/grenOS/releases/download/depot-apt/grenos-apt.asc
gpg --import grenos-apt.asc
gpg --decrypt SHA256SUMS.asc | sha256sum -c --ignore-missing
```

Il faut lire « Good signature » **et** « OK » ou « Réussi » à côté du fichier. Une
fois, compare l'empreinte de la clé à celle d'un grenOS déjà installé
(`gpg --show-keys /usr/share/keyrings/grenos-apt.gpg`).

## Si les mises à jour tombent

`depot-vivant.yml` lit les deux dépôts toutes les heures, comme le ferait un PC,
et devient rouge si l'un est cassé. Le remède est presque toujours le même :
*Actions › linux* (ou *serveur*) › la dernière exécution sur `main` › *Re-run
failed jobs*. `scripts/deposer-release.py` répare une publication coupée.

## La mise en place, une seule fois

1. `sh scripts/proteger-depot.sh` montre ce qui va changer ;
   `sh scripts/proteger-depot.sh --appliquer` le fait : l'environnement, et la
   protection de `main` (une demande de fusion obligatoire, pas d'historique
   réécrit, pas de suppression).
2. Sur GitHub, *Settings › Environments › publication › Add environment secret* :
   remettre les trois secrets. GitHub ne montre jamais un secret déjà posé, il
   faut donc la valeur d'origine. Si la clé de signature n'existe plus que dans
   GitHub, la **changer** (ci-dessous) est la seule façon de la déplacer.
3. Lancer `linux` à la main sur `main`, et voir « Le depot APT » passer.
4. Seulement ensuite, effacer les trois secrets du dépôt (*Settings › Secrets
   and variables › Actions › Repository secrets*). Tant qu'ils y sont, rien
   n'est protégé : une branche les lit encore.

## Changer la clé

À faire une fois par an, et le jour même si elle a pu être lue. **Jamais d'un
coup** : une machine n'accepte une clé que si une mise à jour signée par la
précédente la lui a apportée.

1. **Fabriquer**, sur une machine à soi, hors du dépôt :
   ```sh
   export GNUPGHOME=$(mktemp -d)
   gpg --quick-gen-key "grenOS depot <depot@grenos.invalid>" ed25519 sign 2y
   gpg --armor --export-secret-keys > cle-privee.asc
   gpg --armor --export > cle-publique.asc
   ```
   `cle-privee.asc` va dans un gestionnaire de mots de passe, puis s'efface.
2. **Annoncer** : `cle-publique.asc` dans `linux/cles-suivantes/`, et publier.
   Les machines reçoivent les deux clés (`grenos-cle-depot` les pose).
3. **Attendre** que les machines aient eu le temps de se mettre à jour : un mois
   au moins. Une machine restée éteinte tout ce temps devra être réinstallée ou
   remise à la main.
4. **Basculer** : la clé privée neuve dans `APT_SIGNING_KEY` (environnement
   « publication »), et publier. Changer aussi `EMPREINTE` dans
   `scripts/passer-a-github.sh`, que lisent les PC d'avant décembre 2026.
5. **Retirer** le fichier de `linux/cles-suivantes/`. À la publication
   suivante, l'ancienne clé ne vaut plus rien.

grenOS Serveur lit sa propre copie, `serveur/systeme/grenos-apt.gpg` : y mettre
les deux clés à l'étape 2, la neuve seule à l'étape 5.

**Si la clé a été volée**, les étapes 2 à 4 se suivent sans attendre, et on
prévient les gens : pendant ce temps, le voleur peut signer aussi. Une machine
qui n'a pas reçu l'étape 2 avant le voleur n'est plus sûre.

`linux/tools/essai-cle-depot.sh` joue tout ce passage avec de vraies clés.
