#!/bin/sh
# Un vieux grenOS passe de Supabase à GitHub (1er janvier 2027) : de vraies clés,
# un faux disque, un faux dépôt dans un dossier. Rien de cette machine n'est lu
# ni changé. Avec « --en-ligne » : aussi la vraie clé publiée, sans rien poser.
set -u
SCRIPT="$(cd "$(dirname "$0")/../.." && pwd)/scripts/passer-a-github.sh"
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
FAUTES=0; CAS=0
juste() { CAS=$((CAS + 1)); if [ "$2" = "$3" ]; then echo "  [ok] $1"; else echo "  [FAUTE] $1 : attendu « $2 », obtenu « $3 »"; FAUTES=$((FAUTES + 1)); fi; }
cle() {
    mkdir -m 700 "$T/$1"
    GNUPGHOME="$T/$1" gpg --batch --quiet --passphrase '' --quick-gen-key "$1 <$1@grenos.invalid>" ed25519 sign 1d 2>/dev/null
    GNUPGHOME="$T/$1" gpg --batch --export > "$T/$1.gpg"
}
cle bonne; cle voleur
BONNE=$(GNUPGHOME="$T/bonne" gpg --batch --list-keys --with-colons 2>/dev/null | awk -F: '$1 == "fpr" { print $10; exit }')
M="$T/machine"; SOURCE="$M/etc/apt/sources.list.d/grenos.list"; POSEE="$M/usr/share/keyrings/grenos-apt.gpg"
VIEILLE="deb [signed-by=/usr/share/keyrings/grenos-apt.gpg] https://exemple.supabase.co/storage/v1/object/public/apt stable main"
NEUVE="deb [signed-by=/usr/share/keyrings/grenos-apt.gpg] https://github.com/Grenofar/grenOS/releases/download/depot-apt ./"
mkdir -p "$T/depot" "$M/etc/apt/sources.list.d" "$M/usr/share/keyrings"
export GRENOS_RACINE="$M" GRENOS_DEPOT="file://$T/depot" GRENOS_EMPREINTE="$BONNE" GRENOS_SANS_APT=1
vieux() { echo "$VIEILLE" > "$SOURCE"; echo ancienne > "$POSEE"; }
etat() { echo "$(cat "$SOURCE") | $(sha256sum < "$POSEE")"; }
passer() { sh "$SCRIPT" > "$T/dit" 2>&1; echo $?; }

vieux; cp "$T/bonne.gpg" "$T/depot/grenos-apt.gpg"
juste "un vieux PC passe" 0 "$(passer)"
juste "il lit GitHub" "$NEUVE" "$(cat "$SOURCE")"
juste "avec la bonne clé" "$(sha256sum < "$T/bonne.gpg")" "$(sha256sum < "$POSEE")"
juste "que tous peuvent lire (apt n'est pas root)" "644 644" "$(stat -c %a "$POSEE" | tr '\n' ' ')$(stat -c %a "$SOURCE")"
juste "l'ancienne adresse est gardée à côté" "$VIEILLE" "$(cat "$SOURCE.avant-github")"
AVANT=$(etat); juste "relancé, il ne fait rien de plus" "0 $AVANT" "$(passer) $(etat)"
for mauvais in voleur melange vide; do
    vieux; AVANT=$(etat)
    case "$mauvais" in voleur) cp "$T/voleur.gpg" "$T/depot/grenos-apt.gpg" ;; melange) cat "$T/bonne.gpg" "$T/voleur.gpg" > "$T/depot/grenos-apt.gpg" ;; vide) : > "$T/depot/grenos-apt.gpg" ;; esac
    juste "clé $mauvais : refusée, rien ne change" "1 $AVANT" "$(passer) $(etat)"
done
rm "$T/depot/grenos-apt.gpg"; vieux; AVANT=$(etat)
juste "sans Internet, rien ne change" "1 $AVANT" "$(passer) $(etat)"
echo "deb https://miroir.exemple.fr/grenos ./" > "$SOURCE"; AVANT=$(etat)
juste "une adresse choisie par la personne reste" "0 $AVANT" "$(passer) $(etat)"
rm "$SOURCE"; juste "pas un grenOS : il le dit" 1 "$(passer)"
if [ "${1:-}" = --en-ligne ]; then
    unset GRENOS_DEPOT GRENOS_EMPREINTE; vieux
    juste "la clé publiée aujourd'hui est bien celle que le script attend" 0 "$(passer)"
fi
echo "$CAS cas, $FAUTES faute(s)"; [ "$FAUTES" = 0 ]
