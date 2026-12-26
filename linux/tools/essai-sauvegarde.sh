#!/bin/sh
# Essai de grenos-sauvegarde et de la place faite par grenos-partitions
# (23 décembre).
#   sh linux/tools/essai-sauvegarde.sh
#
# De vraies copies par rsync, d'une fausse maison vers un faux disque ; de faux
# lsblk, findmnt et umount pour les partitions. Rien de cette machine n'est lu
# ni changé.
set -u
ICI=$(cd "$(dirname "$0")/../.." && pwd)
L="$ICI/linux/config/includes.chroot/usr/lib/grenos"
command -v rsync >/dev/null 2>&1 || { echo "sauvegarde : rsync absent, essai saute"; exit 0; }
T=$(mktemp -d)
trap 'chmod -R u+rwX "$T" 2>/dev/null; rm -rf "$T"' EXIT
export HOME="$T/maison" USER=lea XDG_RUNTIME_DIR="$T/run" GRENOS_MEDIAS="$T/medias" T
mkdir -p "$HOME/Documents" "$HOME/Images" "$T/medias/CLE" "$T/run" "$T/bin"
N=0; FAUTES=0
juste() { # titre, attendu, obtenu
    N=$((N + 1))
    if [ "$2" = "$3" ]; then echo "  [ok] $1"; else
        echo "  [FAUTE] $1 : attendu « $2 », obtenu « $3 »"; FAUTES=$((FAUTES + 1)); fi
}
printf '#!/bin/sh\necho "$*" >> "$T/notifications"\n' > "$T/bin/notify-send"
printf '#!/bin/sh\nexit 0\n' > "$T/bin/grenos-dire"
chmod +x "$T"/bin/*
export PATH="$T/bin:$PATH"
C="$T/medias/CLE/grenOS-sauvegardes/$(hostname 2>/dev/null || echo grenos)-lea"
copies() { ls -1 "$C" 2>/dev/null | wc -l | tr -d ' '; }
copier() { sh "$L/grenos-sauvegarde" --forcer > "$T/dit" 2>&1; }

echo un > "$HOME/Documents/a.txt"; echo deux > "$HOME/Images/b.jpg"
copier
juste "une copie, entiere" "1 un deux" "$(copies) $(cat "$C"/*/Documents/a.txt "$C"/*/Images/b.jpg | tr '\n' ' ' | sed 's/ $//')"
rm -rf "$C"

# Un fichier qu'on ne peut pas lire : tout le reste est copié, et c'est dit.
# (root lit tout : dans un conteneur, un faux rsync rend 23 à sa place.)
echo x > "$HOME/Documents/ferme"; chmod 000 "$HOME/Documents/ferme"
if [ "$(id -u)" = 0 ]; then
    printf '#!/bin/sh\n/usr/bin/rsync --exclude=ferme "$@"\necho "rsync: [sender] send_files failed to open ferme: Permission denied (13)" >&2\nexit 23\n' > "$T/bin/rsync"
    chmod +x "$T/bin/rsync"
fi
copier
juste "un fichier illisible n annule pas la sauvegarde" "1 un" "$(copies) $(cat "$C"/*/Documents/a.txt 2>/dev/null)"
juste "et on dit qu il manque" 1 "$(grep -c "n'ont pas pu etre copies" "$T/dit")"
chmod 600 "$HOME/Documents/ferme"; rm -f "$HOME/Documents/ferme" "$T/bin/rsync"; rm -rf "$C"

# Disque plein : le faux rsync manque de place tant que la vieille copie est là.
mkdir -p "$C/2026-01-01_1000/Documents" "$C/2026-01-02_1000/Documents"
cat > "$T/bin/rsync" <<'FAUX'
#!/bin/sh
if [ -e "$PLEIN" ]; then echo "rsync: write failed: No space left on device (28)" >&2; exit 11; fi
exec /usr/bin/rsync "$@"
FAUX
chmod +x "$T/bin/rsync"
export PLEIN="$C/2026-01-01_1000"
copier
juste "disque plein : la plus ancienne laisse sa place, la neuve se fait" "non oui un" \
    "$([ -e "$C/2026-01-01_1000" ] && echo oui || echo non) $([ -e "$C/2026-01-02_1000" ] && echo oui || echo non) $(cat "$C"/2026-*/Documents/a.txt 2>/dev/null || cat "$C"/*/Documents/a.txt)"
rm -rf "$C"; mkdir -p "$C/2026-01-02_1000"; PLEIN="$C/2026-01-02_1000"
copier; copier
juste "plein avec une seule copie : elle reste, rien a moitie" "2026-01-02_1000" "$(ls "$C")"
juste "et la personne est prevenue, une fois par jour" 1 "$(wc -l < "$T/notifications" | tr -d ' ')"
rm -f "$T/bin/rsync"

# Une sauvegarde en cours : la seconde s'en va sans rien toucher.
mkdir -p "$C/2026-12-01_1000.partielle"
( exec 9>"$T/run/grenos-sauvegarde-$(id -u).verrou"; flock 9; sleep 2 ) &
sleep 0.5; copier
juste "deja en cours : sa copie partielle n est pas effacee" oui "$([ -d "$C/2026-12-01_1000.partielle" ] && echo oui || echo non)"
wait

echo "--- demonter avant de formater ---"
printf '#!/bin/sh\necho /dev/sdb1\n' > "$T/bin/lsblk"
printf '#!/bin/sh\necho "/media/lea/Disque\\\\x20ssd"\n' > "$T/bin/findmnt"
cat > "$T/bin/umount" <<'FAUX'
#!/bin/sh
echo "umount $*" >> "$T/umount"
[ ! -e "$T/occupe" ]
FAUX
chmod +x "$T"/bin/*
{ echo 'refus() { echo "$*"; exit 1; }'; sed -n '/^demonter_tout() {/,/^}/p' "$L/grenos-partitions"; echo 'demonter_tout /dev/sdb1 && echo libre'; } > "$T/bloc"
juste "un nom avec un espace se demonte" "libre umount --all-targets /dev/sdb1" "$(sh "$T/bloc") $(cat "$T/umount")"
: > "$T/occupe"; : > "$T/umount"
juste "occupee : refus, avec le vrai nom" "La partition est utilisée (ouverte dans /media/lea/Disque ssd) : ferme ce qui y est ouvert, puis réessaie." "$(sh "$T/bloc")"
juste "et jamais demontee de force" 0 "$(grep -c -e ' -l\|lazy' "$T/umount")"

echo
if [ "$FAUTES" -gt 0 ]; then echo "sauvegarde : $FAUTES faute(s) sur $N"; exit 1; fi
echo "sauvegarde : $N cas justes"
