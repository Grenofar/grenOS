#!/bin/sh
# Construit l'image grenOS. À lancer en root dans un conteneur Debian trixie
# privilégié (live-build monte des systèmes de fichiers) :
#
#   docker run --privileged -v "$PWD:/work" -w /work debian:trixie \
#       sh -c "apt-get update && apt-get install -y sudo && linux/build.sh"
#
# Résultat : linux/grenos-amd64.hybrid.iso

set -eu

cd "$(dirname "$0")"
export LC_ALL=C LANG=C DEBIAN_FRONTEND=noninteractive

echo "--- outils ---"
apt-get update -qq
apt-get install -y -qq --no-install-recommends \
    live-build debootstrap xorriso squashfs-tools isolinux syslinux-common \
    grub-efi-amd64-bin grub-pc-bin mtools dosfstools ca-certificates \
    python3 python3-numpy imagemagick fonts-noto-core >/dev/null

echo "--- catalogue du magasin ---"
mkdir -p config/includes.chroot/usr/share/grenos
# GrenPlace demande son catalogue à notre backend ; cette copie n'est là que
# pour le premier lancement et pour les machines sans réseau.
cp data/catalogue.json config/includes.chroot/usr/share/grenos/catalogue.json
python3 -c "import json,sys; d=json.load(open('data/catalogue.json')); print(len(d['applications']), 'applications')"

echo "--- nos icones ---"
# GrenPlace et l'explorateur portaient l'icone generique d'un theme : on leur
# en dessine une, aux couleurs du systeme.
# Nos icones, dans TOUTES les tailles que le theme sait chercher.
#
# Elles n'existaient qu'en 256x256. GTK cherche alors un 24x24, ne trouve que
# le 256, et le rend **tel quel** : dans la barre, le logo grenOS, le
# haut-parleur et l'icone du reseau faisaient quarante-huit pixels au lieu de
# vingt-quatre, et passaient sous le bas de l'ecran. Vu sur la capture de la
# construction en 720p, agrandie quatre fois — la ligne serie ne pouvait pas
# le dire.
#
# On dessine chaque taille plutot que de laisser GTK reduire la grande : nos
# icones sont calculees, pas photographiees, et un trait de deux pixels reste
# net quand il est calcule pour deux pixels.
for taille in 16 22 24 32 48 64 128 256; do
    dossier="config/includes.chroot/usr/share/icons/hicolor/${taille}x${taille}/apps"
    mkdir -p "$dossier"
    python3 tools/icones.py "$dossier" "$taille" > /dev/null
done
echo "grenos: icones dessinees en 16 22 24 32 48 64 128 256"

# Le logo de l'installateur. Son `branding.desc` nomme `logo.png` TROIS fois —
# productLogo, productIcon, productWelcome — et le fichier n'a jamais existe.
# D'ou la bavure grise de 9x4 px dans la barre de titre, mesuree le 28 septembre
# sur la seule fenetre qu'un nouveau venu ne peut pas eviter, et la seule sans
# notre marque. Meme famille que la regle polkit nommant une action inexistante.
cp config/includes.chroot/usr/share/icons/hicolor/256x256/apps/grenos.png \
   config/includes.chroot/usr/share/calamares/branding/grenos/logo.png
echo "grenos: logo de l installateur pose depuis notre marque"

# Les boutons des barres de titre. Le themerc reglait la couleur de chacun dans
# ses six etats et ne livrait AUCUN dessin : openbox retombait alors sur ses
# bitmaps internes de 6x6, ou la croix de Fermer n'est plus une croix mais un
# carre plein a quatre encoches. Mesure sur la capture du 28 septembre, sur le
# glyphe le plus repete de tout le systeme.
python3 tools/boutons-fenetre.py \
    config/includes.chroot/usr/share/themes/grenOS/openbox-3

echo "--- fonds d'écran et logo ---"
python3 tools/wallpaper.py config/includes.chroot/usr/share/grenos 2560 1440
# Un son d'essai CONTINU, de 0,8 s. Il sert deux fois : c'est le petit bip qui
# confirme que le son marche a l'ouverture de session, et c'est le signal sur
# lequel la machine d'integration compte les trous. Un fichier sans silence
# interne est la seule facon de distinguer un vrai hoquet d'une respiration :
# `Front_Center.wav`, la voix d'alsa-utils qu'on jouait avant, contient 6
# silences naturels dont un de 345 ms, et le detecteur les comptait comme des
# pannes.
python3 tools/son-essai.py config/includes.chroot/usr/share/grenos 0.8
# Le logo : le nom, dans la police du système, sur fond transparent. Il sert à
# l'écran de démarrage et à l'accueil.
# Sans date dans le PNG : ImageMagick y écrit l'heure de création, et deux
# constructions donneraient deux logos différents à l'octet près (K3).
convert -size 900x260 xc:none -define png:exclude-chunks=date,time \
    -font /usr/share/fonts/truetype/noto/NotoSans-Bold.ttf -pointsize 150 \
    -fill '#e6ebf5' -gravity center -annotate +0+0 'grenOS' \
    PNG32:config/includes.chroot/usr/share/grenos/logo.png

