#!/usr/bin/env python3
"""elaguer-depot.py contre un faux Supabase, sans réseau (2 décembre).

    python3 linux/tools/essai-elaguer-depot.py

Le 2 décembre, le bucket `apt` portait 286 versions de grenOS (2,3 Go) pour
un stockage gratuit de 1 Go, et Supabase répondait 402 à tout : plus aucune
mise à jour possible. Ici, un faux service de stockage (liste, lecture,
effacement, et le 402 du projet bloqué) porte le même dépôt, et on vérifie ce
qui part et ce qui reste — surtout ce qui ne doit JAMAIS partir.
"""
import contextlib
import importlib.util
import io
import json
import os
import sys
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

sys.dont_write_bytecode = True
ICI = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("elaguer_depot", os.path.join(ICI, "elaguer-depot.py"))
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)

FAUTES = 0
CAS = 0


def verifier(vrai, texte):
    global FAUTES, CAS
    CAS += 1
    if vrai:
        print(f"  [ok] {texte}")
    else:
        print(f"  [FAUTE] {texte}")
        FAUTES += 1


CLE = "cle-de-service-pour-l-essai"
DOSSIER = "pool/main/g/grenos-desktop"
ETAT = {"objets": {}, "bloque": False, "requetes": [], "lots": [], "sans_cle": 0}


