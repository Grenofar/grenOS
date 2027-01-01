#!/bin/bash
# GrenLink n'écoute que si on l'a allumé, et ne reçoit que ce qu'on accepte
# (1er janvier 2027). Le VRAI service, avec ses vraies connexions, et un faux
# notify-send qui répond à la place de la personne.
#   bash linux/tools/essai-grenlink.sh <grenos-grenlink compilé>
#
# Dans son propre réseau et ses propres processus quand c'est permis : le port
# 53317 de cette machine, et l'app LocalSend si elle est ouverte, ne gênent pas.
set -u
PROG=$(realpath "$1")
if [ -z "${DEDANS:-}" ] && unshare -rnpf --mount-proc true 2>/dev/null; then
    exec env DEDANS=1 unshare -rnpf --mount-proc bash "$0" "$PROG"
fi
[ -n "${DEDANS:-}" ] && { ip link set lo up 2>/dev/null || true; }
T=$(mktemp -d); SERVICE=
trap '[ -n "$SERVICE" ] && kill "$SERVICE" 2>/dev/null; rm -rf "$T"' EXIT
mkdir -p "$T/bin" "$T/maison/Téléchargements"
export HOME="$T/maison" GRENOS_GRENLINK_DOSSIER="$T/reglages" PATH="$T/bin:$PATH"
FAUTES=0; CAS=0
juste() {
    CAS=$((CAS + 1))
    if [ "$2" = "$3" ]; then echo "  [ok] $1"; else echo "  [FAUTE] $1 : attendu « $2 », obtenu « $3 »"; FAUTES=$((FAUTES + 1)); fi
}
# Sans « --action », c'est une simple annonce : elle n'attend rien.
cat > "$T/bin/notify-send" <<FAUX
#!/bin/sh
case "\$*" in *--action=*) echo question >> "$T/questions"; [ -e "$T/oui" ] && echo recevoir ;; esac
exit 0
FAUX
chmod +x "$T/bin/notify-send"; : > "$T/questions"
ecoute() { (exec 3<>/dev/tcp/127.0.0.1/53317) 2>/dev/null && echo oui || echo non; }
attendre() { for _ in $(seq 1 30); do [ "$(ecoute)" = "$1" ] && break; sleep 0.2; done; ecoute; }
regler() { "$PROG" regler "$1" "$2" >/dev/null; }
code() { # schéma, empreinte, [jeton] : le code HTTP d'une demande d'envoi
    curl -sk -m 10 -o "$T/reponse" -w '%{http_code}' ${3:+-H "Authorization: Bearer $3"} \
        -d "{\"info\":{\"alias\":\"Léa\",\"fingerprint\":\"$2\"},\"files\":{\"1\":{\"id\":\"1\",\"fileName\":\"a.jpg\",\"size\":5},\"2\":{\"id\":\"2\",\"fileName\":\"b.jpg\",\"size\":5}}}" \
        "$1://127.0.0.1:53317/api/localsend/v2/prepare-upload"
}
relancer() { # les refus passés vivent dans le service
    [ -n "$SERVICE" ] && { kill "$SERVICE"; wait "$SERVICE" 2>/dev/null; }
    "$PROG" 2>> "$T/journal" & SERVICE=$!; attendre "${1:-oui}" >/dev/null
}

[ "$(ecoute)" = non ] || { echo "::error::le port 53317 est déjà pris ici"; exit 1; }
relancer non; sleep 1.5
juste "au premier lancement, aucun port n est ouvert" non "$(ecoute)"
regler actif oui; juste "allumé, il écoute" oui "$(attendre oui)"
regler actif non; juste "éteint, le port se ferme" non "$(attendre non)"
CODE=$("$PROG" code | sed 's/.*"code":"\([0-9]*\)".*/\1/')
juste "demander un code l allume" oui "$(attendre oui)"
JETON=$(curl -sk -m 10 -d "{\"code\":\"$CODE\",\"empreinte\":\"emp\",\"nom\":\"Téléphone\"}" https://127.0.0.1:53317/api/grenos/v1/appairer | sed 's/.*"jeton":"\([0-9a-f]*\)".*/\1/')
juste "l appairage rend un jeton" 64 "${#JETON}"

juste "un inconnu est refusé, sans déranger personne" "403 0" "$(code https inconnu) $(wc -l < "$T/questions")"
juste "le jeton suffit, sans question" "200 0" "$(code https emp "$JETON") $(wc -l < "$T/questions")"
relancer
juste "l empreinte seule : le PC demande, le silence refuse" "403 1" "$(code https emp) $(wc -l < "$T/questions")"
touch "$T/oui"
juste "refusé, il ne redemande pas aussitôt" "403 1" "$(code https emp) $(wc -l < "$T/questions")"
relancer
juste "l empreinte seule : accepté sur le PC" "200 2" "$(code https emp) $(wc -l < "$T/questions")"
rm "$T/oui"; relancer
juste "un jeton envoyé en clair ne compte pas" "403 3" "$(code http emp "$JETON") $(wc -l < "$T/questions")"
regler tous oui
juste "« Recevoir de tous » reste un choix" "200 3" "$(code http inconnu) $(wc -l < "$T/questions")"
regler actif non
juste "éteint, même avec un téléphone appairé" non "$(attendre non)"

echo "$CAS cas, $FAUTES faute(s)"
[ "$FAUTES" = 0 ] || { tail -n 20 "$T/journal"; exit 1; }
