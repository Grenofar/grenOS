#!/bin/bash
# UN GRENOS CHIFFRÉ REDÉMARRE, ET SA PHRASE SE TAPE EN AZERTY (1er janvier 2027).
#
#   sudo bash linux/correctif/essai-disque-chiffre.sh <iso> <couche.squashfs> <sortie>
#
# Ce que `cargo test` ne peut pas prouver :
#   - l'image de démarrage demande vraiment la phrase, et sait ouvrir le disque ;
#   - elle la demande avec le CLAVIER CHOISI. La phrase est « azertyuiop », et la
#     machine appuie sur les touches q, w, e, r… d'un QWERTY : ce sont les mêmes
#     touches. Si le clavier n'a pas suivi, la phrase est fausse, et rien ne
#     s'ouvre — exactement ce que vivrait quelqu'un en France ;
#   - une phrase fausse n'ouvre rien, et la bonne marche ensuite ;
#   - sans elle, rien de ce que porte le disque ne se lit ;
#   - la CLÉ DE SECOURS l'ouvre aussi, d'un bloc ou par groupes ;
#   - GrenRecovery l'ouvre avec elle, refait son noyau et son menu, et le disque
#     réparé redémarre.
#
# Rien ne touche aux disques de la machine qui lance l'essai : un fichier monté
# en boucle, et jamais sa NVRAM.
set -euo pipefail
ISO=$1
COUCHE=$2
OUT=$3
ICI=$(cd "$(dirname "$0")" && pwd)
RACINE="$ICI/../.."
ECRAN="$RACINE/scripts/ci-screen.py"
MOTEUR="$RACINE/linux/config/includes.chroot/usr/lib/grenos/grenos-installation"
PHRASE=azertyuiop
SECOURS=bcdefghjknprstuvxbcdefgh
GROUPES="bcde fghj knpr stuv xbcd efgh"
RECUP="$RACINE/linux/config/includes.chroot/usr/lib/grenos/grenos-recuperation"
TOUCHES="q w e r t y u i o p"
mkdir -p "$OUT/cle-factice/grenos" "$OUT/vu"
OUT=$(cd "$OUT" && pwd)
MON="$OUT/mon.sock"
DISQUE="$OUT/disque.img"
VU="$OUT/vu"
SERIE="$OUT/serie.log"
QEMU=""
BOUCLE=""

