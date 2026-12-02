#!/bin/sh
# grenos-pilotes-a-charger, sur un faux dpkg-query et un faux /sys (3 décembre).
#
#   sh linux/tools/essai-pilotes-a-charger.sh
#
# Un pilote NVIDIA ou un noyau mis à jour pendant grenos-maj-demarrage ne sert
# qu'au démarrage suivant : le script doit le dire, et ne rien dire sinon.
set -u
ICI=$(cd "$(dirname "$0")" && pwd)
SCRIPT="$ICI/../config/includes.chroot/usr/lib/grenos/grenos-pilotes-a-charger"
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
FAUTES=0
CAS=0
ok() { CAS=$((CAS + 1)); echo "  [ok] $*"; }
faute() { CAS=$((CAS + 1)); echo "  [FAUTE] $*"; FAUTES=$((FAUTES + 1)); }

mkdir -p "$T/bin" "$T/sys/module/nvidia"
# Le faux dpkg-query répond selon le motif demandé : les noyaux, ou le pilote.
cat > "$T/bin/dpkg-query" <<'EOF'
#!/bin/sh
case "$*" in
    *linux-image-*) cat "$ETAT/noyaux" 2>/dev/null ;;
    *libnvidia-gl-*) cat "$ETAT/nvidia" 2>/dev/null ;;
esac
EOF
chmod 0755 "$T/bin/dpkg-query"
export ETAT="$T" GRENOS_ESSAI_BIN="$T/bin" GRENOS_SYSFS="$T/sys" GRENOS_CMDLINE="$T/cmdline"

lancer() { sh "$SCRIPT" "$@"; }
echo "BOOT_IMAGE=/vmlinuz root=UUID=x ro quiet" > "$T/cmdline"
printf 'ii  linux-image-7.0.0-44-generic 7.0.0-44.44\n' > "$T/noyaux"
printf 'ii  580.196.07-0ubuntu0.26.04.1\n' > "$T/nvidia"
echo 580.196.07 > "$T/sys/module/nvidia/version"
lancer --noyaux > "$T/avant"

[ -z "$(lancer "$T/avant")" ] && ok "rien n'a change : rien a dire" || faute "rien n'a change, et pourtant : $(lancer "$T/avant")"

grep -q 'linux-image-7.0.0-44-generic 7.0.0-44.44' "$T/avant" \
    && ok "--noyaux ecrit la liste des noyaux poses" || faute "--noyaux : $(cat "$T/avant")"

printf 'ii  580.205.01-0ubuntu0.26.04.1\n' > "$T/nvidia"
r=$(lancer "$T/avant")
[ "$r" = "pilote NVIDIA 580.196.07 -> 580.205.01" ] && ok "pilote NVIDIA neuf, ancien module charge : $r" || faute "pilote neuf : « $r »"

printf 'ii  linux-image-7.0.0-44-generic 7.0.0-44.44\nii  linux-image-7.0.0-45-generic 7.0.0-45.45\n' > "$T/noyaux"
r=$(lancer "$T/avant")
[ "$r" = "pilote NVIDIA 580.196.07 -> 580.205.01, noyau" ] && ok "pilote et noyau neufs : $r" || faute "pilote et noyau : « $r »"

printf 'ii  580.196.07-0ubuntu0.26.04.1\n' > "$T/nvidia"
r=$(lancer "$T/avant")
[ "$r" = "noyau" ] && ok "noyau neuf seul : $r" || faute "noyau seul : « $r »"

printf 'ii  linux-image-7.0.0-44-generic 7.0.0-44.44\nrc  linux-image-6.12.0-1-amd64 6.12.1-1\n' > "$T/noyaux"
[ -z "$(lancer "$T/avant")" ] && ok "un vieux noyau retire (rc) ne compte pas" || faute "noyau rc : $(lancer "$T/avant")"

printf 'ii  linux-image-7.0.0-44-generic 7.0.0-44.44\nii  linux-binary-7.3.5+deb13-amd64 7.3.5-1~bpo13+1\n' > "$T/noyaux"
[ "$(lancer "$T/avant")" = "noyau" ] && ok "noyau Debian neuf (linux-binary) : noyau" || faute "linux-binary : « $(lancer "$T/avant") »"
printf 'ii  linux-image-7.0.0-44-generic 7.0.0-44.44\n' > "$T/noyaux"

rm -f "$T/sys/module/nvidia/version"
printf 'ii  580.205.01-0ubuntu0.26.04.1\n' > "$T/nvidia"
[ -z "$(lancer "$T/avant")" ] && ok "pas de module NVIDIA charge (premiere pose) : rien" || faute "sans module : $(lancer "$T/avant")"

: > "$T/nvidia"
echo 580.196.07 > "$T/sys/module/nvidia/version"
[ -z "$(lancer "$T/avant")" ] && ok "pas de bibliotheques NVIDIA : rien" || faute "sans bibliotheques : $(lancer "$T/avant")"

printf 'ii  580.205.01-0ubuntu0.26.04.1\n' > "$T/nvidia"
echo "BOOT_IMAGE=/live/vmlinuz boot=live components quiet" > "$T/cmdline"
[ -z "$(lancer "$T/avant")" ] && ok "cle live : jamais de redemarrage" || faute "cle live : $(lancer "$T/avant")"

echo "BOOT_IMAGE=/vmlinuz root=UUID=x ro quiet" > "$T/cmdline"
[ -z "$(lancer "$T/nexiste-pas")" ] || [ "$(lancer "$T/nexiste-pas")" = "pilote NVIDIA 580.196.07 -> 580.205.01" ] \
    && ok "sans liste d'avant : seul le pilote compte" || faute "sans liste : $(lancer "$T/nexiste-pas")"

echo "pilotes a charger : $((CAS - FAUTES)) cas sur $CAS justes"
[ "$FAUTES" = 0 ]
