#!/bin/sh
# La mise à jour depuis grenOS fonctionne-t-elle vraiment ?
#
# On part d'une Debian nue, on ajoute notre dépôt exactement comme l'image le
# fait, et on installe `grenos-desktop`. Si cela échoue ici, aucune machine ne
# pourra se mettre à jour — et il vaut mieux le savoir en deux minutes que de
# le découvrir sur la machine de quelqu'un.
#
# Ce que cet essai prouve, et c'est précisément ce qui manquait :
#   - le dépôt est joignable, et sa signature est acceptée ;
#   - le paquet s'installe avec toutes ses dépendances, y compris les nouvelles ;
#   - les fichiers du bureau arrivent bien à leur place.
#
# Lancé dans un conteneur par la CI, avec DEPOT et le dépôt local monté.

set -eu

echo "--- une Debian nue, avec les memes sections que grenOS ---"
# Le conteneur n'a que « main ». Une machine grenOS a aussi contrib, non-free
# et les micrologiciels — c'est la que vivent le microcode du processeur et les
# pilotes des cartes Wi-Fi. Sans ces sections, l'essai echouerait sur des
# paquets qui, eux, s'installent tres bien sur une vraie machine : il serait
# alors moins fidele que ce qu'il pretend verifier.
cat > /etc/apt/sources.list <<'FIN'
deb http://deb.debian.org/debian trixie main contrib non-free non-free-firmware
deb http://deb.debian.org/debian trixie-updates main contrib non-free non-free-firmware
deb http://security.debian.org/debian-security trixie-security main contrib non-free non-free-firmware
FIN
rm -f /etc/apt/sources.list.d/debian.sources
apt-get update -qq
apt-get install -y -qq ca-certificates curl gnupg >/dev/null

echo "--- notre depot, comme dans l'image ---"
# La clé qui a signé CE dépôt : la vraie sur main, une clé jetable sur une
# branche (3 décembre 2026 : la clé privée ne sort plus de main).
install -D -m 0644 "${CLE_DEPOT:-linux/grenos-apt.gpg}" /usr/share/keyrings/grenos-apt.gpg
# Un depot « plat » (2 decembre) : celui que la CI vient de fabriquer
# (file:/work/apt), ou celui publie sur GitHub — « ./ » plutot que
# « stable main », les fichiers d'une Release GitHub n'ont pas de dossiers.
printf 'deb [signed-by=/usr/share/keyrings/grenos-apt.gpg] %s ./\n' "$DEPOT" \
    > /etc/apt/sources.list.d/grenos.list
cat /etc/apt/sources.list.d/grenos.list

echo "--- lecture du depot ---"
# Sans `-o Acquire::Retries`, une propagation de cache un peu lente ferait
# echouer l'essai pour une mauvaise raison.
apt-get -o Acquire::Retries=5 update

echo "--- ce que le depot propose ---"
apt-cache policy grenos-desktop grenos-systeme

echo "--- installation ---"
# Les memes options que la mise a jour automatique : une question posee par
# dpkg bloquerait une installation sans personne devant l'ecran.
apt-get install -y --no-install-recommends \
    -o Dpkg::Options::=--force-confdef \
    -o Dpkg::Options::=--force-confold \
    grenos-desktop

echo "--- ce qui est arrive ---"
# Ce que l'on vérifie n'est pas seulement « des fichiers sont arrivés » : c'est
# qu'une mise à jour peut apporter une VRAIE nouveauté — un service qui
# n'existait pas, une entrée de menu, une icône. Sans eux, il faudrait regraver
# une image pour changer autre chose qu'un programme.
for fichier in /usr/bin/grenos-shell /usr/bin/grenos-maj /usr/bin/grenos-jeux \
               /usr/lib/grenos/temprep /usr/share/grenos/catalogue.json \
               /usr/lib/grenos/appliquer-systeme \
               /etc/systemd/system/grenos-maj-verif.timer \
               /etc/systemd/system/grenos-maj-auto.service \
               /usr/share/applications/grenos-parametres.desktop \
               /usr/share/applications/grenos-jeux.desktop \
               /usr/share/icons/hicolor/256x256/apps/grenplace.png \
               /usr/share/icons/hicolor/24x24/apps/grenplace.png \
               /usr/share/icons/hicolor/24x24/apps/grenos.png \
               /etc/xdg/openbox/rc.xml \
               /etc/polkit-1/rules.d/49-grenos-administration.rules; do
    if [ ! -e "$fichier" ]; then
        echo "manquant : $fichier" >&2
        exit 1
    fi
