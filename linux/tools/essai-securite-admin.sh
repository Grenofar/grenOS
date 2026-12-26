#!/bin/sh
# Ce qui tourne en administrateur ne se laisse pas détourner (26 décembre) :
# les clés de sécurité, le paquet de la Console, GrenRecovery et la file des
# travaux. Les vrais programmes, avec de faux outils et des fichiers à eux.
# Rien de la machine n'est touché.
#   sh linux/tools/essai-securite-admin.sh
set -u
RACINE="$(cd "$(dirname "$0")/.." && pwd)"
L="$RACINE/config/includes.chroot/usr/lib/grenos"
P="$RACINE/config/includes.chroot/usr/share"
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
FAUTES=0; CAS=0
juste() { # nom, attendu, obtenu
    CAS=$((CAS + 1))
    if [ "$2" = "$3" ]; then echo "  [ok] $1"; else
        echo "  [FAUTE] $1 : attendu « $2 », obtenu « $3 »"; FAUTES=$((FAUTES + 1)); fi
}
mkdir -p "$T/bin"
export T GRENOS_ESSAI=1 GRENOS_PATH="$T/bin:/usr/bin:/bin" GRENOS_CLES="$T/etc/cles-securite"

echo "Les cles de securite"
cat > "$T/bin/getent" <<'FAUX'
#!/bin/sh
case "$2" in
    lea) echo "lea:x:1000:1000::/home/lea:/bin/bash" ;; tom) echo "tom:x:1001:1001::/home/tom:/bin/bash" ;;
    lightdm) echo "lightdm:x:104:110::/var/lib/lightdm:/bin/false" ;; *) exit 2 ;;
esac
FAUX
cat > "$T/bin/systemctl" <<'FAUX'
#!/bin/sh
echo "systemctl $*" >> "$T/journal"
case "$1" in is-active) [ -z "${SANS_RELAIS:-}" ] ;; stop) [ -z "${RELAIS_TETU:-}" ] ;; *) true ;; esac
FAUX
# Ce que rend une clé touchée : $RENDU, ou une vraie forme.
cat > "$T/bin/pamu2fcfg" <<'FAUX'
#!/bin/sh
echo "pamu2fcfg $*" >> "$T/journal"
[ -n "${PAS_DE_CLE:-}" ] && exit 1
printf '%b' "${RENDU:-$2:Kh+/=${N:-1},Pk==,es256,+presence}"
FAUX
printf '#!/bin/sh\nexit 0\n' > "$T/bin/udevadm"
chmod +x "$T"/bin/*
cle() { : > "$T/journal"; sh "$L/grenos-cle-securite" "$@" 2>&1; }

juste "aucune cle au depart" 0 "$(cle etat lea)"
cle ajouter lea >/dev/null
juste "une cle s enregistre" "lea:Kh+/=1,Pk==,es256,+presence" "$(cat "$GRENOS_CLES")"
juste "la cle virtuelle est debranchee AVANT, et revient apres" "systemctl stop grenos-cles-acces.service|pamu2fcfg -u lea|systemctl start --no-block grenos-cles-acces.service|" \
    "$(grep -v is-active "$T/journal" | tr '\n' '|')"
juste "la liste se lit, mais root seul l ecrit" 644 "$(stat -c %a "$GRENOS_CLES")"
N=2 cle ajouter tom >/dev/null; N=3 cle ajouter lea >/dev/null
juste "chacun les siennes" "2 1" "$(cle etat lea) $(cle etat tom)"
juste "sur une seule ligne par compte" 2 "$(grep -c . "$GRENOS_CLES")"
AVANT=$(cat "$GRENOS_CLES")
for mauvais in 'lea:K,P,es256,+presence\ntom:PIRATE,P,es256,+presence' 'lea:K,P,es256:PIRATE,P,es256' 'tom:K,P,es256,+presence' 'lea:' 'lea:K' 'lea:K P,x,y'; do
    RENDU=$mauvais cle ajouter lea >/dev/null
done
juste "une reponse bizarre n ecrit rien" "$AVANT" "$(cat "$GRENOS_CLES")"
juste "pas de cle touchee : dit, et rien ne change" "1 $AVANT" "$(PAS_DE_CLE=1 cle ajouter lea >/dev/null; echo $?) $(cat "$GRENOS_CLES")"
juste "et la cle virtuelle revient quand meme" 1 "$(grep -c 'systemctl start' "$T/journal")"
juste "la cle virtuelle ne se debranche pas : on n enregistre pas" "1 0" "$(RELAIS_TETU=1 cle ajouter lea >/dev/null; echo $?) $(grep -c pamu2fcfg "$T/journal")"
juste "refuses : root, un service, un inconnu, une option, un chemin" "1 1 1 1 1" \
    "$(for c in root lightdm zoe -u ../x; do cle ajouter "$c" >/dev/null; printf '%s ' $?; done | sed 's/ $//')"
cle retirer lea >/dev/null
juste "les siennes partent, celles des autres restent" "0 1" "$(cle etat lea) $(cle etat tom)"
if [ "$(id -u)" -ne 0 ]; then
    juste "sans administrateur : refuse" "1 $(cat "$GRENOS_CLES")" "$(GRENOS_ESSAI='' cle ajouter lea >/dev/null; echo $?) $(cat "$GRENOS_CLES")"
fi

echo "La liste n est plus dans le dossier de la personne"
juste "les deux lignes du profil PAM" 2 "$(grep -c 'pam_u2f.so authfile=/etc/grenos/cles-securite nouserok' "$P/pam-configs/grenos-cle-securite")"
juste "et aucune sans authfile" 0 "$(grep pam_u2f "$P/pam-configs/grenos-cle-securite" | grep -vc authfile=)"
juste "le mot de passe a chaque fois (pas de keep)" "auth_admin" "$(sed -n 's/.*<allow_active>\(.*\)<.*/\1/p' "$P/polkit-1/actions/fr.grenos.cle-securite.policy")"
# Le morceau d'appliquer-systeme qui corrige une machine déjà installée.
sed -n '/^COMMUN=/,/^fi$/p' "$L/appliquer-systeme" > "$T/corriger"
printf '%s\n' '# pam_u2f.so : commentaire' \
    'auth	[success=2 default=ignore]	pam_u2f.so nouserok cue [cue_prompt=Touche ta cle de securite (ou tape ton mot de passe)]' \
    'auth	[success=1 default=ignore]	pam_unix.so nullok try_first_pass' \
    'auth	required	pam_u2f.so cue' > "$T/common-auth"
