#!/usr/bin/env python3
"""Vérifie le catalogue de GrenPlace, et l'écrit pour sa publication.

Le magasin de grenOS ne connaît pas la liste des applications : il la demande.
Ce script vérifie `linux/data/catalogue.json` et l'écrit (`--sortie`) ; la CI
le dépose, depuis `main` seulement, dans la pré-version GitHub `depot-apt`, à
l'adresse que les machines interrogent (EN_LIGNE). Changer le catalogue ne
demande donc ni nouvelle image, ni mise à jour du système : la fiche change,
et tout le monde la voit.

Il vivait dans le bucket Supabase `catalogue` jusqu'au 2 décembre, quand le
projet a été bloqué (stockage plein : 545 vieux paquets du dépôt APT).

Ce qui est publié n'est qu'une fiche par application — nom, description,
adresse du logo, et d'où elle s'installe vraiment (Flathub ou les dépôts
Debian). Aucune application n'est stockée chez nous, et aucun logo non plus :
seulement son adresse.

    python3 linux/tools/publier-catalogue.py --verifier        # une branche
    python3 linux/tools/publier-catalogue.py --sortie magasin.json  # main
"""
import concurrent.futures
import gzip
import json
import os
import re
import sys
import urllib.error
import urllib.request

# Les index de Debian, pour savoir si un paquet existe vraiment.
DEBIAN = "http://deb.debian.org/debian/dists/trixie"
SECTIONS = ("main", "contrib", "non-free")

# L'adresse que grenget, GrenPlace, le pont de l'interface et le site lisent.
EN_LIGNE = "https://github.com/Grenofar/grenOS/releases/download/depot-apt/magasin.json"
# L'appstream d'une application Flathub : 200 si elle existe, 404 si elle a
# ete retiree. C'est la seule reponse qui dise la verite sur le bouton
# « Installer » — son icone, elle, survit au paquet sur le CDN.
APPSTREAM = "https://flathub.org/api/v2/appstream/%s"
ICI = os.path.dirname(os.path.abspath(__file__))
SOURCE = os.path.join(ICI, "..", "data", "catalogue.json")
# Les dépôts d'ÉDITEURS (Claude Desktop, 20 novembre) : un paquet qui a ici
# son `<paquet>.list` ne vient pas de Debian, et c'est dans CE dépôt qu'on le
# cherche — sinon la publication refuserait une fiche juste.
DEPOTS = os.path.join(ICI, "..", "config", "includes.chroot", "usr", "share", "grenos", "depots")

# Les applications qu'on a retirées exprès. Sans cette liste, le contrôle
# ci-dessous refuserait à jamais toute suppression volontaire — il doit
# distinguer « on l'a enlevée » de « on l'a perdue ».
#
# Celles-ci viennent de la tâche 69c84239, publiée par accident depuis une
# branche le 24 septembre au soir. Six sont des outils en ligne de commande, et
# GrenPlace est une boutique à boutons « Installer » : cliquer sur `tree` ne
# montre rien. Les autres font double emploi ou ne servent plus guère.
# Les rayons, écrits une fois pour toutes. GrenPlace fabrique ses onglets à
# partir de ce que le catalogue contient : une fiche rangée dans « Systeme »
# sans accent ajoute un **deuxième** onglet à côté de « Système », et la
# personne se demande pourquoi ses applications sont coupées en deux. Un Coder
# l'a fait le 2026-09-25 sur trois fiches, et rien ne l'aurait vu.
RAYONS = {"Jeux", "Bureautique", "Création", "Internet", "Développement", "Système",
          # Ajouté le 2 octobre. Ollama n'est ni un paquet Debian ni un Flatpak
          # — vérifié dans les index de trixie et dans l'API de recherche de
          # Flathub, qui ne rend que des CLIENTS d'Ollama. Ce rayon porte donc
          # ce qui existe vraiment et fait tourner un modèle sur la machine.
          "Intelligence artificielle",
          # 22 décembre, Grenofar : « ajoute dans GrenPlace YouTube, Spotify ».
          # Ils se cachaient entre Internet et Création.
          "Musique et vidéo"}

RETIRES = {
    "gnome-calculator", "cheese", "xsane", "hardinfo",
    "inxi", "lm-sensors", "mc", "ncdu", "rsync", "tree",
    # 25 novembre, Grenofar : « enlève Opera et Opera GX de GrenPlace ». En
    # Flatpak, avec le compositeur, ils se déplacent à 3 images/s sur sa
    # RTX 5060, quoi qu'on règle (7139c3b). Opera GX est revenu le jour même,
    # depuis le dépôt d'Opera (source apt, opera-gx-stable) : seul Opera part.
    "opera",
}