# Le dépôt de mises à jour de grenOS — sur GitHub depuis le 2 décembre : il
# vivait dans un bucket Supabase, que 545 vieux paquets ont fait bloquer
# (HTTP 402). Un dépôt « plat » dans la pré-version `depot-apt`, d'où le
# « ./ ». La source va dans config/archives avec
# le suffixe .binary : live-build ne l'ajoute qu'à l'image produite, et jamais
# aux dépôts qu'il consulte pour construire — sinon l'apt de la construction
# s'arrête sur un dépôt qui n'existe pas encore.
rm -f config/archives/grenos.list.binary config/archives/grenos.key.binary
if [ -f grenos-apt.gpg ] && [ -f grenos-apt.asc ]; then
    mkdir -p config/archives
    install -D -m 0644 grenos-apt.gpg \
        config/includes.chroot/usr/share/keyrings/grenos-apt.gpg
    cp grenos-apt.asc config/archives/grenos.key.binary
    cat > config/archives/grenos.list.binary <<'EOF'
deb [signed-by=/usr/share/keyrings/grenos-apt.gpg] https://github.com/Grenofar/grenOS/releases/download/depot-apt ./
EOF
    echo "depot grenOS ajoute a l'image"
else
    echo "pas de cle de depot : l'image n'aura que les depots Debian"
fi

echo "--- reproductibilite (K3) ---"
# Une seule date pour tout ce que la construction écrit : celle du commit,
# donnée par la CI. live-build, mksquashfs, xorriso, dpkg et initramfs-tools
# la lisent (SOURCE_DATE_EPOCH) au lieu de l'heure de la construction.
if [ -n "${SOURCE_DATE_EPOCH:-}" ]; then
    export SOURCE_DATE_EPOCH
    # Les hooks tournent DANS le chroot, où l'environnement de la construction
    # n'arrive pas forcément : on leur donne la date par un fichier.
    mkdir -p config/includes.chroot/etc/grenos
    printf '%s\n' "$SOURCE_DATE_EPOCH" > config/includes.chroot/etc/grenos/date-construction
    echo "grenos: date de construction figee a $SOURCE_DATE_EPOCH"
fi
if [ "${REPRODUCTIBLE:-0}" = 1 ]; then
    GRENOS_INSTANTANE=$(tr -d ' \n' < debian-instantane)
    export GRENOS_INSTANTANE
    echo "grenos: Debian fige au $GRENOS_INSTANTANE (snapshot.debian.org)"
fi

echo "--- configuration ---"
lb clean --purge >/dev/null 2>&1 || true
lb config

echo "--- construction ---"
# `lb build 2>&1 | tail -n 60` : deux fautes dans une seule ligne.
#
# 1. Le statut d'un tube est celui de `tail`, qui reussit toujours. live-build
#    pouvait echouer sans que `set -e` ne s'en apercoive.
# 2. Soixante lignes ne gardent que la fin. Or le hook parle au milieu de
#    l'etape chroot : AUCUNE de ses lignes n'arrivait jusqu'au journal de la
#    CI. Je croyais que mes controles de construction protegeaient quelque
#    chose ; je ne pouvais meme pas savoir s'ils avaient tourne.
#
# Le journal complet part dans un fichier, et on en ressort nos propres lignes.
JOURNAL=lb-build.log
if ! lb build > "$JOURNAL" 2>&1; then
    echo "--- ce que grenOS a verifie avant d'echouer ---"
    grep -a "grenos:" "$JOURNAL" || echo "(aucune ligne grenos: : le hook n'a pas parle)"
    echo "--- les 120 dernieres lignes de live-build ---"
    tail -n 120 "$JOURNAL"
    echo "live-build a echoue" >&2
    exit 1
fi
echo "--- ce que grenOS a verifie pendant la construction ---"
grep -a "grenos:" "$JOURNAL" || echo "(aucune ligne grenos: : le hook n'a pas parle)"
echo "--- les 40 dernieres lignes de live-build ---"
tail -n 40 "$JOURNAL"

ls -la *.iso
echo "--- taille ---"
du -h ./*.iso
