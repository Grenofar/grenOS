#!/usr/bin/env python3
"""La passerelle : une dernière version sur Supabase, qui fait passer les
machines sur GitHub.

Grenofar, le 2 décembre : « vide Supabase, mets juste pour mettre les maj à
jour depuis GitHub […] fais un nouveau paquet de mise à jour dans Supabase,
comme ça quand j'installerai, ensuite les prochaines mises à jour se feront
depuis GitHub ».

LE PROBLÈME. Le dépôt des mises à jour a quitté Supabase (bloqué : 545 vieux
paquets, 2,3 Go pour 1 Go) pour la pré-version GitHub `depot-apt`, signée par
une clé neuve. Une machine installée avant lit encore Supabase et ne fait
confiance qu'à l'ANCIENNE clé, enfermée dans le bucket privé `signing` : elle
ne verra jamais GitHub toute seule.

LA PASSERELLE. Dès que Supabase répond de nouveau (prochain cycle de
facturation, ou offre payante), ce script :
  1. prend les derniers paquets publiés sur GitHub — ceux qui emportent la
     nouvelle clé (/usr/share/grenos/grenos-apt.gpg) et dont appliquer-systeme
     rebranche la source sur GitHub ;
  2. en fait un dépôt à l'ANCIENNE forme (dists/…, pool/…), signé par
     l'ANCIENNE clé — la seule que ces machines acceptent ;
  3. VIDE le bucket `apt` de tous ses vieux paquets, et y dépose ce dépôt-là ;
  4. pose `passerelle.json` : la passerelle est faite, on n'y revient plus.

Une machine qui se met à jour reçoit donc cette version, qui la fait passer
sur GitHub ; les suivantes viennent de GitHub. Tant que Supabase répond 402,
le script ne fait RIEN et sort en 0 : la CI qui le lance toutes les six heures
reste verte, et réessaiera.

    python3 linux/tools/passerelle-supabase.py            # pour de vrai
    python3 linux/tools/passerelle-supabase.py --a-blanc  # dit ce qu'il ferait
    python3 linux/tools/passerelle-supabase.py --essai    # sans réseau
"""
import datetime
import json
import os
import subprocess
import sys
import tempfile
import urllib.error
import urllib.request

ICI = os.path.dirname(os.path.abspath(__file__))
GITHUB = "https://github.com/Grenofar/grenOS/releases/download/depot-apt"
BUCKET = "apt"
POOL = "pool/main/g/grenos-desktop/"
DOSSIERS = ("", "dists/stable/", "dists/stable/main/binary-amd64/", POOL)
TEMOIN = "passerelle.json"
SIGNE_GITHUB = "releases/download/depot-apt"


# ---- Ce qui se décide sans réseau --------------------------------------------------
def paquets(texte):
    """Les entrées d'un fichier Packages : [{Package, Version, Filename}]."""
    entrees = []
    for bloc in texte.split("\n\n"):
        champs = {}
        for ligne in bloc.splitlines():
            if ":" in ligne and not ligne.startswith(" "):
                cle, _sep, valeur = ligne.partition(":")
                champs[cle.strip()] = valeur.strip()
        if champs.get("Package") and champs.get("Filename"):
            entrees.append(champs)
    return entrees


def nom_de_fichier(entree):
    return entree["Filename"].rsplit("/", 1)[-1]


def a_effacer(existants, gardes):
    """Les chemins du bucket à effacer : tous les .deb du pool qui ne sont pas
    ceux de la passerelle. L'index, les clés et les nouveautés sont remplacés,
    pas effacés ; un nom inattendu hors du pool ne bouge pas."""
    gardes = {POOL + n for n in gardes}
    return sorted(c for c in existants if c.startswith(POOL) and c.endswith(".deb") and c not in gardes)


def lots(liste, taille=900):
    """L'API Storage efface au plus 1000 objets par appel."""
    return [liste[i:i + taille] for i in range(0, len(liste), taille)]


