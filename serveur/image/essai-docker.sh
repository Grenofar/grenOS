#!/bin/sh
# L'image Docker, dans un vrai Docker : chargée, lancée, reliée par le code de
# « docker logs », commandée.
#   sh serveur/image/essai-docker.sh <image.tar.gz> <grenserveur>
set -eu
image=$1 prog=$2
GRENSERVEURS_DOSSIER=$(mktemp -d); export GRENSERVEURS_DOSSIER
export LANG=fr_FR.UTF-8 NO_COLOR=1
fin() { docker rm -f essai-serveur >/dev/null 2>&1 || true; rm -rf "$GRENSERVEURS_DOSSIER"; }
trap fin EXIT
docker load -i "$image"
docker run -d --name essai-serveur --hostname essai -p 2222:22 -p 47812:47812 -e GRENOS_PORT_SSH=2222 grenos-serveur >/dev/null
for i in $(seq 30); do
  code=$(docker logs essai-serveur 2>&1 | grep -oE '[0-9A-Z]{4}-[0-9A-Z]{4}' | head -n1 || true)
  [ -n "$code" ] && break
  sleep 1
done
[ -n "$code" ] || { docker logs essai-serveur; echo "ÉCHEC : pas de code dans docker logs" >&2; exit 1; }
"$prog" ajouter "$code" 127.0.0.1
"$prog" etat
[ "$("$prog" lancer essai -- whoami)" = root ] || { echo "ÉCHEC : la commande" >&2; exit 1; }
"$prog" lancer essai -- "grenget installer ncdu >/dev/null && ncdu --version"
docker exec essai-serveur sh -c 'cat /proc/1/comm; grep VmRSS /proc/1/status'
docker exec essai-serveur sh -c '[ "$(cat /proc/1/comm)" = dropbear ]'
# Le PC reste relié quand le conteneur redémarre.
docker restart -t 2 essai-serveur >/dev/null; sleep 2
[ "$("$prog" lancer essai -- whoami)" = root ] || { echo "ÉCHEC : après un redémarrage" >&2; exit 1; }
echo "L'image Docker est bonne."
