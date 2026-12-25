#!/bin/sh
# Essai de la mise à jour qui se relève (23 décembre) : une installation
# coupée se finit, les dépôts se lisent juste, une application s'installe en
# une seule demande.
#   sh linux/tools/essai-reprise.sh
#
# De faux dpkg, apt-get, systemctl et outils grenOS, dans un dossier à part :
# rien de cette machine n'est lu ni changé.
set -u
ICI=$(cd "$(dirname "$0")/../.." && pwd)
L="$ICI/linux/config/includes.chroot/usr/lib/grenos"
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
mkdir -p "$T/bin" "$T/dpkg/updates" "$T/outils" "$T/depots"
JOURNAL="$T/journal"
export JOURNAL T
N=0
FAUTES=0

juste() { # titre, attendu, obtenu
    N=$((N + 1))
    if [ "$2" = "$3" ]; then echo "  [ok] $1"; else
        echo "  [FAUTE] $1 : attendu « $2 », obtenu « $3 »"; FAUTES=$((FAUTES + 1)); fi
}

# dpkg-query : un paquet est à moitié posé tant que $T/a-moitie existe ;
# « dpkg --configure » répare, sauf si $T/casse existe.
cat > "$T/bin/dpkg-query" <<'FAUX'
#!/bin/sh
echo "ii "; echo "rc "
[ -e "$T/a-moitie" ] && echo "iF "
exit 0
FAUX
cat > "$T/bin/dpkg" <<'FAUX'
#!/bin/sh
case "$*" in
    *"--configure -a") echo "dpkg $*" >> "$JOURNAL"
        [ -e "$T/casse" ] && exit 1
        rm -f "$T/a-moitie" "$T"/dpkg/updates/*; exit 0 ;;
esac
FAUX
cat > "$T/bin/apt-get" <<'FAUX'
#!/bin/sh
echo "apt-get $*" >> "$JOURNAL"
case "$1" in
    check) exit 0 ;;
    update)
        # $T/verrou contient combien de fois le verrou est encore pris.
        n=$(cat "$T/verrou" 2>/dev/null || echo 0)
        if [ "$n" -gt 0 ]; then
            echo $((n - 1)) > "$T/verrou"
            echo "E: Could not get lock /var/lib/apt/lists/lock. It is held by process 42 (apt-get)"
            exit 100
        fi
        cat "$T/sortie-apt" 2>/dev/null
        exit "$(cat "$T/code-apt" 2>/dev/null || echo 0)" ;;
esac
exit 0
FAUX
cat > "$T/bin/systemctl" <<'FAUX'
#!/bin/sh
echo "systemctl $*" >> "$JOURNAL"
exit 0
FAUX
chmod +x "$T"/bin/*
export PATH="$T/bin:$PATH" GRENOS_DPKG="$T/dpkg" GRENOS_DEPOTS_PAUSE=0

echo "--- une installation coupee ---"
rendu() { "$@" >/dev/null 2>&1; echo $?; }
: > "$JOURNAL"
juste "rien de coupe : etat rend 1" 1 "$(rendu "$L/grenos-reprise" etat)"
juste "rien de coupe : terminer ne touche a rien" "0 " "$(rendu "$L/grenos-reprise" terminer) $(cat "$JOURNAL")"
: > "$T/dpkg/updates/tmp.i"
juste "le brouillon de dpkg (tmp.i) n est pas une coupure" 1 "$(rendu "$L/grenos-reprise" etat)"
: > "$T/dpkg/updates/0003"
juste "un numero dans updates/ : coupee, comme le juge apt" 0 "$(rendu "$L/grenos-reprise" etat)"
juste "terminer : reparee" 0 "$(rendu "$L/grenos-reprise" terminer)"
juste "et par « dpkg --configure -a », sans question" 1 "$(grep -c 'force-confdef --force-confold --configure -a' "$JOURNAL")"
: > "$T/a-moitie"; : > "$JOURNAL"
juste "un paquet a moitie pose seulement : apt travaille encore, rien n est bloque" 1 "$(rendu "$L/grenos-reprise" etat)"
juste "mais il est fini au passage" "0 1" "$(rendu "$L/grenos-reprise" terminer) $(grep -c 'configure -a' "$JOURNAL")"
: > "$T/dpkg/updates/0004"; : > "$T/casse"
juste "irreparable : terminer le dit" 1 "$(rendu "$L/grenos-reprise" terminer)"
rm -f "$T/casse" "$T"/dpkg/updates/*

echo "--- lire les depots ---"
lire() { # code d'apt, sortie d'apt → code rendu | ce qui est dit
    echo "$1" > "$T/code-apt"; printf '%s' "$2" > "$T/sortie-apt"
    dit=$("$L/grenos-lire-depots" -q); echo "$?|$dit"
}
CUDA='Err:12 https://developer.download.nvidia.com/compute/cuda/repos/debian12/x86_64  InRelease
W: OpenPGP signature verification failed: https://developer.download.nvidia.com/compute/cuda/repos/debian12/x86_64  InRelease: SHA1 is not considered secure
E: The repository https://developer.download.nvidia.com/compute/cuda/repos/debian12/x86_64  InRelease is not signed.
'
juste "tout va bien" "0|" "$(lire 0 'Hit:1 http://deb.debian.org/debian trixie InRelease
')"
juste "le vieux CUDA (cle SHA-1) est nomme et laisse de cote" \
    "0|Dépôt laissé de côté, illisible : https://developer.download.nvidia.com/compute/cuda/repos/debian12/x86_64" "$(lire 100 "$CUDA")"
juste "Debian illisible : on s arrete" "1|" "$(lire 100 'E: Failed to fetch http://deb.debian.org/debian/dists/trixie/InRelease  Could not resolve
')"
juste "la securite de Debian illisible : on s arrete" "1|" "$(lire 100 'E: Failed to fetch http://security.debian.org/debian-security/dists/trixie-security/InRelease
')"
juste "le depot de grenOS illisible : on s arrete" "1|" "$(lire 100 'E: Failed to fetch https://github.com/Grenofar/grenOS/releases/download/depot-apt/./InRelease  404
')"
juste "un autre depot de GitHub n est pas grenOS" "0|Dépôt laissé de côté, illisible : https://github.com/Grenofar/grenOS-faux/releases/InRelease" \
    "$(lire 100 'E: Failed to fetch https://github.com/Grenofar/grenOS-faux/releases/InRelease  404
')"
juste "une erreur sans adresse : on ne devine pas" "1|" "$(lire 100 'E: Write error - write (28: No space left on device)
')"
: > "$JOURNAL"; lire 0 '' >/dev/null
juste "sans reseau, apt doit le dire (--error-on=any)" 1 "$(grep -c 'update --error-on=any' "$JOURNAL")"
echo 3 > "$T/verrou"; : > "$JOURNAL"
juste "le verrou pris trois fois : on attend" "0| 4" "$(lire 0 '') $(grep -c 'apt-get update' "$JOURNAL")"
echo 99 > "$T/verrou"
juste "le verrou jamais rendu : on finit par s arreter" "1|" "$(GRENOS_DEPOTS_ESSAIS=3 lire 0 '')"
rm -f "$T/verrou"

echo "--- une application, un seul programme ---"
for f in grenos-reprise grenos-lire-depots grenos-depot-editeur; do
    printf '#!/bin/sh\necho "%s $*" >> "$JOURNAL"\n[ "%s $1" = "grenos-reprise etat" ] && { [ -e "$T/coupee" ]; exit $?; }\n[ -e "$T/refus-$1" ] && exit 7\nexit 0\n' "$f" "$f" > "$T/outils/$f"
    chmod +x "$T/outils/$f"
done
export GRENOS_OUTILS="$T/outils" GRENOS_DEPOTS="$T/depots"
paquet() { : > "$JOURNAL"; "$L/grenos-paquet" "$@" >/dev/null 2>&1; code=$?
    echo "$code|$(grep -v '^grenos-reprise\|^systemctl stop' "$JOURNAL" | tr '\n' ';')"; }
juste "une application de Debian" "0|grenos-lire-depots ;apt-get install -y gimp;" "$(paquet installer gimp)"
juste "sa mise a jour" "0|grenos-lire-depots ;apt-get install -y --only-upgrade gimp;" "$(paquet mettre-a-jour gimp)"
echo x > "$T/depots/pilote.list"; echo "entetes -y ../x g++" > "$T/depots/pilote.avec"
juste "un editeur : son depot, ses paquets (noms verifies), puis le controle" \
    "0|grenos-depot-editeur pilote;grenos-lire-depots ;apt-get install -y --install-recommends entetes g++ pilote;grenos-depot-editeur --apres pilote;" \
    "$(paquet installer pilote)"
: > "$T/refus-pilote"
juste "son depot refuse : rien n est installe" "7|grenos-depot-editeur pilote;" "$(paquet installer pilote)"
rm -f "$T/refus-pilote"
for mauvais in "" "-y" "a;b" "../x" "a b" "--reinstall"; do
    juste "nom refuse : « $mauvais »" "2|" "$(paquet installer "$mauvais")"
done
juste "geste refuse" "2|" "$(paquet purger gimp)"
juste "deux paquets refuses" "2|" "$(paquet installer gimp vlc)"
: > "$T/coupee"
juste "une installation coupee : le prochain demarrage est arme, rien d autre" \
    "4|systemctl enable grenos-maj-demarrage.service;" "$(paquet installer gimp)"

echo
if [ "$FAUTES" -gt 0 ]; then echo "reprise : $FAUTES faute(s) sur $N"; exit 1; fi
echo "reprise : $N cas justes"
