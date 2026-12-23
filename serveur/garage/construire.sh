#!/bin/sh
# Le paquet grenos-garage : Garage (Deuxfleurs), tel que son auteur le publie,
# avec notre service. Pas de recompilation : l'empreinte est dans SHA256.
#
#   sh serveur/garage/construire.sh <dossier de sortie>
#
# Changer de version : VERSION et SHA256, ensemble. GARAGE_BINAIRE : un fichier
# déjà téléchargé.
set -eu
ici=$(cd "$(dirname "$0")" && pwd)
sortie=$1; mkdir -p "$sortie"
v=$(tr -d '[:space:]' < "$ici/VERSION")
T=$(mktemp -d); chmod 755 "$T"; trap 'rm -rf "$T"' EXIT
bin=${GARAGE_BINAIRE:-}
if [ -z "$bin" ]; then
  bin=$T/telecharge
  curl -fsSL --proto '=https' --retry 3 -o "$bin" "https://garagehq.deuxfleurs.fr/_releases/v$v/x86_64-unknown-linux-musl/garage"
fi
echo "$(tr -d '[:space:]' < "$ici/SHA256")  $bin" | sha256sum -c --quiet
r=$T/r
install -D -m 755 "$bin" "$r/usr/bin/garage"
strip "$r/usr/bin/garage"
install -D -m 644 "$ici/grenos-garage.service" "$r/usr/lib/systemd/system/grenos-garage.service"
mkdir -p "$r/usr/share/doc/grenos-garage" "$r/DEBIAN"
cat > "$r/usr/share/doc/grenos-garage/copyright" <<C
Garage $v, Copyright Deuxfleurs et ses contributeurs.
Licence : AGPL-3.0-or-later. Non modifié (symboles de débogage retirés).
Source : https://git.deuxfleurs.fr/Deuxfleurs/garage/src/tag/v$v
Le texte de la licence : https://www.gnu.org/licenses/agpl-3.0.txt
C
cat > "$r/DEBIAN/control" <<C
Package: grenos-garage
Version: $v
Architecture: amd64
Maintainer: grenOS <grenos@grenos-dev.vercel.app>
Section: net
Priority: optional
Homepage: https://garagehq.deuxfleurs.fr
Provides: garage
Conflicts: garage
Description: Garage, pour le stockage commun de GrenServeurs
 Un seul stockage sur plusieurs serveurs : chaque fichier y est en plusieurs
 copies, et n'importe quel serveur le rend. GrenServeurs l'installe et le règle.
C
cat > "$r/DEBIAN/postinst" <<'C'
#!/bin/sh
set -e
# Rien ne démarre à l'installation : GrenServeurs écrit d'abord les réglages.
# Une mise à jour, elle, relance ce qui tournait.
if [ "$1" = configure ] && [ -d /run/systemd/system ]; then
  systemctl daemon-reload || true
  systemctl try-restart grenos-garage.service || true
fi
exit 0
C
cat > "$r/DEBIAN/prerm" <<'C'
#!/bin/sh
set -e
[ "$1" = remove ] && [ -d /run/systemd/system ] && { systemctl disable --now grenos-garage.service >/dev/null 2>&1 || true; }
exit 0
C
chmod 755 "$r/DEBIAN/postinst" "$r/DEBIAN/prerm"
# Le même fichier à chaque construction : le dépôt le republie à chaque version
# du serveur, et une empreinte qui bouge ferait échouer un apt en route.
export SOURCE_DATE_EPOCH=1767225600
find "$r" -exec touch -h -d "@$SOURCE_DATE_EPOCH" {} +
dpkg-deb --root-owner-group -Zxz --build "$r" "$sortie/grenos-garage_${v}_amd64.deb" >/dev/null
ls -l "$sortie/grenos-garage_${v}_amd64.deb"