done
dpkg-query -W -f='${Package} ${Version} ${Status}\n' grenos-desktop grenos-systeme

# ---- Une machine d'avant le 2 decembre passe sur GitHub ----------------------
# Elle lit la source Supabase et ne connait que l'ancienne cle. La version
# « passerelle » publiee la-bas est CE paquet : il emporte la nouvelle cle, et
# appliquer-systeme doit poser cle et source ensemble. On met la machine dans
# cet etat, on rejoue appliquer-systeme comme le fait le postinst, et on
# regarde.
echo "--- une machine d'avant le 2 decembre passe sur GitHub ---"
if [ -s /usr/share/grenos/grenos-apt.gpg ]; then
    cp /etc/apt/sources.list.d/grenos.list /tmp/grenos.list.essai
    cp /usr/share/keyrings/grenos-apt.gpg /tmp/grenos-apt.gpg.essai
    echo "deb [signed-by=/usr/share/keyrings/grenos-apt.gpg] https://tpqzhzuoyqpfairatdrw.supabase.co/storage/v1/object/public/apt stable main" \
        > /etc/apt/sources.list.d/grenos.list
    echo "ancienne cle" > /usr/share/keyrings/grenos-apt.gpg
    /usr/lib/grenos/appliquer-systeme >/dev/null 2>&1 || true
    if ! grep -qx 'deb \[signed-by=/usr/share/keyrings/grenos-apt.gpg\] https://github.com/Grenofar/grenOS/releases/download/depot-apt \./' \
            /etc/apt/sources.list.d/grenos.list; then
        echo "la source n'a pas ete rebranchee sur GitHub :" >&2
        cat /etc/apt/sources.list.d/grenos.list >&2
        exit 1
    fi
    if ! cmp -s /usr/share/grenos/grenos-apt.gpg /usr/share/keyrings/grenos-apt.gpg; then
        echo "la nouvelle cle n'a pas ete posee avec la source" >&2
        exit 1
    fi
    echo "passerelle : source GitHub et nouvelle cle poses ensemble"
    # Une source deja sur GitHub ne bouge pas.
    /usr/lib/grenos/appliquer-systeme >/dev/null 2>&1 || true
    grep -q "releases/download/depot-apt" /etc/apt/sources.list.d/grenos.list || { echo "une source GitHub a ete touchee" >&2; exit 1; }
    cp /tmp/grenos.list.essai /etc/apt/sources.list.d/grenos.list
    cp /tmp/grenos-apt.gpg.essai /usr/share/keyrings/grenos-apt.gpg
else
    echo "le paquet n'emporte pas la cle du depot GitHub : il ne ferait passer personne" >&2
    exit 1
fi

# ---- Et maintenant, une vraie mise a jour -----------------------------------
#
# Ce qui precede prouve une installation neuve. Ce qu'on nous demande est
# autre chose : qu'une version en remplace une autre, en apportant une
# nouveaute — « un truc sur l'interface, les processus, etc. » — sans regraver
# l'image et sans rien perdre. Alors on le fait pour de vrai.
echo "--- la commande du bouton est-elle seulement acceptee par apt ---"
# Le trou par lequel un defaut est passe jusqu'a la machine de Grenofar.
#
# Il a ecrit : « quand j'essaie de mettre a jour il dit error command line
# --with-new-pkgs is not understood ». apt n'accepte cette option que pour
# `upgrade` ; avec `full-upgrade` il refuse la ligne ENTIERE, donc « Mettre a
# jour grenOS » ne demarrait meme pas. Le service de mise a jour automatique
# portait la meme option, donc il n'avait jamais tourne non plus.
#
# Pourquoi rien ne l'a vu : cet essai appelait `apt-get install` ecrit a la
# main. Il prouvait que le DEPOT marche — et c'est vrai, il marche — mais
# jamais que le BOUTON marche. Une CI verte disait oui a une commande que
# personne n'avait jamais lancee.
#
# On lit donc la commande dans le module qui la lance vraiment, et on
# l'execute. Si apt la refuse, l'etape rougit ici et non chez lui.
# La commande du paquet publie ; a defaut (paquet d avant le 10 decembre),
# celle du depot.
COMMANDE=$(cat /usr/share/grenos/commande-maj 2>/dev/null \
        || cat linux/config/includes.chroot/usr/share/grenos/commande-maj 2>/dev/null || echo "")
