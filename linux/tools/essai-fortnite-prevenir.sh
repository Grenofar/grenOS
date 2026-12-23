#!/bin/sh
# grenos-fortnite-prevenir, sur un faux journal d'Epic, un faux état de
# l'anti-triche et un faux notify-send (22 décembre).
#
#   sh linux/tools/essai-fortnite-prevenir.sh
set -u
ICI=$(cd "$(dirname "$0")" && pwd)
SCRIPT="$ICI/../config/includes.chroot/usr/lib/grenos/grenos-fortnite-prevenir"
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
FAUTES=0
ok() { echo "  [ok] $*"; }
faute() { echo "  [FAUTE] $*"; FAUTES=$((FAUTES + 1)); }

mkdir -p "$T/bin" "$T/maison/.local/share/com.epicgames.eglv2"
J="$T/maison/.local/share/com.epicgames.eglv2/installations.jsonl"
cat > "$T/bin/notify-send" <<'EOF'
#!/bin/sh
echo "$*" >> "$ESSAI/notifs"
EOF
cat > "$T/anti-triche" <<'EOF'
#!/bin/sh
cat "$ESSAI/etat"
EOF
chmod 0755 "$T/bin/notify-send" "$T/anti-triche"
echo "root=UUID=x ro quiet" > "$T/cmdline"
: > "$T/notifs"
export ESSAI="$T" HOME="$T/maison" PATH="$T/bin:$PATH" GRENOS_ANTI_TRICHE="$T/anti-triche" GRENOS_CMDLINE="$T/cmdline"

etat() { # secure_boot tpm service demarrage redemarrer
    printf 'secure_boot=%s\ntpm=%s\ntpm_ancien=non\niommu_bios=oui\niommu=oui\nservice=%s\ndemarrage=%s\ncle_grenos=non\ncle_utile=non\ncle_retrait=non\nredemarrer=%s\n' "$@" > "$T/etat"
}
verifier() { # attendu, nombre de notifications en tout, ce qu'on essaie
    r=$(sh "$SCRIPT" --une-fois)
    n=$(wc -l < "$T/notifs")
    if [ "$r" = "$1" ] && [ "$n" -eq "$2" ]; then ok "$3"; else faute "$3 : « $r », $n notification(s)"; fi
}

etat non non oui non non
verifier absent 0 "pas de Fortnite : rien à dire"
echo '{"installationId":"A","complete":false,"namespace":"fn","artifactId":"Fortnite"}' > "$J"
verifier absent 0 "téléchargement en cours : rien à dire"
echo '{"installationId":"A","complete":true,"namespace":"fn","artifactId":"Fortnite"}' >> "$J"
verifier preparer 1 "installé, démarrage à poser : une notification"
verifier preparer 1 "le même manque ne se répète pas"
etat non non oui oui oui
verifier "bios secure_boot tpm" 2 "démarrage posé, BIOS à régler : une autre notification"
grep -q "il reste le BIOS" "$T/notifs" && ok "elle parle du BIOS" || faute "le BIOS n'est pas nommé"
etat oui oui oui oui oui
verifier redemarrer 2 "il ne manque qu'un redémarrage : silence"
etat oui oui oui oui non
verifier pret 2 "tout est prêt : silence"
timeout 5 sh "$SCRIPT" && ok "tout est prêt : la veille s'arrête" || faute "la veille tourne encore"

# Une puce TPM 1.2 : le dire d'abord, une fois, sans envoyer régler le reste.
etat non non non non non
sed -i 's/^tpm_ancien=.*/tpm_ancien=oui/' "$T/etat"
verifier tpm_ancien 3 "TPM 1.2 : une notification, avant même le démarrage à poser"
tail -n 1 "$T/notifs" | grep -q "version 1.2" && ok "elle nomme le TPM 1.2" || faute "le TPM 1.2 n'est pas nommé"
timeout 5 sh "$SCRIPT" && ok "TPM 1.2 : la veille s'arrête" || faute "TPM 1.2 : la veille tourne encore"
verifier tpm_ancien 3 "TPM 1.2 : ça ne se répète pas"

# Le vrai grenos-anti-triche, sur trois faux TPM.
lu() { GRENOS_TPM="$T/tpm" sh "$ICI/../config/includes.chroot/usr/lib/grenos/grenos-anti-triche" etat | grep '^tpm' | tr '\n' ' '; }
version() { # attendu, ce qu'on essaie
    r=$(lu)
    if [ "$r" = "$1 " ]; then ok "$2"; else faute "$2 : « $r »"; fi
}
version "tpm=non tpm_ancien=non" "aucun TPM : à chercher dans le BIOS"
mkdir "$T/tpm"; echo 1 > "$T/tpm/tpm_version_major"
version "tpm=non tpm_ancien=oui" "TPM 1.2 : trop ancien"
echo 2 > "$T/tpm/tpm_version_major"
version "tpm=oui tpm_ancien=non" "TPM 2.0 : bon"

echo '{"installationId":"A","complete":true,"removed":true,"artifactId":"Fortnite"}' >> "$J"
etat non non oui non non
verifier absent 3 "désinstallé : rien à dire"
echo "boot=live quiet" > "$T/cmdline"
[ -z "$(sh "$SCRIPT" --une-fois)" ] && ok "sur la clé USB : jamais" || faute "la clé USB parle"

[ "$FAUTES" = 0 ] && echo "tout est bon" || { echo "$FAUTES faute(s)"; exit 1; }