# ---- Le réseau ------------------------------------------------------------------------
class Supabase:
    def __init__(self, url, cle):
        self.url, self.cle = url.rstrip("/"), cle

    def appel(self, methode, chemin, corps=None, entetes=None, authentifie=True):
        requete = urllib.request.Request(self.url + chemin, method=methode, data=corps)
        if authentifie:
            requete.add_header("Authorization", "Bearer " + self.cle)
        for cle, valeur in (entetes or {}).items():
            requete.add_header(cle, valeur)
        try:
            with urllib.request.urlopen(requete, timeout=120) as reponse:
                return reponse.status, reponse.read()
        except urllib.error.HTTPError as souci:
            return souci.code, souci.read()

    def bloque(self):
        statut, _ = self.appel("GET", f"/storage/v1/object/public/{BUCKET}/dists/stable/Release",
                               authentifie=False)
        return statut == 402

    def lister(self):
        """Tous les fichiers du bucket, dans les dossiers qu'on connaît."""
        fichiers = []
        for dossier in DOSSIERS:
            decalage = 0
            while True:
                corps = json.dumps({"prefix": dossier, "limit": 1000, "offset": decalage}).encode()
                statut, brut = self.appel("POST", f"/storage/v1/object/list/{BUCKET}", corps,
                                          {"Content-Type": "application/json"})
                if statut != 200:
                    raise RuntimeError(f"liste de {dossier or '/'} refusée ({statut}) : {brut[:200]!r}")
                page = json.loads(brut)
                # Un « dossier » revient sans id : ce n'est pas un fichier.
                fichiers += [dossier + o["name"] for o in page if o.get("id")]
                if len(page) < 1000:
                    break
                decalage += 1000
        return fichiers

    def effacer(self, chemins):
        for lot in lots(chemins):
            statut, brut = self.appel("DELETE", f"/storage/v1/object/{BUCKET}",
                                      json.dumps({"prefixes": lot}).encode(),
                                      {"Content-Type": "application/json"})
            if statut != 200:
                raise RuntimeError(f"effacement refusé ({statut}) : {brut[:200]!r}")

    def deposer(self, chemin, contenu, type_mime):
        statut, brut = self.appel("POST", f"/storage/v1/object/{BUCKET}/{chemin}", contenu,
                                  {"Content-Type": type_mime, "x-upsert": "true",
                                   "Cache-Control": "max-age=60"})
        if statut not in (200, 201):
            raise RuntimeError(f"dépôt de {chemin} refusé ({statut}) : {brut[:200]!r}")


def telecharger(adresse):
    requete = urllib.request.Request(adresse, headers={"User-Agent": "grenos-passerelle"})
    with urllib.request.urlopen(requete, timeout=300) as reponse:  # suit les redirections de GitHub
        return reponse.read()


def empreintes(octets):
    """Les empreintes OpenPGP d'une clé publique (en octets)."""
    if not octets:
        return set()
    with tempfile.TemporaryDirectory() as maison:
        fichier = os.path.join(maison, "cle.gpg")
        with open(fichier, "wb") as f:
            f.write(octets)
        fin = subprocess.run(["gpg", "--batch", "--with-colons", "--show-keys", fichier],
                             capture_output=True, text=True, env=dict(os.environ, GNUPGHOME=maison))
    return {l.split(":")[9] for l in fin.stdout.splitlines() if l.startswith("fpr:")}


def contenu_du_paquet(deb, chemin):
    """Le contenu d'un fichier dans un .deb, ou None."""
    fin = subprocess.run(f"dpkg-deb --fsys-tarfile '{deb}' | tar -xOf - '{chemin}'", shell=True,
                         capture_output=True)
    return fin.stdout if fin.returncode == 0 else None


# ---- La passerelle -----------------------------------------------------------------
def passerelle(a_blanc=False):
    url = os.environ.get("SUPABASE_URL") or "https://tpqzhzuoyqpfairatdrw.supabase.co"
    cle = os.environ.get("SUPABASE_SERVICE_ROLE_KEY", "")
    if not cle:
        print("passerelle : pas de SUPABASE_SERVICE_ROLE_KEY, rien a faire")
        return 0
    s = Supabase(url, cle)

    if s.bloque():
        print("passerelle : Supabase est encore bloque (HTTP 402) — on reessaiera")
        return 0

    statut, brut = s.appel("GET", f"/storage/v1/object/public/{BUCKET}/{TEMOIN}", authentifie=False)
    if statut == 200:
        print(f"passerelle : deja faite ({brut.decode('utf-8', 'replace').strip()})")
        return 0

    # 1. Les derniers paquets de GitHub, qui savent faire passer une machine.
    index = paquets(telecharger(GITHUB + "/Packages").decode("utf-8"))
    if not index:
        raise RuntimeError("le depot GitHub n'annonce aucun paquet")
    cle_github = telecharger(GITHUB + "/grenos-apt.gpg")
    with tempfile.TemporaryDirectory() as dossier:
        debs = []
        for entree in index:
            chemin = os.path.join(dossier, nom_de_fichier(entree))
            with open(chemin, "wb") as f:
                f.write(telecharger(GITHUB + "/" + nom_de_fichier(entree)))
            debs.append(chemin)
            print(f"passerelle : {entree['Package']} {entree['Version']} recupere depuis GitHub")
        livree = [contenu_du_paquet(d, "./usr/share/grenos/grenos-apt.gpg") for d in debs]
        script = [contenu_du_paquet(d, "./usr/lib/grenos/appliquer-systeme") for d in debs]
        attendue = empreintes(cle_github)
        if not attendue or not any(attendue <= empreintes(c) for c in livree):
            raise RuntimeError("aucun paquet n'emporte la cle du depot GitHub : il ne ferait passer personne")
        if not any(sc and SIGNE_GITHUB.encode() in sc for sc in script):
            raise RuntimeError("appliquer-systeme ne rebranche pas la source sur GitHub dans ces paquets")

        # 2. L'ancienne clé, et l'ancienne forme du dépôt.
        statut, ancienne = s.appel("GET", "/storage/v1/object/signing/apt-signing.asc")
        if statut != 200:
            raise RuntimeError(f"l'ancienne cle est illisible ({statut}) : sans elle, aucune machine n'accepterait la passerelle")
        cle_ancienne = os.path.join(dossier, "ancienne.asc")
        with open(cle_ancienne, "wb") as f:
            f.write(ancienne)
        depot = os.path.join(dossier, "depot")
        subprocess.run(["sh", os.path.join(ICI, "make-apt-repo.sh"), depot] + debs, check=True,
                       env=dict(os.environ, APT_ARBORESCENCE="1", APT_SECRET_KEY=cle_ancienne),
                       stdout=subprocess.DEVNULL)
        os.unlink(cle_ancienne)
        a_deposer = []
        for racine, _d, fichiers in os.walk(depot):
            for nom in fichiers:
                complet = os.path.join(racine, nom)
                a_deposer.append(os.path.relpath(complet, depot))
        # Les paquets d'abord, l'index ensuite.
        a_deposer.sort(key=lambda c: (not c.endswith(".deb"), c))

        # 3. Vider le bucket de ses vieux paquets, puis déposer.
        existants = s.lister()
        vieux = a_effacer(existants, [nom_de_fichier(e) for e in index])
        print(f"passerelle : {len(existants)} fichiers dans le bucket, {len(vieux)} vieux paquets a effacer")
        if a_blanc:
            print("passerelle : a blanc — rien n'a ete efface ni depose")
            for c in a_deposer:
                print("  deposerait", c)
            return 0
        s.effacer(vieux)
        types = {".deb": "application/vnd.debian.binary-package", ".gz": "application/gzip",
                 ".json": "application/json", ".gpg": "application/pgp-keys", ".asc": "application/pgp-keys"}
        for chemin in a_deposer:
            with open(os.path.join(depot, chemin), "rb") as f:
                s.deposer(chemin, f.read(), types.get(os.path.splitext(chemin)[1], "text/plain"))
            print("  depose", chemin)

        # 4. Relire, puis poser le témoin.
        # Par la route authentifiée : l'adresse publique passe par un cache.
        statut, relu = s.appel("GET", f"/storage/v1/object/{BUCKET}/dists/stable/InRelease")
        with open(os.path.join(depot, "dists/stable/InRelease"), "rb") as f:
            if statut != 200 or relu != f.read():
                raise RuntimeError(f"l'index relu ne correspond pas ({statut})")
        temoin = {"version": index[0]["Version"],
                  "date": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
                  "suite": GITHUB}
        s.deposer(TEMOIN, json.dumps(temoin).encode(), "application/json")
    print(f"passerelle : faite — {len(vieux)} vieux paquets effaces, version {temoin['version']} publiee")
    return 0


