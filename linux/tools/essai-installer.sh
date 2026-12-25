#!/bin/sh
# Essai de grenos-installer sur une machine factice (21 novembre).
#   sh linux/tools/essai-installer.sh
#
# La machine de Grenofar, telle que la session de la clé la voit : la clé
# grenOS (sdc, montée par live-boot), le SSD Samsung (sda) qu'il a ouvert dans
# « Ce PC », le disque dur (sdb) fermé, et Windows (nvme0n1p3) monté en
# lecture seule par grenos-windows. Le lanceur doit refermer le SSD et
# Windows, ne JAMAIS toucher à la clé, puis ouvrir Calamares.
set -eu
ICI=$(cd "$(dirname "$0")" && pwd)
S="$ICI/../config/includes.chroot/usr/bin/grenos-installer"
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
mkdir -p "$T/bin"
JOURNAL="$T/journal"
: > "$JOURNAL"

cat > "$T/bin/findmnt" <<'EOF'
#!/bin/sh
[ "$*" = "-rno SOURCE /run/live/medium" ] && echo /dev/sdc1
exit 0
EOF
cat > "$T/bin/lsblk" <<'EOF'
#!/bin/sh
case "$*" in
    "-rno PKNAME /dev/sdc1") echo sdc ;;
    "-rno PATH,PKNAME,TYPE,MOUNTPOINT")
        echo "/dev/sda  disk "
        echo "/dev/sda1 sda part /media/grenos/Disque\\x20ssd\\x20256gb"
        echo "/dev/sdb  disk "
        echo "/dev/sdb1 sdb part "
        echo "/dev/sdc  disk "
        echo "/dev/sdc1 sdc part /run/live/medium"
        echo "/dev/nvme0n1  disk "
        echo "/dev/nvme0n1p1 nvme0n1 part "
        echo "/dev/nvme0n1p3 nvme0n1 part /media/windows"
        ;;
