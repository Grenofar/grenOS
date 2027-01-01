#!/usr/bin/env python3
"""Le dépôt tient-il quand GitHub tombe au milieu ? Un faux GitHub, en mémoire sur
le disque, qui échoue quand on le lui demande — et à CHAQUE geste, tour à tour.

Ce qui doit rester vrai à tout instant : un fichier que les machines lisent est
soit l'ancien entier, soit le neuf entier. Il ne manque que le temps d'un
changement de nom, et la relance répare."""
import hashlib
import json
import os
import subprocess
import sys
import tempfile

ICI = os.path.dirname(os.path.abspath(__file__))
SCRIPT = os.path.join(ICI, "deposer-release.py")
FAUX = r'''
import hashlib, json, os, sys
E = os.environ["FAUX_ETAT"]
s = json.load(open(E)); a = sys.argv[1:]
s["n"] += 1
ecrit = a[:2] == ["release", "upload"] or "-X" in a
if ecrit: s["ecritures"] += 1
# avant : rien n'est fait. apres : c'est fait, mais GitHub répond quand même 500.
panne = s["pannes"].get(str(s["ecritures"])) if ecrit else None
if panne: del s["pannes"][str(s["ecritures"])]
def finir(code=0, dire=""):
    json.dump(s, open(E, "w"))
    if dire: print(dire, file=sys.stderr if code else sys.stdout)
    sys.exit(code)
if panne == "avant" or s.get("mort"): finir(1, "HTTP 500 (https://api.github.com/…)")
if a[:2] == ["release", "upload"]:
    assert "--clobber" not in a, "l'ancien partirait avant que le neuf arrive"
    f = a[3]; nom = os.path.basename(f); d = open(f, "rb").read()
    if nom in s["la"]: finir(1, "asset under the same name already exists")
    if panne == "coupe": d = d[:-1]
    s["id"] += 1
    s["la"][nom] = {"id": s["id"], "name": nom, "state": "uploaded", "size": len(d), "digest": "sha256:" + hashlib.sha256(d).hexdigest()}
elif "DELETE" in a:
    i = int(a[-1].rsplit("/", 1)[1]); noms = [n for n, v in s["la"].items() if v["id"] == i]
    if not noms: finir(1, "HTTP 404")
    del s["la"][noms[0]]
elif "PATCH" in a:
    i = int([x for x in a if "/assets/" in x][0].rsplit("/", 1)[1]); neuf = a[-1].split("=", 1)[1]
    if neuf in s["la"]: finir(1, "HTTP 422 already_exists")
    vieux = [n for n, v in s["la"].items() if v["id"] == i][0]
    s["la"][neuf] = dict(s["la"].pop(vieux), name=neuf)
else:
    finir(0, json.dumps({"assets": list(s["la"].values())}))
s["trous"] = max(s["trous"], sum(n not in s["la"] for n in s["lus"]))
finir(1, "HTTP 500") if panne == "apres" else finir()
'''


def jouer(dossier, pannes, mort=False, avant=None):
    """(code, état) après un dépôt de trois fichiers, par-dessus les anciens."""
    etat = os.path.join(dossier, "etat.json")
    faux = os.path.join(dossier, "gh.py")
    with open(faux, "w", encoding="utf-8") as f:
        f.write(FAUX)
    chemins = []
    for nom in ("paquet.deb", "Packages", "InRelease"):
        c = os.path.join(dossier, nom)
        with open(c, "w", encoding="utf-8") as f:
            f.write(f"neuf {nom}")
        chemins.append(c)
    vieux = avant if avant is not None else {
        n: {"id": i, "name": n, "state": "uploaded", "size": 5, "digest": "sha256:vieux"} for i, n in enumerate(["Packages", "InRelease", "autre.deb"], 1)}
    with open(etat, "w", encoding="utf-8") as f:
        json.dump({"la": vieux, "id": 100, "n": 0, "ecritures": 0, "pannes": pannes, "mort": mort, "trous": 0, "lus": ["Packages", "InRelease"]}, f)
    r = subprocess.run([sys.executable, SCRIPT, "depot-apt", *chemins], capture_output=True, text=True, encoding="utf-8",
                       env={**os.environ, "GRENOS_GH": f"{sys.executable} {faux}", "GRENOS_PAUSE": "0", "GH_REPO": "x/y", "FAUX_ETAT": etat})
    with open(etat, encoding="utf-8") as f:
        return r.returncode, json.load(f), r.stdout + r.stderr


def bon(etat):
    return all(etat["la"].get(n, {}).get("digest") == "sha256:" + hashlib.sha256(f"neuf {n}".encode()).hexdigest()
               for n in ("paquet.deb", "Packages", "InRelease")) and not any(n.endswith(".neuf") for n in etat["la"])


cas = fautes = 0


def juste(nom, vrai, detail=""):
    global cas, fautes
    cas += 1
    fautes += not vrai
    print(("  [ok] " if vrai else "  [FAUTE] ") + nom + ("" if vrai else f"\n{detail}"))


with tempfile.TemporaryDirectory() as d:
    code, e, dit = jouer(d, {})
    juste("un dépôt ordinaire", code == 0 and bon(e), dit)
    juste("jamais deux fichiers absents à la fois", e["trous"] <= 1, str(e["trous"]))
    juste("ce qu'on n'a pas donné ne bouge pas", "autre.deb" in e["la"])
    total = e["ecritures"]
    for sorte in ("avant", "apres", "coupe"):
        rates = []
        for n in range(1, total + 1):
            code, e, dit = jouer(d, {str(n): sorte})
            if code != 0 or not bon(e) or e["trous"] > 1:
                rates.append(f"geste {n} : code {code}\n{dit}")
        juste(f"GitHub tombe « {sorte} », à chacun des {total} gestes : tout arrive", not rates, "\n".join(rates[:2]))
    code, e, dit = jouer(d, {str(n): "avant" for n in range(1, 7)})
    juste("six pannes de suite : il tient", code == 0 and bon(e), dit)
    code, e, dit = jouer(d, {}, mort=True)
    juste("GitHub mort : il le dit, et n'a RIEN enlevé", code == 1 and "::error::" in dit and {"Packages", "InRelease"} <= set(e["la"]), dit)
    # La Release telle que la panne du 1er janvier l'a laissée.
    troue = {"Packages": {"id": 1, "name": "Packages", "state": "uploaded", "size": 5, "digest": "sha256:vieux"},
             "InRelease.neuf": {"id": 2, "name": "InRelease.neuf", "state": "starter", "size": 0, "digest": None}}
    code, e, dit = jouer(d, {}, avant=troue)
    juste("une Release déjà trouée est réparée", code == 0 and bon(e), dit)
    n0 = e["ecritures"]
    code, e, dit = jouer(d, {}, avant=e["la"])
    juste("relancé, il n'envoie rien pour rien", code == 0 and e["ecritures"] == 0 and n0 > 0, dit)
r = subprocess.run([sys.executable, SCRIPT, "x", "/n/existe/pas"], capture_output=True, text=True, env={**os.environ, "GRENOS_GH": "false"})
juste("un fichier absent : rien n'est déposé", r.returncode == 1)
print(f"{cas} cas, {fautes} faute(s)")
sys.exit(1 if fautes else 0)