def essai():
    fautes = []

    def cas(vrai, quoi):
        if not vrai:
            fautes.append(quoi)
            print(f"  ✗ {quoi}")

    texte = ("Package: grenos-desktop\nVersion: 1.0.202612021900\nFilename: ./grenos-desktop_1.0.202612021900_all.deb\n"
             "Size: 1\n\nPackage: grenos-systeme\nVersion: 1.0.202612021900\n"
             "Filename: ./grenos-systeme_1.0.202612021900_all.deb\nDescription: x\n continuation: pas un champ\n\n")
    p = paquets(texte)
    cas([e["Package"] for e in p] == ["grenos-desktop", "grenos-systeme"], "les deux paquets de l'index GitHub")
    cas([nom_de_fichier(e) for e in p] == ["grenos-desktop_1.0.202612021900_all.deb",
                                           "grenos-systeme_1.0.202612021900_all.deb"], "le nom de fichier, sans « ./ »")
    cas(paquets("") == [] and paquets("Package: x\n") == [], "un index vide ou sans Filename : rien")
    existants = [POOL + "grenos-desktop_1.0.202609181200_all.deb", POOL + "grenos-desktop_1.0.202612021900_all.deb",
                 POOL + "lisez-moi.txt", "dists/stable/InRelease", "nouveautes.json", "grenos-apt.gpg",
                 "autre/chose.deb"]
    r = a_effacer(existants, ["grenos-desktop_1.0.202612021900_all.deb"])
    cas(r == [POOL + "grenos-desktop_1.0.202609181200_all.deb"], "seuls les vieux .deb du pool partent")
    cas(not any(x in r for x in ("dists/stable/InRelease", "nouveautes.json", "grenos-apt.gpg", "autre/chose.deb")),
        "l'index, les clés, les nouveautés et un nom inattendu restent")
    cas(a_effacer([], ["x"]) == [], "un bucket vide : rien à effacer")
    cas([len(l) for l in lots(list(range(2100)))] == [900, 900, 300], "par lots de 900 (l'API en prend 1000)")
    print(f"passerelle : {7 - len(fautes)} cas sur 7 justes")
    return 1 if fautes else 0


if __name__ == "__main__":
    if "--essai" in sys.argv[1:]:
        sys.exit(essai())
    try:
        sys.exit(passerelle(a_blanc="--a-blanc" in sys.argv[1:]))
    except (RuntimeError, urllib.error.URLError, OSError, subprocess.CalledProcessError) as souci:
        print(f"::error::passerelle : {souci}")
        sys.exit(1)