GRENOS_PAM_COMMUN="$T/common-auth" sh -u "$T/corriger" >/dev/null
juste "l ancienne ligne est corrigee" 1 "$(grep -c '^auth.*pam_u2f.so authfile=/etc/grenos/cles-securite nouserok cue \[cue_prompt=Touche' "$T/common-auth")"
juste "un reglage a soi n est pas touche (il enfermerait dehors)" 1 "$(grep -c '^auth	required	pam_u2f.so cue$' "$T/common-auth")"
UNE=$(cat "$T/common-auth"); GRENOS_PAM_COMMUN="$T/common-auth" sh -u "$T/corriger" >/dev/null
juste "une seconde fois ne change rien" "$UNE" "$(cat "$T/common-auth")"

echo "Le paquet de la Console"
mkdir -p "$T/pkg/DEBIAN" "$T/web"
paquet() { # nom
    printf 'Package: %s\nVersion: 0.7.0\nArchitecture: amd64\nMaintainer: essai <essai@localhost>\nDescription: essai\n' "$1" > "$T/pkg/DEBIAN/control"
    dpkg-deb --build --root-owner-group -Zgzip "$T/pkg" "$T/web/grenos-console_0.7.0_amd64.deb" >/dev/null
    ( cd "$T/web" && sha256sum grenos-console_0.7.0_amd64.deb > SHA256SUMS )
}
# Le faux curl sert $T/web, et note ce qu'on lui demande.
cat > "$T/bin/curl" <<'FAUX'
#!/bin/sh
echo "curl $*" >> "$T/journal"
o=; for a; do [ "$avant" = -o ] && o=$a; avant=$a; done
case "$a" in
    *api.github.com*) printf '[{"tag_name": "linux-1"},{"tag_name": "%s"},{"tag_name": "console-v0.6.0"}]' "${ETIQUETTE:-console-v0.7.0}" ;;
    *) cp "$T/web/${a##*/}" "$o" ;;