if [ -z "$COMMANDE" ]; then
    echo "maj : impossible de lire /usr/share/grenos/commande-maj" >&2
    exit 1
fi
echo "maj : le bouton lance « $COMMANDE »"
# shellcheck disable=SC2086
if ! $COMMANDE; then
    echo "apt a refuse la commande que lance « Mettre a jour grenOS »." >&2
    echo "C'est exactement ce que voit quelqu'un qui appuie sur le bouton." >&2
    exit 1
fi
echo "maj : apt accepte la commande du bouton, et elle va au bout"

if ls dist/grenos-desktop_*.deb >/dev/null 2>&1; then
    echo "--- une version plus recente arrive, comme sur une vraie machine ---"
    ANCIENNE=$(dpkg-query -W -f='${Version}' grenos-desktop)

    rm -rf /tmp/suite
    dpkg-deb -R "$(ls dist/grenos-desktop_*.deb | head -1)" /tmp/suite
    sed -i "s/^Version: .*/Version: ${ANCIENNE}+suite/" /tmp/suite/DEBIAN/control
    # Les sommes de controle d'origine ne couvriraient pas les fichiers qu'on
    # ajoute : mieux vaut aucune somme qu'une somme fausse.
    rm -f /tmp/suite/DEBIAN/md5sums

    # Deux nouveautes que la version installee n'a pas : un service et une
    # entree de menu. C'est exactement ce qu'une mise a jour « majeure » doit
    # pouvoir apporter, et ce qui etait impossible tant que le paquet ne
    # portait que des programmes.
    mkdir -p /tmp/suite/etc/systemd/system /tmp/suite/usr/share/applications
    cat > /tmp/suite/etc/systemd/system/grenos-nouveaute.service <<'FIN'
[Unit]
Description=Preuve qu une mise a jour peut apporter un service neuf
[Service]
Type=oneshot
ExecStart=/bin/true
[Install]
WantedBy=multi-user.target
FIN
    cat > /tmp/suite/usr/share/applications/grenos-nouveaute.desktop <<'FIN'
