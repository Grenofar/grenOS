#!/bin/sh
# Les programmes Rust de linux/outils (9 décembre : plus aucun Python dans
# grenOS), compilés dans Debian trixie avec le MÊME Rust que
# construire-binaires.sh, puis posés dans includes.chroot aux chemins de
# linux/outils/destinations.
#
#   scripts/construire-outils.sh             essais puis compilation
#   scripts/construire-outils.sh sans-essais
#   scripts/construire-outils.sh local       avec le cargo de cette machine
#
# Les essais de la CI qui lancent le moteur d'installation du dépôt (cle.yml)
# l'appellent avant : le moteur n'est plus un script qu'on lit tel quel.
set -eu

RUST=$(sed -n 's/^RUST=//p' scripts/construire-binaires.sh)
ESSAIS=1
LOCAL=0
for a in "$@"; do
    case "$a" in
        sans-essais) ESSAIS=0 ;;
        local) LOCAL=1 ;;
    esac
done

if [ "$LOCAL" = 1 ]; then
    ( cd linux/outils
      [ "$ESSAIS" = 1 ] && cargo test --release --locked
      cargo build --release --locked )
else
    docker run --rm -v "$PWD:/work" -w /work/linux/outils \
        -e CARGO_TERM_COLOR=never -e ESSAIS="$ESSAIS" \
        -e SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-}" \
        "$RUST" sh -ec '
          [ "$ESSAIS" = 1 ] && cargo test --release --locked
          cargo build --release --locked
        '
fi

SUDO=
[ -w linux/config/includes.chroot/usr/lib/grenos ] || SUDO=sudo
grep -v '^#' linux/outils/destinations | while read -r nom chemin; do
    [ -n "$nom" ] || continue
    $SUDO install -D -m 0755 "linux/outils/target/release/$nom" \
        "linux/config/includes.chroot/$chemin"
    sha256sum "linux/config/includes.chroot/$chemin"
done