class FauxStockage(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def repondre(self, code, corps):
        donnees = corps if isinstance(corps, bytes) else json.dumps(corps).encode()
        self.send_response(code)
        self.send_header("content-length", str(len(donnees)))
        self.end_headers()
        self.wfile.write(donnees)

    def corps(self):
        return json.loads(self.rfile.read(int(self.headers.get("content-length") or 0)) or b"null")

    def garde(self):
        ETAT["requetes"].append((self.command, self.path))
        if self.headers.get("Authorization") != "Bearer " + CLE:
            ETAT["sans_cle"] += 1
            self.repondre(401, {"message": "pas de clé"})
            return False
        if ETAT["bloque"]:
            self.repondre(402, {"message": "Service for this project is restricted due to the following "
                                           "violations: exceed_storage_size_quota."})
            return False
        return True

    def do_GET(self):
        if not self.garde():
            return
        chemin = self.path.split("/storage/v1/object/apt/", 1)[-1]
        if chemin in ETAT["objets"]:
            self.repondre(200, ETAT["objets"][chemin]["contenu"])
        else:
            self.repondre(400, {"message": "Object not found"})

    def do_POST(self):
        if not self.garde():
            return
        q = self.corps()
        prefixe, debut, nombre = q["prefix"], q["offset"], q["limit"]
        noms = sorted(n for n in ETAT["objets"] if n.startswith(prefixe))
        page = []
        for n in noms[debut:debut + nombre]:
            reste = n[len(prefixe):]
            if "/" in reste:
                page.append({"name": reste.split("/")[0], "id": None, "metadata": None})
            else:
                o = ETAT["objets"][n]
                page.append({"name": reste, "id": "id-" + n, "updated_at": o["date"],
                             "metadata": {"size": len(o["contenu"]) if o["taille"] is None else o["taille"]}})
        self.repondre(200, page)

    def do_DELETE(self):
        if not self.garde():
            return
        lot = self.corps()["prefixes"]
        ETAT["lots"].append(len(lot))
        effaces = [{"name": n} for n in lot if ETAT["objets"].pop(n, None) is not None]
        self.repondre(200, effaces)


serveur = ThreadingHTTPServer(("127.0.0.1", 0), FauxStockage)
threading.Thread(target=serveur.serve_forever, daemon=True).start()
os.environ["SUPABASE_URL"] = "http://127.0.0.1:%d" % serveur.server_address[1]


def deb(nom, v):
    return "%s/%s_%s_all.deb" % (DOSSIER, nom, v)


def v_(i):
    """La i-ème publication : 1.0.2026MMJJHHMM, dans l'ordre."""
    return "1.0.2026%08d" % (9180440 + i * 37)


def date_(i):
    """Les dates de dépôt sont mélangées exprès : seul le numéro de version
    doit décider de ce qui est récent."""
    return "2026-11-%02dT00:00:00Z" % (1 + (i * 7) % 28)


def poser(versions=286, annoncees=None, bloque=False, extra=None, sans_index=False):
    """Le bucket du 2 décembre : `versions` publications, l'index sur la dernière."""
    ETAT.update(objets={}, bloque=bloque, requetes=[], lots=[], sans_cle=0)
    for i in range(versions):
        ETAT["objets"][deb("grenos-desktop", v_(i))] = {"contenu": b"d", "taille": 8_600_000, "date": date_(i)}
        ETAT["objets"][deb("grenos-systeme", v_(i))] = {"contenu": b"s", "taille": 2_000, "date": date_(i)}
    for petit in ("dists/stable/InRelease", "dists/stable/Release", "grenos-apt.gpg", "nouveautes.json"):
        ETAT["objets"][petit] = {"contenu": b"x", "taille": None, "date": date_(versions)}
    for n in extra or ():
        ETAT["objets"][n] = {"contenu": b"x", "taille": 10, "date": date_(0)}
    if annoncees is None:
        annoncees = [versions - 1]
    index = "".join("Package: %s\nVersion: %s\nFilename: %s\n\n" % (p, v_(i), deb(p, v_(i)))
                    for i in annoncees for p in ("grenos-desktop", "grenos-systeme"))
    if not sans_index:
        ETAT["objets"][m.INDEX] = {"contenu": index.encode(), "taille": None, "date": date_(versions)}
    return index


def lancer(*arguments, cle=CLE):
    os.environ["SUPABASE_SERVICE_ROLE_KEY"] = cle
    sortie = io.StringIO()
    with contextlib.redirect_stdout(sortie):
        code = m.main(list(arguments))
    return code, sortie.getvalue()


def debs():
    return sorted(n for n in ETAT["objets"] if n.endswith(".deb"))


print("le bucket du 2 décembre (286 versions, 2,3 Go) :")
poser()
code, texte = lancer()
verifier(code == 0, "le ménage se fait (code %d)" % code)
verifier(debs() == sorted([deb(p, v_(i)) for i in (284, 285) for p in ("grenos-desktop", "grenos-systeme")]),
         "il reste la version annoncée et celle d'avant (4 paquets)")
verifier("2443.0 Mo libérés" in texte and "il reste 17.2 Mo" in texte, "2,44 Go libérés, 17 Mo restants : sous le 1 Go gratuit")
verifier(all(n <= 1000 for n in ETAT["lots"]) and len(ETAT["lots"]) == 2, "effacé par lots de 1000 au plus (%s)" % ETAT["lots"])
verifier(all(n in ETAT["objets"] for n in ("dists/stable/InRelease", "nouveautes.json", "grenos-apt.gpg", m.INDEX)),
         "l'index, la signature, la clé et les nouveautés restent")
code, texte = lancer()
verifier(code == 0 and "rien à effacer" in texte and not ETAT["lots"][2:], "relancé aussitôt : rien à effacer")

print("ce qui ne part jamais :")
poser(versions=10, annoncees=[3])
lancer()
verifier(deb("grenos-desktop", v_(3)) in ETAT["objets"], "une version plus ancienne que l'index annonce (retour en arrière) reste")
verifier(deb("grenos-desktop", v_(9)) in ETAT["objets"] and deb("grenos-desktop", v_(8)) in ETAT["objets"],
         "les deux plus récentes restent aussi")
verifier(len(debs()) == 6, "3 versions gardées, 7 effacées (%d paquets restent)" % len(debs()))
poser(versions=10, extra=[DOSSIER + "/LISEZMOI.txt", DOSSIER + "/vieux/grenos-desktop_0.1_all.deb"])
lancer()
verifier(DOSSIER + "/LISEZMOI.txt" in ETAT["objets"], "un fichier qui n'est pas un .deb reste")
verifier(DOSSIER + "/vieux/grenos-desktop_0.1_all.deb" in ETAT["objets"], "un sous-dossier n'est pas touché")
poser(versions=10)
lancer("--garder", "0")
verifier(len(debs()) == 2, "--garder 0 : seule la version annoncée reste")

print("les refus, où rien n'est effacé :")
poser(versions=10, annoncees=[])
code, texte = lancer()
verifier(code == 1 and len(debs()) == 20 and "aucun paquet" in texte, "l'index n'annonce rien")
poser(versions=10, sans_index=True)
code, texte = lancer()
verifier(code == 1 and len(debs()) == 20, "l'index est introuvable")
poser(versions=10)
del ETAT["objets"][deb("grenos-desktop", v_(9))]
code, texte = lancer()
verifier(code == 1 and len(debs()) == 19 and "absent" in texte, "l'index annonce un paquet que le bucket n'a plus")
poser(versions=10)
code, texte = lancer("--essai")
verifier(code == 0 and len(debs()) == 20 and not ETAT["lots"] and "seraient effacés" in texte,
         "--essai : le plan est dit, rien n'est effacé")
poser(versions=10)
code, texte = lancer(cle="")
verifier(code == 2 and not ETAT["requetes"], "sans clé de service : aucune requête")
poser(versions=10, bloque=True)
code, texte = lancer()
verifier(code == 3 and len(debs()) == 20 and "402" in texte and "Pro" in texte
         and "::warning::" in texte and "::error::" not in texte,
         "projet bloqué (402) : code 3, un avertissement qui dit comment en sortir")
verifier(ETAT["sans_cle"] == 0, "chaque requête porte la clé")

print("dans la CI, l'index qu'on vient de publier :")
index = poser(versions=10)
with tempfile.NamedTemporaryFile("w", suffix="Packages", delete=False) as f:
    f.write(index)
code, texte = lancer("--packages", f.name)
os.unlink(f.name)
verifier(code == 0 and len(debs()) == 4, "--packages lit le fichier local")
verifier(not any(c == "GET" for c, _ in ETAT["requetes"]), "et ne relit pas l'index en ligne")

print("plus de 1000 fichiers dans le dossier :")
poser(versions=700)
lancer()
verifier(len(debs()) == 4, "la liste est lue page par page : 1400 paquets vus, 1396 effacés")

serveur.shutdown()
print()
if FAUTES:
    print(f"{FAUTES} faute(s) sur {CAS} cas")
    sys.exit(1)
print(f"{CAS} cas, tous justes")
