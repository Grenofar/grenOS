#!/bin/sh
# Le dépôt APT de grenOS se lit-il, sous ses deux formes ?
#
# 2 décembre : le dépôt quitte Supabase (bloqué, stockage plein) pour une
# pré-version GitHub, en dépôt « plat » (source « ./ »). Les machines
# installées avant lisent encore l'ancienne forme (« stable main ») sur
# Supabase, où la passerelle publiera une dernière version. Les deux formes
# sortent de make-apt-repo.sh ; cet essai les fait lire par apt, comme une
# machine : signature acceptée, paquet trouvé, paquet téléchargé. Et une
# signature d'une autre clé doit être REFUSÉE.
#
# Sans réseau ni root : un faux paquet, une clé jetable, un serveur local.
#
#   sh linux/tools/essai-depot-apt.sh

set -eu

ICI=$(cd "$(dirname "$0")" && pwd)
T=$(mktemp -d)
PORT=$((20000 + $$ % 20000))
SERVEUR=""
trap '[ -n "$SERVEUR" ] && kill "$SERVEUR" 2>/dev/null; rm -rf "$T"' EXIT
FAUTES=0
CAS=0

cas() {
    CAS=$((CAS + 1))
    if [ "$1" = 0 ]; then echo "  ok  $2"; else echo "  ✗   $2"; FAUTES=$((FAUTES + 1)); fi
}

# Un faux paquet, et deux clés : celle du dépôt, et une autre.
mkdir -p "$T/pkg/DEBIAN" "$T/pkg/usr/share/doc/grenos-essai"
printf 'Package: grenos-essai\nVersion: 1.0.202612021200\nArchitecture: all\nMaintainer: essai <essai@localhost>\nDescription: essai du depot\n' \
    > "$T/pkg/DEBIAN/control"
echo bonjour > "$T/pkg/usr/share/doc/grenos-essai/LISEZMOI"
dpkg-deb --build --root-owner-group -Zgzip "$T/pkg" "$T/grenos-essai_1.0.202612021200_all.deb" >/dev/null
for nom in bonne autre; do
    mkdir -m 700 "$T/gpg-$nom"
    GNUPGHOME="$T/gpg-$nom" gpg --batch --quiet --passphrase '' \
        --quick-generate-key "essai $nom <essai@localhost>" ed25519 sign never 2>/dev/null
    GNUPGHOME="$T/gpg-$nom" gpg --batch --armor --export-secret-keys > "$T/$nom.asc"
    GNUPGHOME="$T/gpg-$nom" gpg --batch --export > "$T/$nom.gpg"
done

lire() {
    # $1 : dossier servi, $2 : la fin de la ligne deb, $3 : trousseau.
    [ -n "$SERVEUR" ] && kill "$SERVEUR" 2>/dev/null
    ( cd "$1" && exec python3 -m http.server "$PORT" --bind 127.0.0.1 ) >/dev/null 2>&1 &
    SERVEUR=$!
    i=0
    until curl -s -o /dev/null "http://127.0.0.1:$PORT/"; do
        i=$((i + 1)); [ "$i" -lt 50 ] || return 1
        python3 -c 'import time; time.sleep(0.1)'
    done
    A="$T/apt-$(basename "$1")-$(basename "$3" .gpg)"
    rm -rf "$A"; mkdir -p "$A/etat/lists/partial" "$A/cache/archives/partial" "$A/dl"
    echo "deb [signed-by=$3] http://127.0.0.1:$PORT $2" > "$A/grenos.list"
    O="-o Dir::Etc::sourcelist=$A/grenos.list -o Dir::Etc::sourceparts=/nonexistent
       -o Dir::State=$A/etat -o Dir::Cache=$A/cache -o Debug::NoLocking=1
       -o APT::Sandbox::User=$(id -un) -o Dir::Etc::Trusted=/nonexistent -o Dir::Etc::TrustedParts=/nonexistent"
    # shellcheck disable=SC2086
    apt-get $O -q update > "$A/update.log" 2>&1 || true
    # shellcheck disable=SC2086
    ( cd "$A/dl" && apt-get $O -q download grenos-essai > "$A/download.log" 2>&1 ) || true
    [ -f "$A/dl/grenos-essai_1.0.202612021200_all.deb" ]
}

echo "Le depot plat (GitHub, « ./ »)"
APT_SECRET_KEY="$T/bonne.asc" sh "$ICI/make-apt-repo.sh" "$T/plat" "$T/grenos-essai_1.0.202612021200_all.deb" >/dev/null
[ -f "$T/plat/InRelease" ] && [ -f "$T/plat/grenos-essai_1.0.202612021200_all.deb" ] && [ ! -d "$T/plat/dists" ]
cas $? "tout est a la racine, signe, sans dossiers"
grep -q '^Filename: ./grenos-essai_1.0.202612021200_all.deb$' "$T/plat/Packages"; cas $? "Filename relatif a la racine"
! grep -q '^Components:' "$T/plat/Release"; cas $? "un depot plat n'a pas de Components"
lire "$T/plat" "./" "$T/bonne.gpg"; cas $? "apt lit le depot plat et telecharge le paquet"
! lire "$T/plat" "./" "$T/autre.gpg"; cas $? "signe par une autre cle : refuse"

echo "L'ancienne forme (Supabase, « stable main »)"
APT_ARBORESCENCE=1 APT_SECRET_KEY="$T/bonne.asc" sh "$ICI/make-apt-repo.sh" "$T/arbre" "$T/grenos-essai_1.0.202612021200_all.deb" >/dev/null
[ -f "$T/arbre/dists/stable/InRelease" ] && [ -f "$T/arbre/dists/stable/main/binary-amd64/Packages.gz" ] \
    && [ -f "$T/arbre/pool/main/g/grenos-desktop/grenos-essai_1.0.202612021200_all.deb" ] && [ -f "$T/arbre/nouveautes.json" ]
cas $? "dists/, pool/ et nouveautes.json, comme sur Supabase"
grep -q ' main/binary-amd64/Packages.gz$' "$T/arbre/dists/stable/Release"; cas $? "Release nomme ses index depuis dists/stable"
lire "$T/arbre" "stable main" "$T/bonne.gpg"; cas $? "apt lit l'ancienne forme et telecharge le paquet"

echo "depot apt : $((CAS - FAUTES)) cas sur $CAS justes"
[ "$FAUTES" = 0 ]