def paquets_de_trixie():
    """Les noms de paquets que Debian publie vraiment, ou None si injoignable.

    Chaque index fait une vingtaine de mégaoctets : une coupure en cours de
    route arrive, et elle ne dit rien du catalogue. On réessaie trois fois,
    puis on rend None — « je n'ai pas pu vérifier » n'est pas « c'est faux »,
    et confondre les deux ferait rougir l'étape pour la panne de quelqu'un
    d'autre.
    """
    noms = set()
    for section in SECTIONS:
        adresse = f"{DEBIAN}/{section}/binary-amd64/Packages.gz"
        for essai in range(3):
            try:
                with urllib.request.urlopen(adresse, timeout=120) as reponse:
                    index = gzip.decompress(reponse.read()).decode("utf-8", "replace")
                break
            except (urllib.error.URLError, OSError, TimeoutError, EOFError) as souci:
                print(f"  {section} : {souci} (essai {essai + 1}/3)")
                index = None
        if index is None:
            return None
        noms.update(m.group(1) for m in re.finditer(r"^Package: (.*)$", index, re.M))
    return noms


def logo_repond(application):
    """Cette adresse de logo rend-elle bien une image ?

    Trois reponses : oui, non, ou muette. « Non » veut dire que l'adresse est
    fausse — 404 ou 410, il n'y a rien la-bas, et c'est notre faute. Tout le
    reste (403, 429, une panne, une coupure) est leur affaire ou celle du
    reseau : cela ne doit pas faire echouer une publication, sinon une
    limitation de debit chez Flathub nous priverait d'un catalogue neuf.
    """
    adresse = application.get("logo") or ""
    if not adresse:
        return application["slug"], "absent"
    requete = urllib.request.Request(adresse, method="HEAD",
                                     headers={"User-Agent": "grenOS"})
    try:
        with urllib.request.urlopen(requete, timeout=25) as reponse:
            return application["slug"], ("oui" if reponse.status == 200
                                         else f"muet ({reponse.status})")
    except urllib.error.HTTPError as souci:
        if souci.code in (404, 410):
            return application["slug"], f"non ({souci.code})"
        return application["slug"], f"muet ({souci.code})"
    except (urllib.error.URLError, OSError, TimeoutError):
        return application["slug"], "muet"


def flatpak_existe(application):
    """Cette fiche Flathub designe-t-elle encore une application ?

    LE LOGO NE REPOND PAS A CETTE QUESTION, et c'est la tout le sujet :
    `io.github.mimbrero.WhatsAppDesktop` a ete retire de Flathub, son
    appstream rend 404 — et son icone rend toujours 200, parce qu'un fichier
    laisse sur un CDN survit au paquet. Le controle des logos disait donc oui
    sur un bouton qui n'installait rien.

    Un paquet Debian absent fait deja echouer la publication. Le meme defaut
    du cote Flathub ne regardait personne, pour 86 fiches sur 99.

    Trois reponses, comme pour les logos : oui, non, ou muette. « Non » veut
    dire que Flathub nous dit lui-meme que cette application n'existe plus.
    Tout le reste — 403, 429, une coupure — est le reseau, pas le catalogue,
    et ne doit jamais priver quelqu'un d'un catalogue neuf.
    """
    if application["source"] != "flatpak":
        return application["slug"], "sans objet"
    requete = urllib.request.Request(
        APPSTREAM % application["identifiant"],
        headers={"User-Agent": "grenOS"})
    try:
        with urllib.request.urlopen(requete, timeout=25) as reponse:
            donnees = json.loads(reponse.read().decode("utf-8"))
    except urllib.error.HTTPError as souci:
        if souci.code in (404, 410):
            return application["slug"], f"non ({souci.code})"
        return application["slug"], f"muet ({souci.code})"
    except (urllib.error.URLError, OSError, ValueError, TimeoutError):
        return application["slug"], "muet"
    # Une reponse sans nom n'est pas une preuve d'absence : on ne l'a jamais
    # vue sur une application vivante, mais on ne l'a jamais vue sur une
    # application morte non plus. On la dit, on ne conclut pas.
    if not (donnees or {}).get("name"):
        return application["slug"], "muet (sans nom)"
    return application["slug"], "oui"


