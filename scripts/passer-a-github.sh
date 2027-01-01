#!/bin/sh
# Un grenOS installé AVANT LE 2 DÉCEMBRE 2026 ne se met plus à jour ?
#
# Il cherche encore ses mises à jour chez Supabase, qui refuse tout (HTTP 402).
# Elles sont sur GitHub depuis. Ce script change l'adresse, avec la clé qui va
# avec, puis met à jour. À lancer une seule fois, dans un terminal de ce PC :
#
#   curl -fsSLo passer.sh https://raw.githubusercontent.com/Grenofar/grenOS/main/scripts/passer-a-github.sh
#   sudo sh passer.sh
#
# CE QU'IL VÉRIFIE. Une machine croit tout ce que signe la clé du dépôt : celle
# qu'il télécharge doit avoir exactement l'empreinte écrite ici. Une autre est
# refusée, et rien ne change.
#
# Il ne touche qu'à la source de grenOS, et seulement si elle est chez Supabase.
# Le relancer ne fait rien de plus. GRENOS_RACINE, GRENOS_DEPOT,
# GRENOS_EMPREINTE, GRENOS_SANS_APT : pour l'essai
# (linux/tools/essai-passer-a-github.sh).
set -eu

R=${GRENOS_RACINE:-}
DEPOT=${GRENOS_DEPOT:-https://github.com/Grenofar/grenOS/releases/download/depot-apt}
EMPREINTE=${GRENOS_EMPREINTE:-8787C78E300B1EEBE04DA2D481021E48CC85CAC5}
SOURCE=$R/etc/apt/sources.list.d/grenos.list
CLE=$R/usr/share/keyrings/grenos-apt.gpg
LIGNE="deb [signed-by=/usr/share/keyrings/grenos-apt.gpg] https://github.com/Grenofar/grenOS/releases/download/depot-apt ./"

arret() { echo "$1" >&2; exit 1; }

[ -n "$R" ] || [ "$(id -u)" = 0 ] || arret "Il faut être administrateur : relance avec « sudo sh passer.sh »."
[ -f "$SOURCE" ] || arret "Ce PC n'a pas la source de mises à jour de grenOS : est-ce bien un grenOS ?"
if ! grep -q "supabase\.co/storage" "$SOURCE"; then
    echo "Ce PC cherche déjà ses mises à jour au bon endroit : rien à changer."
    exit 0
fi
command -v gpg >/dev/null 2>&1 || arret "gpg manque sur ce PC : la clé ne peut pas être vérifiée, rien n'a changé."

T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
curl -fsSL --retry 3 -o "$T/cle.gpg" "$DEPOT/grenos-apt.gpg" || arret "GitHub ne répond pas : vérifie Internet, puis recommence. Rien n'a changé."
mkdir -m 700 "$T/gpg"
# TOUTES les clés du fichier : une seconde, ajoutée à côté de la bonne, serait
# crue elle aussi.
LUES=$(GNUPGHOME="$T/gpg" gpg --batch --show-keys --with-colons "$T/cle.gpg" 2>/dev/null \
    | awk -F: '$1 == "pub" { p = 1 } $1 == "sub" { p = 0 } $1 == "fpr" && p { print $10; p = 0 }')
[ "$LUES" = "$EMPREINTE" ] || arret "La clé téléchargée n'est pas celle de grenOS. Rien n'a changé. Dis-le sur https://github.com/Grenofar/grenOS/issues"

# L'ancienne source reste à côté, au cas où ; apt ne lit que les « .list ».
cp -p "$SOURCE" "$SOURCE.avant-github"
mkdir -p "$(dirname "$CLE")"
install -m 0644 "$T/cle.gpg" "$CLE.neuf" && mv -f "$CLE.neuf" "$CLE"
printf '%s\n' "$LIGNE" > "$SOURCE.neuf" && chmod 0644 "$SOURCE.neuf" && mv -f "$SOURCE.neuf" "$SOURCE"
echo "L'adresse est changée : les mises à jour viennent maintenant de GitHub."

[ -z "${GRENOS_SANS_APT:-}" ] || exit 0
echo "Mise à jour de grenOS… quelques minutes."
apt-get update || arret "L'adresse est bonne, mais la lecture a échoué. Ouvre « Mises à jour » dans grenOS pour réessayer."
DEBIAN_FRONTEND=noninteractive apt-get -y full-upgrade \
    || arret "L'adresse est bonne, mais l'installation s'est arrêtée. Redémarre, puis ouvre « Mises à jour »."
echo "C'est fait. Redémarre ce PC."
