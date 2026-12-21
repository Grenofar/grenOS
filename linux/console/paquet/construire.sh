#!/bin/sh
# grenOS Console — construire le paquet séparé grenos-console_<version>_all.deb
#
#   sh linux/console/paquet/construire.sh 0.1.0 /chemin/de/sortie
#
# Le paquet est attaché à une version publiée du dépôt GitHub (étiquette
# console-v<version>), avec son SHA256SUMS : c'est là, et seulement là, que
# Paramètres le va chercher. Il n'entre JAMAIS dans includes.chroot, ni dans
# grenos-desktop, ni dans l'ISO.
#
# Ce qu'il pose (et que dpkg retire tout seul à la désinstallation) :
#   /usr/share/grenos-console/web/…                 l'interface
#   /usr/lib/grenos-console/reveil-parents          appelé par la règle udev
#   /usr/lib/grenos-console/grenos-console-reveil   le réglage, par pkexec
#   /usr/lib/udev/rules.d/90-grenos-console-reveil.rules
#   /usr/share/polkit-1/actions/fr.grenos.console.policy
#   /usr/share/doc/grenos-console/README.md
# Aucun service systemd, aucun fichier d'autostart, rien dans /etc.
# (Prochaine étape : la fenêtre Tauri grenos-console et son entrée de menu.)
set -eu

version=${1:?version, par exemple 0.1.0}
sortie=${2:-.}
case "$version" in
  *[!0-9.]*|"") echo "version refusée : $version" >&2; exit 2 ;;
esac

ici=$(cd "$(dirname "$0")/.." && pwd)
linux=$(dirname "$ici")
racine=$(mktemp -d)
chmod 755 "$racine"  # sinon « ./ » du paquet serait en 700
trap 'rm -rf "$racine"' EXIT

install -d "$racine/DEBIAN" \
  "$racine/usr/share/grenos-console/web/polices" \
  "$racine/usr/lib/grenos-console" \
  "$racine/usr/lib/udev/rules.d" \
  "$racine/usr/share/polkit-1/actions" \
  "$racine/usr/share/doc/grenos-console"

install -m 644 "$ici"/web/*.html "$ici"/web/*.js "$ici"/web/*.css "$racine/usr/share/grenos-console/web/"
install -m 644 "$linux/ui/web/polices/SpaceGrotesk.ttf" "$linux/ui/web/polices/OFL-SpaceGrotesk.txt" "$racine/usr/share/grenos-console/web/polices/"
install -m 755 "$ici/systeme/reveil-parents" "$ici/systeme/grenos-console-reveil" "$racine/usr/lib/grenos-console/"
install -m 644 "$ici/systeme/90-grenos-console-reveil.rules" "$racine/usr/lib/udev/rules.d/"
install -m 644 "$ici/systeme/fr.grenos.console.policy" "$racine/usr/share/polkit-1/actions/"
install -m 644 "$ici/README.md" "$racine/usr/share/doc/grenos-console/"

sed "s/@VERSION@/$version/" "$ici/paquet/control" > "$racine/DEBIAN/control"
install -m 755 "$ici/paquet/postinst" "$ici/paquet/prerm" "$ici/paquet/postrm" "$racine/DEBIAN/"

mkdir -p "$sortie"
deb="$sortie/grenos-console_${version}_all.deb"
dpkg-deb --root-owner-group --build "$racine" "$deb" >/dev/null
( cd "$sortie" && sha256sum "$(basename "$deb")" > SHA256SUMS )
echo "$deb"
