#!/bin/sh
# Le pare-feu et le clavier des Réglages (26 décembre) : les vrais programmes,
# avec un faux ufw et des fichiers à eux. Rien de la machine n'est touché.
#   sh linux/tools/essai-parefeu-clavier.sh
set -u
L="$(cd "$(dirname "$0")/.." && pwd)/config/includes.chroot/usr/lib/grenos"
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
FAUTES=0
juste() { # nom, attendu, obtenu
    if [ "$2" = "$3" ]; then echo "  [ok] $1"; else
        echo "  [FAUTE] $1 : attendu « $2 », obtenu « $3 »"; FAUTES=$((FAUTES + 1)); fi
}
mkdir -p "$T/bin" "$T/xkb"
export T GRENOS_ESSAI=1 GRENOS_PATH="$T/bin:/usr/bin:/bin" GRENOS_UFW_CONF="$T/ufw.conf"
# Le faux ufw note tout, et refuse ce que $REFUS nomme.
cat > "$T/bin/ufw" <<'FAUX'
#!/bin/sh
echo "$*" >> "$T/ufw.log"
case "$*" in *"${REFUS:-jamais}"*) exit 1 ;; esac
case "$*" in "--force enable") echo ENABLED=yes > "$T/ufw.conf" ;; disable) echo ENABLED=no > "$T/ufw.conf" ;; esac
exit 0
FAUX
# $ACTIFS : les unités qui tournent sur ce faux PC.
printf '#!/bin/sh\n[ "$1" = is-active ] || exit 0\nfor u in ${ACTIFS:-}; do [ "$3" = "$u" ] && exit 0; done\nexit 3\n' > "$T/bin/systemctl"
printf '#!/bin/sh\nexit 0\n' > "$T/bin/udevadm"
chmod +x "$T"/bin/*
feu() { : > "$T/ufw.log"; sh "$L/grenos-parefeu" "$@" 2>&1; }

echo ENABLED=no > "$T/ufw.conf"
juste "eteint au depart" inactif "$(feu etat)"
juste "s allume" "Le pare-feu est allumé." "$(feu activer)"
juste "et se dit allume" actif "$(sh "$L/grenos-parefeu" etat)"
juste "rien n est ouvert a tout le monde" 0 "$(grep '^allow' "$T/ufw.log" | grep -vc '^allow from [0-9f]')"
juste "GrenLink reste joignable de la maison" 1 "$(grep -c 'allow from 192.168.0.0/16 to any port 53317 proto tcp' "$T/ufw.log")"
juste "les regles avant l allumage" "--force enable" "$(tail -n 1 "$T/ufw.log")"
juste "pas de SSH ouvert pour rien" 0 "$(grep -c 'port 22 ' "$T/ufw.log")"
juste "s eteint" "Le pare-feu est éteint. inactif" "$(feu desactiver) $(sh "$L/grenos-parefeu" etat)"
ACTIFS=ssh.service; export ACTIFS
feu activer >/dev/null
juste "SSH qui tourne garde sa porte" 1 "$(grep -c 'allow from 192.168.0.0/16 to any port 22 proto tcp' "$T/ufw.log")"
feu desactiver >/dev/null
ACTIFS=grenos-ssh.socket
juste "un serveur GrenServeurs n est pas coupe" "1 inactif 0" "$(feu activer >/dev/null; echo $?) $(sh "$L/grenos-parefeu" etat) $(grep -c enable "$T/ufw.log")"
ACTIFS=
REFUS="port 1714:1764"; export REFUS
juste "une regle refusee : on n allume pas" "1 inactif" "$(feu activer >/dev/null; echo $?) $(sh "$L/grenos-parefeu" etat)"
REFUS=jamais

export GRENOS_CLAVIER="$T/keyboard" GRENOS_IDENTITE="$T/identite" GRENOS_XKB="$T/xkb" PATH="$T/bin:$PATH"
printf 'xkb_symbols "basic" {};\n' > "$T/xkb/fr"; printf 'xkb_symbols "basic" {};\nxkb_symbols "fr" {};\n' > "$T/xkb/ch"
printf '# note\nXKBMODEL="pc104"\nXKBLAYOUT="fr"\nXKBVARIANT=""\nXKBOPTIONS="compose:menu"\n' > "$T/keyboard"
printf 'login=lea\nclavier=fr\nvariante=\n' > "$T/identite"
clavier() { sh "$L/grenos-clavier" "$@" >/dev/null 2>&1; echo $?; }
juste "le clavier suisse" 0 "$(clavier ch fr)"
juste "le reste du fichier ne bouge pas" '# note XKBMODEL="pc104" XKBOPTIONS="compose:menu" XKBLAYOUT="ch" XKBVARIANT="fr"' "$(tr '\n' ' ' < "$T/keyboard" | sed 's/ $//')"
juste "l identite suit" "login=lea clavier=ch variante=fr" "$(tr '\n' ' ' < "$T/identite" | sed 's/ $//')"
AVANT=$(cat "$T/keyboard")
juste "refuses : inconnu, variante inconnue, chemin, commande" "2 2 2 2 2" "$(clavier zz) $(clavier fr nulle) $(clavier ../fr) $(clavier 'fr";x' ) $(clavier '')"
juste "et rien n a change" "$AVANT" "$(cat "$T/keyboard")"
rm "$T/keyboard"
juste "sans fichier, il en fait un complet" '0 XKBLAYOUT="fr" XKBVARIANT="" XKBMODEL="pc105"' "$(clavier fr) $(tr '\n' ' ' < "$T/keyboard" | sed 's/ $//')"
[ "$FAUTES" = 0 ] && echo "pare-feu et clavier : tout est juste" || { echo "$FAUTES faute(s)"; exit 1; }
