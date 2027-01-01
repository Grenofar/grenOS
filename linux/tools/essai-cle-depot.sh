#!/bin/sh
# Changer la clé qui signe les mises à jour, sans laisser personne dehors.
#
# De vraies clés (gpg), un faux disque : aucun fichier de cette machine n'est
# touché. Trois versions se suivent, comme le dit docs/PUBLICATION.md, et à
# chacune on vérifie ce que la machine accepte.
set -eu
ICI=$(cd "$(dirname "$0")/.." && pwd)
OUTIL=${1:-$ICI/config/includes.chroot/usr/lib/grenos/grenos-cle-depot}
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
RATE=0
verifier() { if eval "$2"; then echo "ok    $1"; else echo "RATE  $1"; RATE=$((RATE + 1)); fi; }

cle() { # nom : une clé à part, son secret et sa partie publique
    mkdir -m 700 "$T/$1"
    GNUPGHOME="$T/$1" gpg --batch --quiet --passphrase '' --quick-gen-key "$1 <$1@grenos.invalid>" ed25519 sign 1d 2>/dev/null
    GNUPGHOME="$T/$1" gpg --batch --export > "$T/$1.gpg"
}
signer() { GNUPGHOME="$T/$1" gpg --batch --yes --quiet --clearsign -o "$T/Release.$1" "$T/Release"; }
cle ancienne; cle nouvelle; cle voleur
echo "Suite: stable" > "$T/Release"
for c in ancienne nouvelle voleur; do signer "$c"; done

M="$T/machine"
mkdir -p "$M/etc/apt/sources.list.d" "$M/usr/share/grenos" "$M/usr/share/keyrings"
POSEE="$M/usr/share/keyrings/grenos-apt.gpg"
SOURCE="$M/etc/apt/sources.list.d/grenos.list"
GITHUB="deb [signed-by=/usr/share/keyrings/grenos-apt.gpg] https://github.com/Grenofar/grenOS/releases/download/depot-apt ./"
# gpg et non gpgv : Debian 13 vérifie avec sqv, et gpgv n'est pas partout.
mkdir -m 700 "$T/juge"
accepte() { GNUPGHOME="$T/juge" gpg --batch --quiet --no-default-keyring --keyring "$POSEE" --trust-model always --verify "$T/Release.$1" >/dev/null 2>&1; }
livrer() { cat "$@" > "$M/usr/share/grenos/grenos-apt.gpg"; GRENOS_RACINE="$M" sh "$OUTIL" > "$T/sortie"; }

echo "$GITHUB" > "$SOURCE"; cp "$T/ancienne.gpg" "$POSEE"
livrer "$T/ancienne.gpg"
verifier "même clé : rien ne bouge" '[ ! -s "$T/sortie" ] && accepte ancienne'
verifier "avant : la nouvelle clé est refusée" '! accepte nouvelle'
livrer "$T/ancienne.gpg" "$T/nouvelle.gpg"
verifier "étape 1 : les deux clés sont acceptées" 'accepte ancienne && accepte nouvelle'
verifier "étape 1 : une clé étrangère est refusée" '! accepte voleur'
livrer "$T/nouvelle.gpg"
verifier "étape 3 : l ancienne clé ne vaut plus" '! accepte ancienne && accepte nouvelle'
verifier "aucun fichier à moitié écrit ne reste" '[ -z "$(find "$M" -name "*.neuf")" ]'
verifier "la clé se lit par tous (apt n est pas root)" '[ "$(stat -c %a "$POSEE")" = 644 ]'

: > "$M/usr/share/grenos/grenos-apt.gpg"; GRENOS_RACINE="$M" sh "$OUTIL"
verifier "un paquet sans clé ne casse rien" 'accepte nouvelle'

echo "deb [signed-by=/usr/share/keyrings/grenos-apt.gpg] https://exemple.supabase.co/storage/v1/object/public/apt stable main" > "$SOURCE"
cp "$T/ancienne.gpg" "$POSEE"; livrer "$T/nouvelle.gpg"
verifier "Supabase : la source passe sur GitHub" '[ "$(cat "$SOURCE")" = "$GITHUB" ]'
verifier "Supabase : la clé suit" 'accepte nouvelle'

echo "deb [signed-by=/etc/apt/keyrings/a-moi.gpg] https://miroir.exemple.fr/grenos ./" > "$SOURCE"
cp "$T/ancienne.gpg" "$POSEE"; AVANT=$(cat "$SOURCE"); livrer "$T/nouvelle.gpg"
verifier "une source choisie par la personne ne bouge pas" '[ "$(cat "$SOURCE")" = "$AVANT" ] && accepte ancienne'
rm "$SOURCE"; livrer "$T/nouvelle.gpg"
verifier "sans source grenOS, rien n est créé" '[ ! -e "$SOURCE" ]'

[ "$RATE" = 0 ] && echo "cle du depot : tout est bon" || { echo "$RATE faute(s)"; exit 1; }
