#!/bin/sh
# Ce que cryptsetup reçoit de grenos-phrase (1er janvier 2027) : la phrase tapée,
# à l'octet près. Un signe de trop, et le bon disque refuserait la bonne phrase.
set -u
P="$(cd "$(dirname "$0")/.." && pwd)/config/includes.chroot/usr/lib/grenos/grenos-phrase"
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
FAUTES=0
juste() { if [ "$2" = "$3" ]; then echo "  [ok] $1"; else echo "  [FAUTE] $1 : attendu « $2 », obtenu « $3 »"; FAUTES=$((FAUTES + 1)); fi; }
printf '#!/bin/sh\nprintf "%%s" "$1" > "%s/question"\nprintf "%%s" "une phrase : é à "\n' "$T" > "$T/askpass"
printf '#!/bin/sh\necho "$*" >> "%s/plymouth-dit"\necho "du bruit sur la sortie"\n' "$T" > "$T/plymouth"
chmod +x "$T/askpass" "$T/plymouth"; export GRENOS_ASKPASS="$T/askpass" GRENOS_PLYMOUTH="$T/plymouth"
empreinte() { printf 'une phrase : é à ' | sha256sum; }
juste "la phrase passe telle quelle" "$(empreinte)" "$(CRYPTTAB_TRIED=0 sh "$P" none | sha256sum)"
juste "la première question" "Tape la phrase de ton disque pour démarrer grenOS :" "$(cat "$T/question")"
juste "rien à effacer la première fois" "" "$(cat "$T/plymouth-dit" 2>/dev/null)"
juste "après une erreur : pareil, rien de plus sur la sortie" "$(empreinte)" "$(CRYPTTAB_TRIED=1 sh "$P" none | sha256sum)"
juste "et la question dit quoi faire" "Ce n'est pas la bonne phrase. Réessaie, ou tape ta clé de secours :" "$(cat "$T/question")"
juste "le message en anglais s'efface" "message --text= " "$(cat "$T/plymouth-dit")"
juste "sans compteur, elle demande quand même" "$(empreinte)" "$(env -u CRYPTTAB_TRIED sh "$P" none | sha256sum)"
juste "un compteur illisible non plus ne l'arrête pas" "$(empreinte)" "$(CRYPTTAB_TRIED=x sh "$P" none | sha256sum)"
juste "sans plymouth non plus" "$(empreinte)" "$(GRENOS_PLYMOUTH=/rien CRYPTTAB_TRIED=2 sh "$P" none | sha256sum)"
printf '#!/bin/sh\nexit 1\n' > "$T/askpass"
CRYPTTAB_TRIED=0 sh "$P" none >/dev/null; juste "un refus d'askpass se voit" 1 "$?"
echo "$FAUTES faute(s)"; [ "$FAUTES" = 0 ]