def rien_n_a_disparu(applications, public=EN_LIGNE):
    """Le catalogue a-t-il perdu une application en route ?

    Le 24 septembre, un Coder a **remplacé** les 29 fiches par 17 des siennes,
    alors que sa tâche disait de ne rien enlever. La CI est passée au vert :
    le fichier se lisait, et ses paquets existaient. Rien ne regardait ce qui
    avait disparu.

    On compare donc à ce qui est en ligne. Une boutique ne perd pas ses rayons
    par accident ; si un retrait est voulu, il s'écrit dans RETIRES, et cela se
    voit dans le diff.
    """
    try:
        with urllib.request.urlopen(public + "?frais=1", timeout=45) as reponse:
            enligne = json.loads(reponse.read().decode("utf-8"))
    except (urllib.error.URLError, OSError, ValueError, TimeoutError) as souci:
        print(f"catalogue en ligne injoignable ({souci}) : comparaison sautee")
        return

    avant = {a.get("slug") for a in enligne.get("applications", []) if a.get("slug")}
    apres = {a["slug"] for a in applications}
    perdues = sorted(avant - apres - RETIRES)
    if perdues:
        sys.exit("Ces applications etaient en ligne et ne sont plus dans le "
                 "catalogue : " + ", ".join(perdues) + ". Si le retrait est "
                 "voulu, ajoute-les a RETIRES dans ce fichier.")
    print(f"aucune application perdue ({len(avant)} en ligne, {len(apres)} ici)")


def paquet_chez_l_editeur(paquet):
    """Le dépôt d'éditeur de ce paquet le publie-t-il ? True, False, ou None (muet)."""
    with open(os.path.join(DEPOTS, paquet + ".list"), encoding="utf-8") as f:
        ligne = f.read().split("]", 1)[-1].split()
    adresse, suite = ligne[0].rstrip("/"), ligne[1]
    if suite.endswith("/"):
        # Un dépôt « plat » (`deb URL /`, celui de NVIDIA, 20 novembre) : pas
        # de dists/ ni de composant, l'index est à côté. La première version
        # de cette fonction l'ignorait et a planté la construction
        # (run 44736878111).
        index = f"{adresse}/{suite.strip('/')}/Packages.gz".replace("//Packages", "/Packages")
    else:
        index = f"{adresse}/dists/{suite}/{ligne[2]}/binary-amd64/Packages"
    for essai in range(3):
        try:
            with urllib.request.urlopen(index, timeout=60) as reponse:
                brut = reponse.read()
            if index.endswith(".gz"):
                brut = gzip.decompress(brut)
            texte = brut.decode("utf-8", "replace")
            return re.search(r"^Package: %s$" % re.escape(paquet), texte, re.M) is not None
        except (urllib.error.URLError, OSError, TimeoutError) as souci:
            print(f"  {index} : {souci} (essai {essai + 1}/3)")
    return None


def deb_chez_l_editeur(paquet):
    """L'adresse du .deb d'un éditeur SANS dépôt (Epic, 21 décembre) répond-elle
    par un paquet Debian ? Les 64 premiers octets suffisent : l'archive « ar »
    d'un .deb commence toujours par « !<arch> » puis « debian-binary ».
    True, False, ou None (muet). Le nom du paquet, lui, est vérifié à
    l'installation (grenos-depot-editeur)."""
    with open(os.path.join(DEPOTS, paquet + ".deb"), encoding="utf-8") as f:
        adresse = f.read().split()[0]
    if not adresse.startswith("https://"):
        return False
    for essai in range(3):
        try:
            demande = urllib.request.Request(adresse, headers={"Range": "bytes=0-63"})
            with urllib.request.urlopen(demande, timeout=60) as reponse:
                debut = reponse.read(64)
            return debut.startswith(b"!<arch>\n") and b"debian-binary" in debut
        except (urllib.error.URLError, OSError, TimeoutError) as souci:
            print(f"  {adresse} : {souci} (essai {essai + 1}/3)")
    return None


