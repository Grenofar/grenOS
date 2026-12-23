#!/bin/sh
# Les paquets de grenOS Serveur — à eux : ni ceux de grenOS (grenos-desktop),
# ni celui de la Console. Même version pour tous, celle de serveur/VERSION.
#
#   sh serveur/paquet/construire.sh <dossier de sortie>
#
#   grenos-serveur   l'OS serveur : ses services, ses réglages, gren, grenget
#   grenserveurs     l'application de GrenPlace : gérer des serveurs, ou faire
#                    de ce PC un serveur. UN SEUL .deb, complet à lui seul.
#
# (grenos-garage, le stockage commun, est à part : ../garage/construire.sh. Il
# ne va que sur les serveurs qu'on réunit.)
#
# Les deux portent le même programme `grenserveur` et ne vont jamais ensemble.
#
# GRENSERVEUR_BINAIRE et GRENSERVEURS_BINAIRE : les programmes déjà compilés.
# Sans le deuxième, l'application est sautée (l'image n'en a pas besoin).
set -eu
ici=$(cd "$(dirname "$0")/.." && pwd)
sortie=${1:-$ici/dist}
version=$(tr -d '[:space:]' < "$ici/VERSION")
echo "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$' || { echo "VERSION illisible : $version" >&2; exit 2; }
for f in outils/Cargo.toml app/Cargo.toml app/tauri.conf.json; do
  [ -f "$ici/$f" ] || continue
  grep -Eq "^(version = |  \"version\": )\"$version\"" "$ici/$f" || { echo "$f ne dit pas $version" >&2; exit 2; }
done
bin=${GRENSERVEUR_BINAIRE:-$ici/outils/target/release/grenserveur}
[ -x "$bin" ] || { echo "programme introuvable : $bin" >&2; exit 2; }
mkdir -p "$sortie"
travail=$(mktemp -d); chmod 755 "$travail"
trap 'rm -rf "$travail"' EXIT

pose() { install -D -m "$1" "$2" "$r$3"; }
nouveau() { r="$travail/$1"; mkdir -p "$r/DEBIAN"; chmod 755 "$r"; }
fini() { # nom, dépendances, autres champs, description
  { printf 'Package: %s\nVersion: %s\nArchitecture: amd64\nMaintainer: grenOS <grenos@grenos-dev.vercel.app>\nSection: admin\nPriority: optional\nHomepage: https://github.com/Grenofar/grenOS\nDepends: %s\n' "$1" "$version" "$2"
    [ -z "$3" ] || printf '%s\n' "$3"
    printf 'Description: %s\n' "$4"; } > "$r/DEBIAN/control"
  dpkg-deb --root-owner-group --build "$r" "$sortie/$1_${version}_amd64.deb" >/dev/null
  echo "$sortie/$1_${version}_amd64.deb"
}

programme() {
  pose 755 "$bin" /usr/bin/grenserveur
  pose 644 "$ici/catalogue.json" /usr/share/grenos-serveur/catalogue.json
  # Pour brancher le dépôt d'où vient grenos-garage (outils/src/garage.rs).
  pose 644 "$ici/systeme/grenos-apt.gpg" /usr/share/grenos-serveur/grenos-apt.gpg
}

services() { # port
  sed "s/@PORT@/$1/" "$ici/systeme/commun/grenos-ssh.socket" > "$travail/socket"
  pose 644 "$travail/socket" /usr/lib/systemd/system/grenos-ssh.socket
  for u in grenos-ssh@.service grenos-passages.service grenos-passages.timer; do pose 644 "$ici/systeme/commun/$u" "/usr/lib/systemd/system/$u"; done
  echo "$1" > "$travail/port"
  pose 644 "$travail/port" /usr/share/grenos-serveur/port
}

# ---- L'OS ----
nouveau grenos-serveur
programme
services 22
for u in grenos-bouton.service grenos-serveur-maj.service grenos-serveur-maj.timer grenos-heure.service grenos-heure.timer; do pose 644 "$ici/systeme/os/$u" "/usr/lib/systemd/system/$u"; done
pose 644 "$ici/systeme/os/journald.conf" /usr/lib/systemd/journald.conf.d/50-grenos-serveur.conf
pose 644 "$ici/systeme/os/sysctl.conf" /usr/lib/sysctl.d/50-grenos-serveur.conf
pose 755 "$ici/systeme/os/heure" /usr/lib/grenos-serveur/heure
pose 644 "$ici/systeme/os/modprobe.conf" /etc/modprobe.d/grenos-serveur.conf
pose 644 "$ici/systeme/os/apt.conf" /etc/apt/apt.conf.d/50grenos-serveur
pose 644 "$ici/systeme/os/dpkg.conf" /etc/dpkg/dpkg.cfg.d/50grenos-serveur
pose 644 "$ici/systeme/os/grenos-serveur.list" /etc/apt/sources.list.d/grenos-serveur.list
pose 644 "$ici/systeme/os/profil.sh" /etc/profile.d/grenos-serveur.sh
pose 644 "$ici/systeme/os/issue" /usr/share/grenos-serveur/issue
pose 644 "$ici/systeme/os/motd" /usr/share/grenos-serveur/motd
mkdir -p "$r/etc/grenos-serveur"; chmod 755 "$r/etc/grenos-serveur"
ln -s grenserveur "$r/usr/bin/gren"
ln -s grenserveur "$r/usr/bin/grenget"
(cd "$r" && find etc -type f | sed 's|^|/|') > "$r/DEBIAN/conffiles"
install -m 755 "$ici/paquet/os.postinst" "$r/DEBIAN/postinst"
install -m 755 "$ici/paquet/os.prerm" "$r/DEBIAN/prerm"
install -m 755 "$ici/paquet/os.postrm" "$r/DEBIAN/postrm"
fini grenos-serveur "libc6, libgcc-s1, dropbear-bin, ca-certificates, bash, sudo" "Conflicts: grenos-desktop, grenserveurs" "grenOS Serveur : le système, sans interface, au plus léger"

# ---- L'application ----
app=${GRENSERVEURS_BINAIRE:-}
[ -n "$app" ] || exit 0
[ -x "$app" ] || { echo "programme introuvable : $app" >&2; exit 2; }
nouveau grenserveurs
programme
# Le port 47822 : le 22 appartient peut-être déjà à un autre serveur SSH.
# Rien n'est allumé à l'installation : c'est la fenêtre qui le fait, quand on
# choisit d'être un serveur.
services 47822
pose 755 "$app" /usr/bin/grenserveurs
pose 644 "$ici/systeme/grenserveurs.desktop" /usr/share/applications/grenserveurs.desktop
pose 644 "$ici/systeme/grenserveurs.policy" /usr/share/polkit-1/actions/fr.grenos.serveur.policy
pose 644 "$ici/app/icons/icon.png" /usr/share/icons/hicolor/256x256/apps/grenserveurs.png
install -m 755 "$ici/paquet/app.postinst" "$r/DEBIAN/postinst"
install -m 755 "$ici/paquet/app.prerm" "$r/DEBIAN/prerm"
install -m 755 "$ici/paquet/app.postrm" "$r/DEBIAN/postrm"
fini grenserveurs "libc6, libgcc-s1, openssh-client, dropbear-bin, polkitd, pkexec, libwebkit2gtk-4.1-0, libgtk-3-0t64 | libgtk-3-0" "Conflicts: grenos-serveur" "GrenServeurs : gérer ses serveurs, ou faire de ce PC un serveur"