[Desktop Entry]
Type=Application
Name=Nouveaute
Exec=/bin/true
Icon=grenplace
FIN

    # Un reglage partage, efface exprès. S'il revient, c'est que
    # `appliquer-systeme` s'est execute apres l'installation — et c'est lui qui
    # branche tout le reste. Sans cette verification, on croirait sur parole
    # qu'il a tourne.
    rm -f /etc/xdg/openbox/rc.xml

    dpkg-deb -b /tmp/suite /tmp/grenos-desktop-suite.deb >/dev/null

    # --- Et un PAQUET neuf, pas seulement un fichier neuf ---
    #
    # Ce qui precede prouve qu'une mise a jour apporte nos propres FICHIERS.
    # Grenofar a pose une autre question, et c'est la vraie : « SI TU FAIS UNE
    # VERSION JE POURRAIS METTRE A JOUR L OS DEPUIS GRENOS SANS AVOIR A TOUT
    # REINSTALLER ». Autrement dit : une machine deja posee recoit-elle les
    # paquets DEBIAN que la nouvelle image ajoute ? Le son et la video de sa
    # machine en dependent, pas de nos fichiers a nous. J'ai repondu oui en
    # LISANT `make-deb.sh`. Lire n'est pas prouver.
    #
    # Premier essai, et il avait tort : je retirais un paquet dont le
    # metapaquet installe dependait deja. apt refuse alors TOUTE installation —
    # « Unmet dependencies. Try apt --fix-broken install » — et l'etape echouait
    # sans rien dire du produit. Cet etat casse n'existe d'ailleurs jamais sur
    # une vraie machine : l'ancien metapaquet ne RECLAMAIT simplement pas le
    # paquet, rien n'etait brise.
    #
    # Le bon modele est donc l'inverse : la version suivante DECLARE une
    # dependance que la machine n'a pas, et on regarde si elle arrive. C'est
    # exactement ce qui s'est passe aujourd'hui avec libavcodec-extra.
    # `hello` sert de temoin : 280 Kio, dans main, aucune dependance hors libc,
    # et personne ne peut le confondre avec un paquet de grenOS.
    TEMOIN=hello
    SYSTEME_DEB=$(ls dist/grenos-systeme_*_all.deb 2>/dev/null | head -1)
    if [ -n "$SYSTEME_DEB" ]; then
        rm -rf /tmp/suite-systeme
        dpkg-deb -R "$SYSTEME_DEB" /tmp/suite-systeme
        sed -i "s/^Version: .*/Version: ${ANCIENNE}+suite/" \
            /tmp/suite-systeme/DEBIAN/control
        sed -i "s/^Depends: \(.*\)$/Depends: \1, ${TEMOIN}/" \
            /tmp/suite-systeme/DEBIAN/control
        rm -f /tmp/suite-systeme/DEBIAN/md5sums
        dpkg-deb -b /tmp/suite-systeme /tmp/grenos-systeme-suite.deb >/dev/null

        # Le bureau exige le metapaquet a la version exacte : elle a change.
        sed -i "s/grenos-systeme (= [^)]*)/grenos-systeme (= ${ANCIENNE}+suite)/" \
            /tmp/suite/DEBIAN/control
        dpkg-deb -b /tmp/suite /tmp/grenos-desktop-suite.deb >/dev/null
        echo "maj : la version suivante reclame $TEMOIN, que la machine n a pas"
    fi

    # Les deux paquets ensemble, et pas seulement l'un d'eux.
    #
    # `grenos-desktop` exige `grenos-systeme` a la version exacte construite en
    # meme temps que lui. Sur `main`, le depot vient d'etre publie avec cette
    # version-la, donc apt la trouve. Sur une branche, le depot porte encore
    # celle de main, et apt refusait : « Depends: grenos-systeme (= …0208) but
    # …0134 is to be installed ». **Toutes les taches d'agent paraissaient donc
    # echouer**, et personne ne voyait que c'etait l'essai qui avait tort.
    SYSTEME=/tmp/grenos-systeme-suite.deb
    [ -f "$SYSTEME" ] || SYSTEME=""
    apt-get install -y --no-install-recommends \
        -o Dpkg::Options::=--force-confdef \
        -o Dpkg::Options::=--force-confold \
        /tmp/grenos-desktop-suite.deb ${SYSTEME:+"$SYSTEME"}

    NOUVELLE=$(dpkg-query -W -f='${Version}' grenos-desktop)
    echo "version : $ANCIENNE -> $NOUVELLE"
    [ "$NOUVELLE" != "$ANCIENNE" ] || { echo "la version n'a pas change" >&2; exit 1; }

    for preuve in /etc/systemd/system/grenos-nouveaute.service \
                  /usr/share/applications/grenos-nouveaute.desktop \
                  /etc/xdg/openbox/rc.xml; do
        if [ ! -e "$preuve" ]; then
            echo "la mise a jour n'a pas apporte : $preuve" >&2
            exit 1
        fi
    done
    echo "la mise a jour a apporte un service neuf, une entree de menu neuve,"
    echo "et a repose le reglage partage : appliquer-systeme s'est bien execute"

    # Le paquet que seule la nouvelle version reclamait est-il arrive ?
    if dpkg-query -W -f='${Status}' "$TEMOIN" 2>/dev/null | grep -q 'ok installed'; then
        echo "maj : $TEMOIN est arrive — un paquet neuf suit bien la mise a jour"
    else
        echo "la mise a jour n a pas installe $TEMOIN, que la nouvelle version" >&2
        echo "declarait : une machine deja posee resterait en retard sur l image" >&2
        exit 1
    fi

    # Et la machine a-t-elle TOUT ce que la nouvelle image declare ? C'est la
    # promesse entiere : « 0 donnees perdu, et rien a reinstaller ».
    LISTE=linux/config/package-lists/grenos.list.chroot
    # SAUF l'installateur et la clé (21 novembre) : ce que packages.conf
    # retire du système installé n'a rien à faire sur une machine posée, et
    # grenos-systeme ne le tire plus — sinon le retirer emportait tout grenOS
    # (voir make-deb.sh).
    RETIRES=$(sed -n '/try_remove:/,$p' linux/config/includes.chroot/usr/share/grenos/packages.conf \
        | tail -n +2 | sed -n 's/^[[:space:]]*- //p' | tr '\n' ' ')
    manquants=""
    combien=0
    for paquet in $(grep -v '^#' "$LISTE" | grep -v '^[[:space:]]*$'); do
        case " $RETIRES " in *" $paquet "*) continue ;; esac
        combien=$((combien + 1))
        dpkg-query -W -f='${Status}' "$paquet" 2>/dev/null | grep -q 'ok installed' \
            || manquants="$manquants $paquet"
    done
    if [ -n "$manquants" ]; then
        echo "apres la mise a jour, ces paquets manquent toujours :$manquants" >&2
        exit 1
    fi
    echo "maj : les $combien paquets de la nouvelle image sont sur la machine"
