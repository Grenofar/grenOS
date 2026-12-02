#!/bin/sh
# Fabrique le dépôt APT de grenOS à partir des paquets donnés : un dépôt n'est
# qu'un ensemble de fichiers statiques, donc il s'héberge n'importe où.
#
#   linux/tools/make-apt-repo.sh <dossier de sortie> <paquet.deb>...
#
# UN DÉPÔT « PLAT » (2 décembre). Il vivait dans un bucket Supabase, en
# arborescence Debian (dists/…, pool/…). Le 2 décembre, 545 vieux paquets
# (2,3 Go pour 1 Go permis) ont fait bloquer tout le stockage : plus aucune
# mise à jour pour personne. Il vit désormais dans une pré-version GitHub
# (`depot-apt`), dont les fichiers n'ont pas de dossiers : tout est donc à la
# racine, et la source s'écrit avec « ./ » au lieu de « stable main » :
#
#   deb [signed-by=…] https://github.com/Grenofar/grenOS/releases/download/depot-apt ./
#
# Signé quand $APT_SECRET_KEY nomme un fichier de clé privée OpenPGP : apt
# refuse par défaut un dépôt qui n'est pas signé, et il a raison.

set -eu

OUT="$1"
shift

mkdir -p "$OUT"
for deb in "$@"; do
    cp "$deb" "$OUT/"
done

# Les nouveautés, à la racine du dépôt (28 novembre) : grenos-maj-nouveautes
# les lit AVANT l'installation, pour dire en phrases ce qu'apporte la mise à
# jour qui attend. Le paquet emporte le même fichier : ce que la machine a.
NOUVEAUTES="$(dirname "$0")/../config/includes.chroot/usr/share/grenos/nouveautes.json"
python3 -c 'import json,sys; d=json.load(open(sys.argv[1], encoding="utf-8")); assert isinstance(d["nouveautes"], list)' "$NOUVEAUTES"
cp "$NOUVEAUTES" "$OUT/nouveautes.json"

cd "$OUT"
# « Filename: ./grenos-desktop_….deb » : relatif à la racine du dépôt.
dpkg-scanpackages --multiversion . > Packages
gzip -9kf Packages

# Le fichier Release décrit le dépôt et porte les empreintes des index : c'est
# lui qui est signé, et c'est de lui que tout le reste tient. Un dépôt plat n'a
# pas de « Components ».
{
    echo "Origin: grenOS"
    echo "Label: grenOS"
    echo "Suite: stable"
    echo "Codename: stable"
    echo "Architectures: amd64 all"
    echo "Description: Les paquets de grenOS, par-dessus Debian"
    echo "Date: $(date -Ru)"
} > Release

for hash in MD5Sum:md5sum SHA256:sha256sum; do
    field=${hash%%:*}
    tool=${hash##*:}
    echo "$field:" >> Release
    for file in Packages Packages.gz; do
        sum=$($tool "$file" | cut -d' ' -f1)
        size=$(stat -c %s "$file")
        printf ' %s %16s %s\n' "$sum" "$size" "$file" >> Release
    done
done

if [ -n "${APT_SECRET_KEY:-}" ] && [ -f "${APT_SECRET_KEY}" ]; then
    export GNUPGHOME=$(mktemp -d)
    chmod 700 "$GNUPGHOME"
    gpg --batch --quiet --import "$APT_SECRET_KEY"
    gpg --batch --yes --clearsign -o InRelease Release
    gpg --batch --yes --detach-sign --armor -o Release.gpg Release
    gpg --batch --armor --export > grenos-apt.asc
    gpg --batch --export > grenos-apt.gpg
    rm -rf "$GNUPGHOME"
    echo "depot signe"
else
    echo "ATTENTION : depot non signe (APT_SECRET_KEY absent)"
fi

find . -type f | sort