def verifier_aux_sources(applications):
    """Chaque fiche tient-elle devant la source qu'elle designe ?"""
    def chez(ext):
        return {a["identifiant"] for a in applications if a["source"] == "apt"
                and os.path.isfile(os.path.join(DEPOTS, a["identifiant"] + ext))}
    for paquet in sorted(chez(".deb")):
        verdict = deb_chez_l_editeur(paquet)
        if verdict is None:
            print(f"paquet d'editeur de {paquet} : injoignable, controle saute")
        elif not verdict:
            sys.exit(f"L'adresse de l'editeur ne donne pas de paquet {paquet} : le bouton Installer echouerait")
        else:
            print(f"paquet d'editeur : {paquet} existe")
    editeurs = sorted(chez(".list") | chez(".deb"))
    for paquet in sorted(chez(".list")):
        verdict = paquet_chez_l_editeur(paquet)
        if verdict is None:
            print(f"depot d'editeur de {paquet} : injoignable, controle saute")
        elif not verdict:
            sys.exit(f"Le depot de l'editeur ne publie pas {paquet} : le bouton Installer echouerait")
        else:
            print(f"depot d'editeur : {paquet} existe")
    voulus = sorted({a["identifiant"] for a in applications if a["source"] == "apt"} - set(editeurs))
    if voulus:
        reels = paquets_de_trixie()
        if reels is None:
            print("paquets Debian : les index sont injoignables, controle saute "
                  "(ce n'est pas un defaut du catalogue)")
        else:
            absents = [nom for nom in voulus if nom not in reels]
            print(f"paquets Debian : {len(voulus) - len(absents)}/{len(voulus)} "
                  f"existent dans trixie")
            if absents:
                sys.exit("Ces paquets n'existent pas dans trixie, "
                         "le bouton Installer echouerait : " + ", ".join(absents))

    flatpaks = [a for a in applications if a["source"] == "flatpak"]
    if flatpaks:
        with concurrent.futures.ThreadPoolExecutor(8) as reunion:
            dits = sorted(reunion.map(flatpak_existe, flatpaks))
        partis = [slug for slug, etat in dits if etat.startswith("non")]
        sourds = [f"{slug} {etat[4:]}".strip() for slug, etat in dits
                  if etat.startswith("muet")]
        print(f"applications Flathub : "
              f"{sum(1 for _, e in dits if e == 'oui')}/{len(dits)} existent")
        if sourds:
            print("  sans verdict (le reseau, pas le catalogue) : "
                  + ", ".join(sourds))
        if partis:
            sys.exit("Flathub ne connait plus ces applications, le bouton "
                     "Installer n'installerait rien : " + ", ".join(partis))

    with concurrent.futures.ThreadPoolExecutor(8) as reunion:
        reponses = sorted(reunion.map(logo_repond, applications))
    faux = [slug for slug, etat in reponses if etat.startswith("non")]
    muets = [f"{slug} {etat[4:]}".strip() for slug, etat in reponses
             if etat.startswith("muet")]
    absents = [slug for slug, etat in reponses if etat == "absent"]
    bons = sum(1 for _, etat in reponses if etat == "oui")
    print(f"logos : {bons}/{len(reponses)} repondent")
    for titre, liste in (("sans logo", absents), ("injoignables", muets)):
        if liste:
            print(f"  {titre} (tuile dessinee a la place) : {', '.join(liste)}")
    if faux:
        sys.exit("Ces adresses de logo ne menent nulle part : " + ", ".join(faux))


def main():
    # `--verifier` contrôle sans publier, et sans avoir besoin d'aucune clé.
    #
    # Le magasin des vraies machines n'appartient pas à une branche. Le
    # 24 septembre à 19h38, la construction d'une branche d'agent a remplacé
    # nos 29 applications par 17 autres, que personne n'avait relues. Vérifier
    # depuis une branche est utile ; publier ne l'est pas.
    verifier_seulement = "--verifier" in sys.argv[1:]
    sortie = None
    if "--sortie" in sys.argv[1:]:
        position = sys.argv.index("--sortie")
        if position + 1 >= len(sys.argv):
            sys.exit("--sortie demande un nom de fichier.")
        sortie = sys.argv[position + 1]
    if not verifier_seulement and not sortie:
        sys.exit("Dis --verifier (une branche) ou --sortie <fichier> (main).")

    with open(SOURCE, encoding="utf-8") as fichier:
        catalogue = json.load(fichier)
    applications = catalogue.get("applications", [])
    print(f"{len(applications)} applications dans le catalogue")

    # Un catalogue mal formé mettrait un magasin vide entre les mains de tout
    # le monde : on vérifie chaque fiche avant de publier.
    vus = set()
    for application in applications:
        for champ in ("slug", "nom", "rayon", "description", "source", "identifiant"):
            if not application.get(champ):
                sys.exit(f"Fiche incomplète : {application.get('slug', '?')} sans {champ}")
        if application["source"] not in ("flatpak", "apt"):
            sys.exit(f"Source inconnue pour {application['slug']} : {application['source']}")
        if application["rayon"] not in RAYONS:
            sys.exit(f"Rayon inconnu pour {application['slug']} : « {application['rayon']} ». "
                     f"Les rayons sont " + ", ".join(sorted(RAYONS)) +
                     " — un accent oublié ajoute un onglet en double dans le magasin.")
        if application["slug"] in vus:
            sys.exit(f"Deux fiches portent le même nom court : {application['slug']}")
        vus.add(application["slug"])
        cle_source = (application["source"], application["identifiant"])
        if cle_source in vus:
            sys.exit(f"Deux fiches installent la même chose : {application['identifiant']}")
        vus.add(cle_source)

    # Puis on interroge les sources elles-mêmes. Une fiche peut être bien
    # formée et pourtant désigner un paquet qui n'existe pas.
    verifier_aux_sources(applications)
    rien_n_a_disparu(applications)

    if verifier_seulement:
        print("catalogue verifie, rien n'a ete publie (ce n'est pas la branche main)")
        return 0

    with open(sortie, "w", encoding="utf-8") as fichier:
        json.dump(catalogue, fichier, ensure_ascii=False, indent=1)
    print(f"catalogue verifie, ecrit dans {sortie} : la CI le publie a {EN_LIGNE}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