else
    echo "(pas de paquet local : l'essai de remplacement est saute)"
fi

echo "--- le script qui met a jour au demarrage tient-il ses promesses ---"
# C'est la piece de « Mettre a jour et redemarrer », et personne ne l'avait
# jamais vue s'executer. Elle a ete ecrite, livree, et le hook verifie qu'elle
# est presente et desarmee — mais « present » n'est pas « marche ». C'est
# exactement la difference qui a coute le bouton de mise a jour le 26.
#
# On ne peut pas redemarrer une machine ici. On peut en revanche executer le
# script et verifier son CONTRAT, qui tient en trois promesses :
#
#   1. il rend toujours 0, meme quand l'installation echoue — une machine qui
#      ne revient pas serait la pire des pannes ;
#   2. il ecrit son verdict dans /run/grenos/maj-resultat, que la barre lit
#      pour dire a la personne ce qui s'est passe ;
#   3. il se desarme lui-meme, pour qu'une installation interrompue ne puisse
#      pas boucler au demarrage suivant.
SCRIPT=/usr/lib/grenos/grenos-maj-demarrage
if [ ! -x "$SCRIPT" ]; then
    echo "maj : $SCRIPT absent ou non executable" >&2
    exit 1
fi

rm -f /run/grenos/maj-resultat
if "$SCRIPT"; then
    echo "maj : le script de demarrage rend 0, comme il le doit"
else
    echo "maj : le script de demarrage a rendu une erreur — une machine ne redemarrerait pas" >&2
    exit 1
fi

if [ ! -s /run/grenos/maj-resultat ]; then
    echo "maj : il n a pas ecrit son verdict, la barre n aurait rien a dire" >&2
    exit 1
fi
echo "maj : verdict ecrit — $(cat /run/grenos/maj-resultat)"

# Et le meme script sur une machine ou apt ne peut PAS travailler : il doit
# encore rendre 0 et dire « echec ». On casse volontairement les sources.
#
# Le menage compte autant que l'essai : Debian trixie n'a pas forcement de
# `sources.list` — ses depots vivent dans des fichiers `.sources`. Si on en
# cree un et qu'on se contente de « restaurer » une sauvegarde inexistante, on
# LAISSE un depot invalide derriere soi, et tout ce qui suit dans cet essai
# echoue pour une raison qui n'a rien a voir. On note donc s'il y en avait un.
AVAIT_SOURCES=non
[ -f /etc/apt/sources.list ] && AVAIT_SOURCES=oui
[ "$AVAIT_SOURCES" = oui ] && cp /etc/apt/sources.list /tmp/sources.garde

