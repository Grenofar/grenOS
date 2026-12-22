#!/bin/sh
# Le dépôt APT de grenOS Serveur : un dossier plat, signé, qui n'est à personne
# d'autre. Celui de grenOS (depot-apt) n'y perd ni n'y gagne rien.
#
#   APT_SECRET_KEY=cle.asc sh serveur/paquet/depot.sh <sortie> <paquet.deb>…
set -eu
ici=$(cd "$(dirname "$0")/.." && pwd)
sortie=$1; shift
mkdir -p "$sortie"
cp "$@" "$sortie/"
cp "$ici/nouveautes.json" "$sortie/"
cd "$sortie"
dpkg-scanpackages --multiversion . > Packages
gzip -9nkf Packages
{
  printf 'Origin: grenOS Serveur\nLabel: grenOS Serveur\nSuite: stable\nCodename: stable\nArchitectures: amd64\nDescription: Les paquets de grenOS Serveur\nDate: %s\nSHA256:\n' "$(date -Ru)"
  for f in Packages Packages.gz; do printf ' %s %s %s\n' "$(sha256sum "$f" | cut -d' ' -f1)" "$(stat -c %s "$f")" "$f"; done
} > Release
GNUPGHOME=$(mktemp -d); export GNUPGHOME; chmod 700 "$GNUPGHOME"
trap 'rm -rf "$GNUPGHOME"' EXIT
gpg --batch --quiet --import "$APT_SECRET_KEY"
gpg --batch --yes --clearsign -o InRelease Release
gpg --batch --yes --detach-sign --armor -o Release.gpg Release
gpg --batch --export > cle.gpg
# apt refuserait tout, partout, si la clé n'était pas celle que les paquets
# embarquent : on le voit ici plutôt que chez les gens.
if [ "${CLE_VRAIE:-0}" = 1 ]; then
  gpgv --keyring "$ici/systeme/grenos-apt.gpg" InRelease
fi
rm cle.gpg
ls -l