esac
EOF
cat > "$T/bin/systemctl" <<EOF
#!/bin/sh
echo "systemctl \$*" >> "$JOURNAL"
exit 0
EOF
cat > "$T/bin/udisksctl" <<EOF
#!/bin/sh
echo "udisksctl \$*" >> "$JOURNAL"
exit 0
EOF
cat > "$T/bin/pkexec" <<EOF
#!/bin/sh
echo "pkexec \$*" >> "$JOURNAL"
exit 0
EOF
printf '#!/bin/sh\nexit 0\n' > "$T/bin/grenos-dire"
# Aucun autre Calamares ouvert (le cas « autre installateur » plus bas le
# change).
printf '#!/bin/sh\nexit 1\n' > "$T/bin/pgrep"
chmod +x "$T"/bin/*
export GRENOS_VERROU_INSTALLATEUR="$T/verrou"
# ISOLÉ DE LA MACHINE (23 décembre). Lancé sur un vrai grenOS, ce premier
# passage trouvait le vrai moteur et le vrai EFI : il ouvrait pour de bon la
# page « Installer grenOS » au lieu du secours, et neuf cas étaient faux. Pas
# de moteur ni d'EFI ici, sauf là où un cas les pose.
export GRENOS_MOTEUR="$T/absent" GRENOS_EFI="$T/sans-efi"
printf '#!/bin/sh\nexit 0\n' > "$T/bin/grenos-ui"
chmod +x "$T/bin/grenos-ui"

PATH="$T/bin:$PATH" sh "$S" 2>/dev/null

fautes=0
attendu() { # motif, titre
    if grep -q -- "$1" "$JOURNAL"; then echo "ok   $2"; else echo "FAUX $2"; fautes=$((fautes + 1)); fi
}
jamais() { # motif, titre
    if grep -q -- "$1" "$JOURNAL"; then echo "FAUX $2"; fautes=$((fautes + 1)); else echo "ok   $2"; fi
}
attendu "systemctl stop grenos-windows.service" "Windows (monte par grenos-windows) : service arrete, il referme"
attendu "udisksctl unmount -b /dev/sda1" "le SSD ouvert dans Ce PC est referme"
attendu "udisksctl unmount -b /dev/nvme0n1p3" "Windows est referme meme s il reste monte"
jamais  "/dev/sdc1" "la cle grenOS n est jamais touchee"
jamais  "/dev/sdb1" "un disque deja ferme n est pas touche"
attendu "pkexec /usr/bin/calamares" "puis l installateur s ouvre (pkexec calamares)"
# La clé cachée à l'installateur AVANT qu'il s'ouvre, rendue APRÈS (21
# novembre : Calamares l'avait prise pour partition EFI, grub-install code 1).
ordre=$(grep -n -E 'grenos-cle-masquee|pkexec' "$JOURNAL" | cut -d: -f2- | tr '\n' '|')
if [ "$ordre" = "systemctl start grenos-cle-masquee.service|pkexec /usr/bin/calamares|systemctl stop grenos-cle-masquee.service|" ]; then
    echo "ok   la cle est cachee avant l installateur et rendue apres"
else
    echo "FAUX la cle doit etre cachee avant l installateur et rendue apres (vu : $ordre)"; fautes=$((fautes + 1))
fi
if grep -n 'udisksctl\|grenos-windows' "$JOURNAL" | tail -n 1 | cut -d: -f1 | \
        { read -r dernier; premier=$(grep -n pkexec "$JOURNAL" | cut -d: -f1); [ "$dernier" -lt "$premier" ]; }; then
    echo "ok   l installateur s ouvre apres les disques liberes"
else
    echo "FAUX l installateur doit s ouvrir APRES que les disques sont liberes"; fautes=$((fautes + 1))
fi
[ -e "$T/verrou" ] && { echo "FAUX le verrou reste apres la fermeture"; fautes=$((fautes + 1)); } \
    || echo "ok   le verrou part avec l installateur"

# ---- Un second clic pendant que le premier installateur est ouvert (21
# novembre, 20 h 29 : le second lanceur avait RENDU la clé au premier
# Calamares). Le verrou est tenu par un processus vivant : ce shell.
: > "$JOURNAL"
mkdir "$T/verrou" && echo "$$" > "$T/verrou/pid"
PATH="$T/bin:$PATH" sh "$S" 2>/dev/null
jamais "pkexec" "second clic : aucun second installateur"
jamais "grenos-cle-masquee" "second clic : la cle reste cachee au premier (rien n est rendu)"
jamais "udisksctl" "second clic : aucun disque n est touche"
[ -e "$T/verrou/pid" ] && [ "$(cat "$T/verrou/pid")" = "$$" ] && echo "ok   second clic : le verrou du premier reste" \
    || { echo "FAUX second clic : le verrou du premier a ete pris"; fautes=$((fautes + 1)); }
rm -rf "$T/verrou"

# ---- Un verrou laissé par une session coupée (processus mort) : il ne
# bloque personne.
: > "$JOURNAL"
sh -c 'exit 0' & mort=$!; wait "$mort"
mkdir "$T/verrou" && echo "$mort" > "$T/verrou/pid"
PATH="$T/bin:$PATH" sh "$S" 2>/dev/null
attendu "pkexec /usr/bin/calamares" "verrou d une session coupee : l installateur s ouvre quand meme"

# ---- Un autre Calamares encore ouvert quand le nôtre se ferme (lancé
# ailleurs) : la clé reste cachée.
: > "$JOURNAL"
printf '#!/bin/sh\nexit 0\n' > "$T/bin/pgrep"
PATH="$T/bin:$PATH" sh "$S" 2>/dev/null
attendu "systemctl start grenos-cle-masquee.service" "autre installateur ouvert : la cle est cachee"
jamais  "systemctl stop grenos-cle-masquee.service" "autre installateur ouvert : la cle n est pas rendue sous lui"

# ---- Notre installateur (22 novembre) : « Installer grenOS » l'ouvre, et
# Calamares ne reste qu'avec --secours.
: > "$JOURNAL"
printf '#!/bin/sh\nexit 1\n' > "$T/bin/pgrep"
cat > "$T/bin/grenos-ui" <<EOF
#!/bin/sh
echo "grenos-ui \$*" >> "$JOURNAL"
exit 0
EOF
chmod +x "$T/bin/grenos-ui"
printf '#!/bin/sh\nexit 0\n' > "$T/moteur"
chmod +x "$T/moteur"
export GRENOS_MOTEUR="$T/moteur"
mkdir "$T/efi"
export GRENOS_EFI="$T/efi"
PATH="$T/bin:$PATH" sh "$S" 2>/dev/null
attendu "grenos-ui installation" "Installer grenOS ouvre notre installateur"
jamais  "pkexec" "notre installateur : Calamares ne s ouvre pas"
jamais  "grenos-cle-masquee" "notre installateur : la cle n a pas a etre cachee"
jamais  "udisksctl" "notre installateur : aucun disque referme avant le choix"
[ -e "$T/verrou" ] && { echo "FAUX notre installateur laisse un verrou"; fautes=$((fautes + 1)); } \
    || echo "ok   notre installateur ne laisse aucun verrou"
: > "$JOURNAL"
PATH="$T/bin:$PATH" sh "$S" --secours 2>/dev/null
attendu "pkexec /usr/bin/calamares" "--secours ouvre encore Calamares"
jamais  "grenos-ui" "--secours n ouvre pas les deux"

# Le correctif pose ce lanceur sur des images qui n'ont pas notre moteur :
# un bouton qui ouvrirait une page absente serait un bouton sans rien derrière.
: > "$JOURNAL"
GRENOS_MOTEUR="$T/absent" PATH="$T/bin:$PATH" sh "$S" 2>/dev/null
attendu "pkexec /usr/bin/calamares" "image sans notre moteur : Calamares s ouvre"
jamais  "grenos-ui" "image sans notre moteur : pas de page absente"

# Démarré en BIOS (capture de l'image complète, run 45020774130) : notre
# moteur refuse, et la version publiée, elle, laissait installer.
: > "$JOURNAL"
GRENOS_EFI="$T/sans-efi" PATH="$T/bin:$PATH" sh "$S" 2>/dev/null
attendu "pkexec /usr/bin/calamares" "demarre en BIOS : Calamares reste"
jamais  "grenos-ui" "demarre en BIOS : pas de page qui ne ferait que refuser"

[ "$fautes" -eq 0 ] && echo "installer : 27 cas justes" || { echo "installer : $fautes faute(s)"; cat "$JOURNAL"; exit 1; }