remettre_les_sources() {
    if [ "$AVAIT_SOURCES" = oui ]; then
        cp /tmp/sources.garde /etc/apt/sources.list
    else
        rm -f /etc/apt/sources.list
    fi
}

echo "deb http://exemple.invalide/rien stable main" > /etc/apt/sources.list
rm -f /run/grenos/maj-resultat
if "$SCRIPT"; then
    echo "maj : avec un depot injoignable, il rend quand meme 0"
else
    echo "maj : il a rendu une erreur alors que la machine doit demarrer" >&2
    remettre_les_sources
    exit 1
fi
remettre_les_sources
echo "maj : le pire des cas laisse la machine demarrable"

# ---- Une installation coupee au milieu de dpkg (23 decembre) -----------------
#
# Une coupure de courant pendant dpkg laisse un numero dans updates/, et apt
# refuse alors TOUT (« dpkg was interrupted, you must manually run… »). Rien
# dans grenOS ne lancait cette commande : la machine ne se mettait plus jamais
# a jour. On la met dans cet etat pour de vrai, avec le vrai apt.
echo "--- une installation coupee se finit au demarrage suivant ---"
: > /var/lib/dpkg/updates/0001
if apt-get -y install >/dev/null 2>&1; then
    echo "reprise : apt travaille malgre la coupure, l essai ne prouve plus rien" >&2
    exit 1
fi
/usr/lib/grenos/grenos-reprise etat || { echo "reprise : la coupure n est pas vue" >&2; exit 1; }
"$SCRIPT" || { echo "reprise : le script de demarrage a rendu une erreur" >&2; exit 1; }
if ! apt-get -y install >/dev/null 2>&1; then
    echo "reprise : apt refuse toujours de travailler apres le redemarrage" >&2
    exit 1
fi
echo "reprise : apt remarche apres le redemarrage"

# GrenPlace et grenget installent par un seul programme (23 decembre) : avec le
# vrai apt, une petite application de Debian, puis sa « mise a jour ».
/usr/lib/grenos/grenos-paquet installer sl >/dev/null || { echo "grenos-paquet n installe pas" >&2; exit 1; }
dpkg-query -W -f='${Status}' sl | grep -q 'ok installed' || { echo "grenos-paquet dit oui, mais sl n est pas la" >&2; exit 1; }
/usr/lib/grenos/grenos-paquet mettre-a-jour sl >/dev/null || { echo "grenos-paquet ne met pas a jour" >&2; exit 1; }
echo "grenos-paquet : une application installee, puis mise a jour"

# ---- La file de travaux du prochain demarrage -------------------------------
#
# Demandee le 27 septembre : « qu on puisse changer des systemes importants et
# que ca s applique au prochain redemarrage ». Le code existe depuis ce jour-la
# — et RIEN ne le regardait : ni la CI, ni le hook. C est la pièce dont l echec
# laisserait une machine en BOUCLE au demarrage, donc la derniere qu il fallait
# laisser sans preuve.
#
# Ses quatre regles sont testees ici, et la deuxieme est la seule qui compte
# vraiment : un travail qui echoue doit etre ECARTE, jamais rejoue.
FILE=/var/lib/grenos/au-prochain-demarrage
TEMOINS=/tmp/travaux-temoins
rm -rf "$FILE" "$TEMOINS"
mkdir -p "$FILE" "$TEMOINS"

# Trois travaux : un qui marche, un qui casse, un apres le casse. Le troisieme
# est la pour prouver qu un echec n arrete pas la file — sans lui, on ne
# saurait pas distinguer « ecarte » de « tout s est arrete la ».
# Chacun COMPTE ses passages : c est ce compteur qui dira s il a ete rejoue.
for N in 10-bon 20-casse 30-apres; do
    {
        echo "#!/bin/sh"
        echo "# Travail d essai $N"
        echo "echo x >> $TEMOINS/$N"
        case "$N" in
            20-casse) echo "exit 1" ;;
            *)        echo "exit 0" ;;
        esac
    } > "$FILE/$N"
    chmod 0755 "$FILE/$N"
done