esac
FAUX
cat > "$T/bin/apt-get" <<'FAUX'
#!/bin/sh
for a; do :; done
echo "apt-get $a $(stat -c %a "$(dirname "$a")") $(dpkg-deb -f "$a" Package)" >> "$T/journal"
FAUX
chmod +x "$T/bin/curl" "$T/bin/apt-get"
console() { : > "$T/journal"; sh "$L/grenos-mode-jeu-paquet" "$@" 2>/dev/null | tail -n 1; }
paquet grenos-console
juste "la derniere version s installe" "@fin ok grenOS Console 0.7.0 est installée." "$(console installer)"
juste "depuis un dossier que root seul ecrit" 1 "$(grep -c '^apt-get /var/tmp/grenos-console-[A-Za-z0-9]*/grenos-console_0.7.0_amd64.deb 755 grenos-console$' "$T/journal")"
juste "https seulement" 0 "$(grep '^curl' "$T/journal" | grep -vc -- '--proto =https')"
juste "rien ne reste" 0 "$(sed -n 's/^apt-get \([^ ]*\)\/[^/]* .*/\1/p' "$T/journal" | while read -r d; do [ -e "$d" ] && echo reste; done | grep -c reste)"
juste "aucun fichier ne se donne" "0" "$(console installer /tmp/x.deb >/dev/null; console /tmp/x.deb >/dev/null; grep -c . "$T/journal")"
echo "x  grenos-console_0.7.0_amd64.deb" > "$T/web/SHA256SUMS"
juste "une somme fausse : rien" "echec 0" "$(console installer | cut -d' ' -f2) $(grep -c '^apt-get' "$T/journal")"
paquet autre-chose
juste "un autre paquet sous ce nom : rien" "echec 0" "$(console installer | cut -d' ' -f2) $(grep -c '^apt-get' "$T/journal")"
juste "une etiquette piegee est ignoree" 0 "$(ETIQUETTE='console-v1.0.0/../../x' console installer >/dev/null; grep -c 'console-v1' "$T/journal")"

echo "Tout mettre a jour, depuis la Console"
paquet grenos-console
printf '#!/bin/sh\nexec sh "%s/grenos-mode-jeu-paquet" "$@"\n' "$L" > "$T/bin/paquet"
printf '#!/bin/sh\necho "@fin ok Le système est à jour."\n' > "$T/bin/preparer"; chmod +x "$T/bin/paquet" "$T/bin/preparer"
tout() { GRENOS_CONSOLE_PAQUET=${ICI:-$T/bin/paquet} GRENOS_PREPARER="$T/bin/preparer" sh "$RACINE/console/systeme/maj-tout" "$@" 2>/dev/null | grep -E '^@(console|fin)' | tr '\n' '|'; }
juste "la Console, puis grenOS" "@console ok|@fin ok Le système est à jour.|" "$(tout console)"
juste "grenOS seul" "@fin ok Le système est à jour.|" "$(tout)"
juste "un paquet donne par la session est ignore" "@fin ok Le système est à jour.|" "$(tout /tmp/x.deb 0123)"
juste "un grenOS d avant : grenOS d abord" "@console echec|@fin ok Le système est à jour.|" "$(ICI=/nulle/part tout console)"

echo "GrenRecovery et la file des travaux"
juste "un disque qu on regarde n apporte aucun droit" "0 1" \
    "$(grep -c 'mount -o ro ' "$L/grenos-recuperation") $(grep -c '^REGARDER=ro,nosuid,nodev,noexec$' "$L/grenos-recuperation")"
sed "s#^FILE=.*#FILE=$T/file#" "$L/grenos-au-prochain-demarrage" > "$T/deposer"
TRAVAIL=$(sh "$T/deposer" "Installer
touch $T/pirate
#" true)
sh "$TRAVAIL" >/dev/null 2>&1
juste "un titre sur deux lignes ne lance rien" non "$([ -e "$T/pirate" ] && echo oui || echo non)"

echo "securite : $((CAS - FAUTES)) cas sur $CAS justes"
[ "$FAUTES" = 0 ]