etape() { echo; echo "=== $* ==="; }
faute() { echo "::error::$*"; echo "CHIFFREMENT : ECHEC — $*" >> "$OUT/verdict.txt"; exit 1; }
# Le code de sortie est celui de l'essai : un ménage qui n'a rien à faire (QEMU
# déjà éteint) rendait l'essai rouge, et perdait les captures.
ranger() {
    local code=$?
    set +e
    if [ -n "$QEMU" ]; then kill "$QEMU" 2>/dev/null; wait "$QEMU" 2>/dev/null; fi
    cp /var/log/grenos-installation.log "$OUT/moteur-journal.log" 2>/dev/null
    umount -R "$VU" 2>/dev/null
    cryptsetup close grenos-racine 2>/dev/null
    cryptsetup close essai-coffre 2>/dev/null
    if [ -n "$BOUCLE" ]; then losetup -d "$BOUCLE" 2>/dev/null; fi
    for f in "$OUT"/*.ppm; do
        [ -f "$f" ] || continue
        python3 "$ECRAN" judge "$f" "${f%.ppm}.png" > "${f%.ppm}.txt" 2>&1
        rm -f "$f"
    done
    rm -f "$OUT/fs.sq" "$DISQUE" "$OUT/vars.fd" "$MON"
    chmod -R a+rX "$OUT" 2>/dev/null
    exit "$code"
}
trap ranger EXIT
touche() { python3 "$ECRAN" send "$MON" "sendkey $1" > /dev/null 2>&1 || true; sleep "${2:-0.4}"; }
photo() { python3 "$ECRAN" grab "$MON" "$OUT/$1.ppm" > /dev/null 2>&1 || true; }
combien() { grep -ac "$1" "$SERIE" || true; }
attendre() { # texte, secondes
    for _ in $(seq 1 "$2"); do [ "$(combien "$1")" -gt 0 ] && return 0; sleep 1; done
    return 1
}

etape "installer, chiffré"
xorriso -osirrox on -indev "$ISO" -extract /live/filesystem.squashfs "$OUT/fs.sq" > /dev/null 2>&1
truncate -s 24G "$DISQUE"
BOUCLE=$(losetup -fP --show "$DISQUE")
udevadm settle || true
moteur() {
    env GRENOS_IMAGES="$OUT/fs.sq:$COUCHE" GRENOS_SANS_EFI=1 GRENOS_SANS_NVRAM=1 GRENOS_CLE="$OUT/cle-factice" "$MOTEUR" "$1"
}
EMPREINTE=$(moteur lister | python3 -c '
import json, sys
print(next(d["empreinte"] for d in json.load(sys.stdin)["disques"] if d["dev"] == sys.argv[1]))' "$BOUCLE")
PHRASE="$PHRASE" SECOURS="$SECOURS" python3 -c '
import json, os, sys
print(json.dumps({"disque": sys.argv[1], "empreinte": sys.argv[2], "effacer": True, "supprimer": [],
  "zone_mio": None, "taille_mio": 0, "chiffrement": {"phrase": os.environ["PHRASE"], "secours": os.environ["SECOURS"]},
  "compte": {"login": "lea", "nom": "Léa", "mot_de_passe": "essai", "ouverture_auto": True},
  "clavier": {"disposition": "fr", "variante": ""}, "fuseau": "Europe/Paris"}))' "$BOUCLE" "$EMPREINTE" \
    | moteur installer > "$OUT/installation.log" 2>&1 \
    || { tail -n 20 "$OUT/installation.log"; tail -n 60 /var/log/grenos-installation.log || true; faute "le moteur s est arrete"; }
grep -q '^FINI$' "$OUT/installation.log" || faute "le moteur n a pas dit FINI"
if grep -qF "$PHRASE" "$OUT/installation.log" /var/log/grenos-installation.log; then faute "la phrase est dans un journal"; fi
if grep -qF -e "$SECOURS" -e "$GROUPES" "$OUT/installation.log" /var/log/grenos-installation.log; then faute "la cle de secours est dans un journal"; fi
[ ! -e /dev/mapper/grenos-racine ] || faute "le coffre est reste ouvert : on ne pourrait pas recommencer"

etape "ce que porte le disque, sans la phrase"
udevadm settle || true
cryptsetup isLuks --type luks2 "${BOUCLE}p3" || faute "la partition de grenOS n est pas chiffree"
mount -o ro "${BOUCLE}p2" "$VU"
ls "$VU"/vmlinuz-* "$VU"/initrd.img-* "$VU/grub/grub.cfg" > /dev/null || faute "le demarrage n est pas sur sa partition"
if grep -rqF "$PHRASE" "$VU" 2>/dev/null; then faute "la phrase est en clair sur /boot"; fi
umount "$VU"
# Un nom que grenOS écrit en clair dans /etc/passwd : introuvable dans l'image.
if grep -aqF 'lea:x:1000:1000' "${BOUCLE}p3"; then faute "le contenu du disque se lit sans la phrase"; fi
if printf 'qwertyuiop' | cryptsetup open --test-passphrase --key-file - "${BOUCLE}p3" 2>/dev/null; then faute "une autre phrase ouvre le disque"; fi
printf '%s' "$PHRASE" | cryptsetup open --key-file - "${BOUCLE}p3" essai-coffre || faute "la phrase n ouvre pas le disque"
mount -o ro /dev/mapper/essai-coffre "$VU"
grep -q '^lea:x:1000:1000' "$VU/etc/passwd" || faute "le systeme n est pas dans le coffre"
[ -z "$(ls "$VU/boot")" ] || faute "un noyau est cache sous /boot : les mises a jour l oublieraient"
cat "$VU/etc/fstab" "$VU/etc/crypttab"
umount "$VU"
cryptsetup close essai-coffre

etape "GrenRecovery : la cle de secours ouvre, le noyau et le menu se refont"
recup() { env GRENOS_ESSAI=1 sh "$RECUP" "$@"; }
# Le coffre se referme quoi qu'il arrive : ouvert, le disque ne se rendrait plus.
P3="${BOUCLE}p3"
recup lister | tee "$OUT/recup-liste.txt"
grep -F "\"dev\":\"$P3\"" "$OUT/recup-liste.txt" | grep -q '"chiffre":true' || faute "GrenRecovery ne montre pas le disque chiffre"
if echo "une autre phrase" | recup deverrouiller "$P3"; then faute "GrenRecovery a ouvert avec une phrase fausse"; fi
echo "$GROUPES" | recup deverrouiller "$P3" || faute "la cle de secours, par groupes, n ouvre pas"
COFFRE=$(recup lister | sed -n 's/.*"dev":"\(\/dev\/mapper\/[a-z0-9-]*\)".*/\1/p' | head -n 1)
[ "$COFFRE" = /dev/mapper/grenos-racine ] || faute "le disque ouvert porte le nom « $COFFRE » : son menu serait faux"
recup lister | grep -F "$COFFRE" | grep -q '"comptes":\["lea"\]' || faute "GrenRecovery ne lit pas le disque ouvert"
AVANT=$(blkid -s UUID -o value "${BOUCLE}p2")
recup noyau "$COFFRE" > "$OUT/recup-noyau.txt" 2>&1 || { cat "$OUT/recup-noyau.txt"; faute "GrenRecovery n a pas refait le noyau"; }
recup verrouiller "$COFFRE" || faute "GrenRecovery ne referme pas le disque"
[ ! -e /dev/mapper/grenos-racine ] || faute "le disque est reste ouvert"
echo "$SECOURS" | recup deverrouiller "$P3" || faute "la cle de secours, d un bloc, n ouvre pas"
mount -o ro "$COFFRE" "$VU"
[ -z "$(ls "$VU/boot")" ] || faute "GrenRecovery a ecrit le noyau sous /boot, pas sur sa partition"
RACINE_UUID=$(blkid -p -s UUID -o value "$COFFRE")
umount "$VU"
recup verrouiller "$COFFRE" > /dev/null
mount -o ro "${BOUCLE}p2" "$VU"
[ "$(find "$VU/grub/grub.cfg" -mmin -10 | wc -l)" = 1 ] || faute "le menu n a pas ete refait"
# GRUB nomme la racine par son coffre, ou par l'identifiant du systeme de
# fichiers qu'il contient : les deux demarrent. Un nom de CETTE machine, non.
# Seulement la partie de grenOS (10_linux) : plus bas, os-prober ajoute les
# autres systemes de la machine, ici celui du serveur d'essai.
MENU=$(sed -n '/BEGIN .*10_linux/,/END .*10_linux/p' "$VU/grub/grub.cfg" | grep -E '^[[:space:]]*linux[[:space:]]' || true)
[ -n "$MENU" ] || faute "le menu refait n a aucun noyau"
if echo "$MENU" | grep -vqE "root=(/dev/mapper/grenos-racine|UUID=$RACINE_UUID)( |$)"; then
    echo "$MENU"; faute "le menu ne designe plus le bon disque (attendu : $RACINE_UUID)"
fi
umount "$VU"
echo "GrenRecovery : ouvert avec la cle de secours, noyau et menu refaits, referme ($AVANT)"
losetup -d "$BOUCLE"; BOUCLE=""
rm -f "$OUT/fs.sq"

etape "demarrer, comme un PC : Secure Boot"
cp /usr/share/OVMF/OVMF_VARS_4M.ms.fd "$OUT/vars.fd"
: > "$SERIE"
accel=()
if [ -r /dev/kvm ] && [ -w /dev/kvm ]; then accel=(-enable-kvm -cpu host); fi
demarrer() {
: > "$SERIE"
qemu-system-x86_64 "${accel[@]}" -machine q35,smm=on -global driver=cfi.pflash01,property=secure,value=on -m 4096 -smp 4 \
    -drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.secboot.fd \
    -drive if=pflash,format=raw,file="$OUT/vars.fd" -drive if=none,id=ssd,format=raw,file="$DISQUE" -device ide-hd,drive=ssd,bus=ide.0 \
    -nic none -vga std -display none -serial file:"$SERIE" -monitor unix:"$MON",server,nowait &
QEMU=$!
sleep 45
}
demarrer
photo 1-demande
[ "$(combien 'premier : ecran')" -eq 0 ] || faute "le disque s est ouvert sans la phrase"

# Une phrase fausse d'abord : les mêmes touches, une de moins.
for t in q w e r t y u i o; do touche "$t"; done; touche ret 12
photo 2-fausse
[ "$(combien 'premier : ecran')" -eq 0 ] || faute "une phrase fausse a ouvert le disque"

ouvert=non
for essai in 1 2; do
    for t in $TOUCHES; do touche "$t"; done; touche ret 3
    photo "3-bonne-$essai"
    if attendre 'premier : ecran bienvenue' 100; then ouvert=oui; break; fi
done
photo 4-ouvert
[ "$ouvert" = oui ] || faute "la bonne phrase, tapee sur un clavier AZERTY, n ouvre pas le disque"
echo "la phrase tapee en AZERTY ouvre le disque ; une fausse, non"

etape "jusqu au bureau"
for _ in $(seq 1 45); do
    touche ret 3
    [ "$(combien 'nom choisi, la machine est a')" -gt 0 ] && break
done
attendre 'session de bureau ouverte' 180 || { photo 5-bloque; faute "le bureau ne s ouvre pas"; }
sleep 15
photo 5-bureau
python3 "$ECRAN" send "$MON" "system_powerdown" > /dev/null 2>&1 || true
for _ in $(seq 1 40); do kill -0 "$QEMU" 2>/dev/null || break; sleep 2; done
kill "$QEMU" 2>/dev/null || true
wait "$QEMU" 2>/dev/null || true

etape "la phrase oubliee : la cle de secours demarre le PC"
SERIE="$OUT/serie-2.log"
demarrer
# Trois phrases fausses d'abord : apres trois, Debian laissait devant une ligne
# de commande en anglais.
for _ in 1 2 3; do touche r; touche ret 12; done
photo 6-trois-fausses
ouvert=non
for essai in 1 2 3; do
    for t in $(echo "$SECOURS" | sed 's/./& /g'); do touche "$t" 0.3; done
    touche ret 3
    photo "7-secours-tapee-$essai"
    if attendre 'session de bureau ouverte' 110; then ouvert=oui; break; fi
done
[ "$ouvert" = oui ] || { photo 7-bloque; faute "la cle de secours n ouvre pas le PC au demarrage"; }
photo 7-secours
python3 "$ECRAN" send "$MON" "system_powerdown" > /dev/null 2>&1 || true
for _ in $(seq 1 40); do kill -0 "$QEMU" 2>/dev/null || break; sleep 2; done
echo "CHIFFREMENT : installe, phrase demandee en AZERTY, bureau ouvert, Secure Boot ; repare par GrenRecovery ; rouvert par la cle de secours" | tee -a "$OUT/verdict.txt"