rm -f /run/grenos/maj-resultat
if "$SCRIPT"; then
    echo "travaux : le script rend 0 avec une file en attente"
else
    echo "travaux : il a rendu une erreur — la machine ne redemarrerait pas" >&2
    exit 1
fi

for N in 10-bon 30-apres; do
    if [ ! -s "$TEMOINS/$N" ]; then
        echo "travaux : $N n a pas tourne" >&2
        exit 1
    fi
done
echo "travaux : le travail qui suit un echec a tourne quand meme"

for COUPLE in 10-bon.ok 20-casse.echec 30-apres.ok; do
    if [ ! -f "$FILE/faits/$COUPLE" ]; then
        echo "travaux : $COUPLE absent de faits/ — on ne pourra pas relire" >&2
        ls -1 "$FILE/faits" 2>/dev/null >&2 || true
        exit 1
    fi
done
echo "travaux : les trois sont dans faits/, chacun avec son verdict"

RESTES=$(ls -1 "$FILE" 2>/dev/null | grep -v '^faits$' || true)
if [ -n "$RESTES" ]; then
    echo "travaux : il reste $RESTES dans la file — ils seraient rejoues" >&2
    exit 1
fi

# LA regle qui empeche la boucle : on relance le script, et AUCUN travail ne
# doit repartir. Un compteur qui monte a 2 serait une machine perdue.
rm -f /run/grenos/maj-resultat
"$SCRIPT" || true
for N in 10-bon 20-casse 30-apres; do
    PASSAGES=$(wc -l < "$TEMOINS/$N" 2>/dev/null || echo 0)
    if [ "$PASSAGES" -gt 1 ]; then
        echo "travaux : $N a tourne $PASSAGES fois — c est la boucle qu on redoute" >&2
        exit 1
    fi
done
echo "travaux : un second demarrage ne rejoue rien, meme pas celui qui a echoue"

# Et la premiere regle : chaque travail est borne dans le temps. Attendre les
# 600 s du script ne prouverait rien de plus que l outil lui-meme, qu on
# verifie donc directement — et dans les deux sens, parce qu un `timeout`
# absent rendrait 127 et se lirait comme un echec ordinaire.
if ! command -v timeout >/dev/null 2>&1; then
    echo "travaux : timeout absent — un travail qui attend figerait le demarrage" >&2
    exit 1
fi
if timeout 1 sleep 5 >/dev/null 2>&1; then
    echo "travaux : timeout n a pas coupe — il ne bornerait rien" >&2
    exit 1
fi
if ! timeout 5 true >/dev/null 2>&1; then
    echo "travaux : timeout refuse meme ce qui finit — il casserait tout travail" >&2
    exit 1
fi
echo "travaux : chaque travail est borne dans le temps, timeout coupe et laisse passer"

rm -rf "$FILE" "$TEMOINS"

echo "--- l'installateur a-t-il tout ce qu'il lui faut ---"
# Calamares lit settings.conf, y trouve une suite de modules, et va chercher
# chacun d'eux sur le disque. Si l'un manque, il s'arrete au lancement avec un
# message que personne ne comprend — et on ne l'apprendrait que devant l'ecran,
# au moment d'installer grenOS sur une vraie machine.
#
# On ne peut pas le lancer ici : il faudrait un ecran, un disque et une suite
# de clics. Mais on peut lire sa configuration et demander au disque si chaque
# morceau qu'elle nomme existe.
#
# Ce conteneur est une machine POSEE : depuis le 21 novembre, grenos-systeme
# n'y tire plus l'installateur (le retirer a l'installation emportait tout
# grenOS). On l'installe donc ici pour le verifier, comme l'image l'a, et on
# rebranche le systeme pour qu'il y pose nos reglages — ce que fait la
# construction de l'image.
if [ ! -f /etc/calamares/settings.conf ]; then
    DEBIAN_FRONTEND=noninteractive apt-get install -y -q --no-install-recommends \
        calamares calamares-settings-debian >/dev/null
    /usr/lib/grenos/appliquer-systeme >/dev/null
fi
python3 linux/tools/verif-installateur.py

echo "la mise a jour depuis grenOS fonctionne"
