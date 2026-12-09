#!/bin/sh
# Essai de grenos-lire-depots (9 décembre) : un dépôt d'un autre éditeur
# illisible ne bloque plus la mise à jour ; grenOS ou Debian illisibles, si.
# apt-get est remplacé par un faux qui rend une sortie enregistrée : rien
# n'est lu sur le réseau, rien n'est écrit sur la machine.
set -u
ICI=$(cd "$(dirname "$0")/../.." && pwd)
PROGRAMME="$ICI/linux/config/includes.chroot/usr/lib/grenos/grenos-lire-depots"
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
mkdir -p "$TMP/bin"
FAUTES=0
N=0

cas() {  # cas <nom> <code apt> <code attendu> <sortie d'apt> [texte attendu]
    N=$((N + 1))
    printf '%s' "$4" > "$TMP/sortie"
    printf '#!/bin/sh\ncat "%s"\nexit %s\n' "$TMP/sortie" "$2" > "$TMP/bin/apt-get"
    chmod +x "$TMP/bin/apt-get"
    dit=$(PATH="$TMP/bin:$PATH" sh "$PROGRAMME" -q)
    rendu=$?
    if [ "$rendu" -ne "$3" ] || { [ -n "${5:-}" ] && ! printf '%s' "$dit" | grep -qF "$5"; }; then
        echo "  [FAUTE] $1 : rendu $rendu, attendu $3 ; dit « $dit »"
        FAUTES=$((FAUTES + 1))
    else
        echo "  [ok] $1"
    fi
}

CUDA='Err :12 https://developer.download.nvidia.com/compute/cuda/repos/debian12/x86_64  InRelease
  Sub-process /usr/bin/sqv returned an error code (1)
W: OpenPGP signature verification failed: https://developer.download.nvidia.com/compute/cuda/repos/debian12/x86_64  InRelease: SHA1 is not considered secure
E: Le dépôt https://developer.download.nvidia.com/compute/cuda/repos/debian12/x86_64  InRelease n'"'"'est pas signé.
'
cas "le vieux CUDA pour Debian 12 (clé SHA-1) est laissé de côté" 100 0 "$CUDA" "developer.download.nvidia.com"
cas "en anglais aussi" 100 0 'Err:5 https://example.org/depot stable InRelease
E: The repository https://example.org/depot stable InRelease is not signed.
' "example.org/depot"
cas "sans réseau, Debian illisible : on s'arrête" 100 1 'Err :1 http://deb.debian.org/debian trixie InRelease
W: Impossible de récupérer http://deb.debian.org/debian/dists/trixie/InRelease  Échec temporaire de résolution
E: Some index files failed to download.
'
cas "les correctifs de sécurité de Debian illisibles : on s'arrête" 100 1 'E: Failed to fetch http://security.debian.org/debian-security/dists/trixie-security/InRelease
'
cas "le dépôt de grenOS illisible : on s'arrête" 100 1 'E: Failed to fetch https://github.com/Grenofar/grenOS/releases/download/depot-apt/./InRelease  404
'
cas "grenOS ET un tiers illisibles : on s'arrête" 100 1 "${CUDA}E: Failed to fetch https://github.com/Grenofar/grenOS/releases/download/depot-apt/./InRelease  404
"
cas "une erreur sans adresse (verrou d'apt) : on ne devine pas" 100 1 'E: Could not get lock /var/lib/apt/lists/lock
'
cas "tout va bien" 0 0 'Atteint :1 http://deb.debian.org/debian trixie InRelease
'
echo "lire les dépôts : $N cas, $FAUTES faute(s)"
[ "$FAUTES" -eq 0 ]
