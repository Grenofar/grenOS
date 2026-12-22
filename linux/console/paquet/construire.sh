#!/bin/sh
# grenOS Console — construire le paquet séparé grenos-console_<version>_amd64.deb
#
#   sh linux/console/paquet/construire.sh 0.2.0 /chemin/de/sortie
#
# Le binaire : GRENOS_CONSOLE_BINAIRE s'il est donné (la CI le compile dans
# Debian trixie), sinon `cargo build --release` dans linux/console/app.
#
# Le paquet est attaché à une version publiée du dépôt GitHub (étiquette
# console-v<version>), avec son SHA256SUMS : c'est là, et seulement là, que
# Paramètres et la Console vont le chercher. Il n'entre JAMAIS dans
# includes.chroot, ni dans grenos-desktop, ni dans l'ISO.
#
# Ce qu'il pose (et que dpkg retire tout seul à la désinstallation) :
#   /usr/bin/grenos-console                          la Console (pages intégrées)
#   /usr/share/applications/grenos-console.desktop   son entrée dans le menu
#   /usr/share/icons/hicolor/512x512/apps/grenos-console.png
#   /usr/lib/grenos-console/reveil-parents           appelé par la règle udev
#   /usr/lib/grenos-console/grenos-console-reveil    le réglage, par pkexec
#   /usr/lib/grenos-console/{session,bureau}         la session sans bureau
#   /usr/lib/grenos-console/{connexion,connexion-choix}  la connexion à la manette
#   /usr/lib/grenos-console/maj-tout                 grenOS et la Console, par pkexec
#   /usr/share/xgreeters/grenos-console-connexion.desktop
#   /usr/lib/udev/rules.d/90-grenos-console-reveil.rules
#   /usr/lib/systemd/system-sleep/grenos-console-reveil   le réveil, juste avant la veille
#   /usr/share/polkit-1/actions/fr.grenos.console.policy
#   /usr/share/doc/grenos-console/README.md
# Aucun service systemd, aucun fichier d'autostart, rien dans /etc.
set -eu

version=${1:?version, par exemple 0.2.0}
sortie=${2:-.}
case "$version" in
  *[!0-9.]*|"") echo "version refusée : $version" >&2; exit 2 ;;
esac

ici=$(cd "$(dirname "$0")/.." && pwd)
if [ "$(tr -d '[:space:]' < "$ici/VERSION")" != "$version" ]; then
  echo "linux/console/VERSION ne dit pas $version" >&2; exit 2
fi
grep -q "^version = \"$version\"" "$ici/app/Cargo.toml" || { echo "app/Cargo.toml ne dit pas $version" >&2; exit 2; }

binaire=${GRENOS_CONSOLE_BINAIRE:-}
if [ -z "$binaire" ]; then
  (cd "$ici/app" && cargo build --release)
  binaire="$ici/app/target/release/grenos-console"
fi
[ -x "$binaire" ] || { echo "binaire introuvable : $binaire" >&2; exit 2; }

racine=$(mktemp -d)
chmod 755 "$racine"  # sinon « ./ » du paquet serait en 700
trap 'rm -rf "$racine"' EXIT

install -d "$racine/DEBIAN" "$racine/usr/bin" "$racine/usr/share/applications" \
  "$racine/usr/share/icons/hicolor/512x512/apps" "$racine/usr/lib/grenos-console" \
  "$racine/usr/lib/udev/rules.d" "$racine/usr/lib/systemd/system-sleep" "$racine/usr/share/polkit-1/actions" "$racine/usr/share/xgreeters" "$racine/usr/share/doc/grenos-console"

install -m 755 "$binaire" "$racine/usr/bin/grenos-console"
install -m 644 "$ici/systeme/grenos-console.desktop" "$racine/usr/share/applications/"
install -m 644 "$ici/app/icons/icon.png" "$racine/usr/share/icons/hicolor/512x512/apps/grenos-console.png"
install -m 755 "$ici/systeme/reveil-parents" "$ici/systeme/grenos-console-reveil" \
  "$ici/systeme/session" "$ici/systeme/bureau" "$ici/systeme/connexion" "$ici/systeme/connexion-choix" "$ici/systeme/maj-tout" "$racine/usr/lib/grenos-console/"
install -m 644 "$ici/systeme/grenos-console-connexion.desktop" "$racine/usr/share/xgreeters/"
install -m 644 "$ici/systeme/90-grenos-console-reveil.rules" "$racine/usr/lib/udev/rules.d/"
install -m 755 "$ici/systeme/veille-reveil" "$racine/usr/lib/systemd/system-sleep/grenos-console-reveil"
install -m 644 "$ici/systeme/fr.grenos.console.policy" "$racine/usr/share/polkit-1/actions/"
install -m 644 "$ici/README.md" "$racine/usr/share/doc/grenos-console/"

sed "s/@VERSION@/$version/" "$ici/paquet/control" > "$racine/DEBIAN/control"
install -m 755 "$ici/paquet/postinst" "$ici/paquet/prerm" "$ici/paquet/postrm" "$racine/DEBIAN/"

mkdir -p "$sortie"
deb="$sortie/grenos-console_${version}_amd64.deb"
dpkg-deb --root-owner-group --build "$racine" "$deb" >/dev/null
( cd "$sortie" && sha256sum "$(basename "$deb")" > SHA256SUMS )
echo "$deb"
