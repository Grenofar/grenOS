#!/usr/bin/env python3
"""grenos-mcp tape juste sur un clavier AZERTY, sans X ni clavier (2 décembre).

    python3 linux/tools/essai-mcp-clavier.py

Le 2 décembre, « sitemap.xml » tapé par Claude dans Opera est arrivé
« site;qp<x ». xdotool choisit ses touches dans la carte du clavier maître
(celle du dernier clavier utilisé, le vrai, français) et les envoie par le
clavier virtuel XTEST, resté américain : la touche du « m » français se lit
« ; » en américain.

Ici, un faux `xkbcomp` lit et pose les cartes des claviers (un fichier par
clavier), un faux `xdotool` fait ce que fait X : il choisit les touches dans
la carte du maître, les fait lire par celle du clavier virtuel, et le maître
prend ensuite la carte du virtuel. Quand les deux cartes diffèrent, le texte
arrive brouillé exactement comme sur le vrai PC (table relevée le 2 décembre
sur les vraies cartes fr et us, xkbcomp + libxkbcommon).

Ce que seul le vrai PC peut dire : que X accepte la carte posée sur le
clavier virtuel, et que l'application lit bien ce qui arrive.
"""
import json
import os
import re
import subprocess
import sys
import tempfile

ICI = os.path.dirname(os.path.abspath(__file__))
# grenos-mcp est en Rust depuis le 10 décembre : on parle au VRAI binaire, par
# le protocole, comme Claude. construire-binaires.sh le pose à cet endroit.
CHEMIN = os.environ.get("GRENOS_MCP") or os.path.join(
    ICI, "../config/includes.chroot/usr/lib/grenos/grenos-mcp")
if not os.access(CHEMIN, os.X_OK):
    print("grenos-mcp n'est pas construit (%s) : sh scripts/construire-binaires.sh" % CHEMIN)
    sys.exit(1)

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


def carte(nom):
    return ('xkb_keymap {\n'
            'xkb_keycodes "evdev+aliases(azerty)" {\n};\n'
            'xkb_types "complete" {\n'
            '    type "FOUR_LEVEL_X" {\n'
            '        modifiers= Shift+Control+Alt+LevelThree;\n'
            '        map[Shift]= Level1;\n'
            '        map[LevelThree]= Level2;\n'
            '    };\n};\n'
            'xkb_symbols "pc+%s+inet(evdev)" {\n};\n};\n' % nom)


FAUX_XKBCOMP = r'''#!%(python)s
# Faux xkbcomp : « -xkb -i N :0 - » lit la carte du clavier N,
# « -i N - :0 » pose celle qu'on lui donne.
import os, sys
T = os.environ["ESSAI"]
a = sys.argv[1:]
n = a[a.index("-i") + 1]
chemin = os.path.join(T, "carte-" + n)
open(os.path.join(T, "journal"), "a").write("xkbcomp " + " ".join(a) + "\n")
if a[-1] == "-":
    if not os.path.exists(chemin):
        sys.exit(1)
    sys.stdout.write(open(chemin).read())
    sys.exit(0)
if os.environ.get("FAUX_POSE_REFUSEE"):
    sys.stderr.write("Error loading new keyboard description\n")
    sys.exit(1)
nouvelle = sys.stdin.read()
if os.environ.get("FAUX_RELU_COMME_X"):
    # Ce que le vrai X fait (2 décembre) : « + » devient « _ » dans les noms,
    # et un « map[...]= Level1; » (le niveau par défaut) disparaît.
    nouvelle = "".join(l.replace("+", "_") if l.strip().startswith("xkb_") and '"' in l else l
                       for l in nouvelle.splitlines(True)
                       if not (l.strip().startswith("map[") and l.strip().endswith("= Level1;")))
if os.environ.get("FAUX_RELU_AUTREMENT"):
    nouvelle += "// relue par X\n"
open(chemin, "w").write(nouvelle)
'''

FAUX_XDOTOOL = r'''#!%(python)s
# Faux xdotool : ce que fait X avec une frappe XTEST. Les touches sont
# choisies dans la carte du maître (3) et lues par celle du virtuel (5).
import os, re, shutil, sys
T = os.environ["ESSAI"]
a = sys.argv[1:]
if a[:1] == ["getmouselocation"]:   # sans serveur X, grenos-mcp demande ici
    x, y = os.environ.get("FAUX_POINTEUR", "500,400").split(",")
    print("X=%%s\nY=%%s" %% (x, y))
    sys.exit(0)
open(os.path.join(T, "journal"), "a").write("xdotool " + " ".join(a) + "\n")
# Touche choisie dans une carte, lue dans l'autre (relevé du 2 décembre).
BROUILLE = %(brouille)r
maitre = open(os.path.join(T, "carte-3")).read()
virtuel = open(os.path.join(T, "carte-5")).read()
def disposition(carte):     # « fr » dans « pc+fr+inet(evdev) » ou « pc_fr_inet(evdev) »
    t = re.search(r'xkb_symbols "pc[+_](\w+)[+_]', carte)
    return t.group(1) if t else None
choisie, lue = disposition(maitre), disposition(virtuel)
def lu(c):
    if choisie == lue:
        return c
    if (choisie, lue) in BROUILLE:
        return BROUILLE[(choisie, lue)].get(c, c)
    return "¿"      # deux autres cartes qui diffèrent : brouillé, sans plus de détail
if a[0] == "type":
    arrive = "".join(lu(c) for c in a[a.index("--") + 1])
else:
    arrive = " ".join("+".join(p if len(p) > 1 else lu(p) for p in t.split("+"))
                      for t in a[a.index("--") + 1:])
open(os.path.join(T, "arrive"), "a").write(arrive)
shutil.copy(os.path.join(T, "carte-5"), os.path.join(T, "carte-3"))   # le maître suit le virtuel
'''

ESPION = r'''#!%(python)s
import os, sys
open(os.path.join(os.environ["ESSAI"], "journal"), "a").write(os.path.basename(sys.argv[0]) + " " + " ".join(sys.argv[1:]) + "\n")
'''

# Ce qu'une touche choisie dans la première carte donne lue dans la seconde :
# relevé le 2 décembre sur les cartes du vrai PC (xkbcomp + libxkbcommon).
BROUILLE = {
    ("fr", "us"): {"a": "q", "m": ";", "q": "a", "w": "z", "z": "w", ".": "<", ":": ".", "/": ">",
                   ";": ",", ",": "m", "!": "/", "?": "M", "@": "", "<": "", ">": "", "é": "2",
                   "è": "7", "à": "0", "ç": "9", "ù": "'"},
    ("us", "fr"): {"a": "q", "m": ",", "q": "a", "w": "z", "z": "w", ".": ":", ":": "M", "/": "!",
                   ";": "m", ",": ";", "!": "1", "?": "§", "@": "2", "<": ".", ">": "/", "0": "à",
                   "1": "&", "2": "é", "3": '"', "4": "'", "5": "(", "6": "-", "7": "è", "8": "_",
                   "9": "ç", "%": "5"},
}


PC = [(3, "Virtual core keyboard", True), (5, "Virtual core XTEST keyboard", False),
      (10, "SINO WEALTH Gaming KB  Keyboard", False), (13, "Power Button", False)]

T = tempfile.mkdtemp()
os.environ["ESSAI"] = T
os.environ["DISPLAY"] = ":99"
for dossier in ("bin", "bin-sans-xkbcomp"):
    os.makedirs(os.path.join(T, dossier))
valeurs = {"python": sys.executable, "brouille": BROUILLE}
for dossier, nom, contenu in (("bin", "xkbcomp", FAUX_XKBCOMP), ("bin", "xdotool", FAUX_XDOTOOL),
                              ("bin-sans-xkbcomp", "xdotool", FAUX_XDOTOOL)):
    chemin = os.path.join(T, dossier, nom)
    open(chemin, "w").write(contenu % valeurs)
    os.chmod(chemin, 0o755)
for dossier in ("bin", "bin-sans-xkbcomp"):
    for nom in ("xclip", "xsel", "notify-send"):
        chemin = os.path.join(T, dossier, nom)
        open(chemin, "w").write(ESPION % valeurs)
        os.chmod(chemin, 0o755)


def poser(claviers=PC, maitre="fr", virtuel="us", autres=None, sans_xkbcomp=False, env=None):
    """Un PC : les cartes de chaque clavier, et ce qu'il y a dans PATH."""
    open(os.path.join(T, "tout"), "a").write(lire("journal"))
    for f in os.listdir(T):
        if f.startswith("carte-") or f in ("journal", "arrive"):
            os.remove(os.path.join(T, f))
    cartes = {3: maitre, 5: virtuel}
    for n, _, _ in claviers:
        cartes.setdefault(n, (autres or {}).get(n, "fr"))
    for n, nom in cartes.items():
        if nom is not None and any(n == c[0] for c in claviers):
            open(os.path.join(T, "carte-%d" % n), "w").write(carte(nom))
    ENV.clear()
    ENV.update(os.environ)
    ENV["PATH"] = os.path.join(T, "bin-sans-xkbcomp" if sans_xkbcomp else "bin")
    ENV["GRENOS_MCP_ESSAI_CLAVIERS"] = json.dumps(claviers)
    ENV["GRENOS_MCP_CURSEUR"] = "0"
    for v in ("FAUX_POSE_REFUSEE", "FAUX_RELU_AUTREMENT", "FAUX_RELU_COMME_X", "FAUX_POINTEUR"):
        ENV.pop(v, None)
    ENV.update(env or {})


ENV = {}


def appeler(*appels):
    """Un grenos-mcp neuf, et ses appels d'outils : (outil, arguments).
    Rend les résultats, dans l'ordre."""
    lignes = [json.dumps({"jsonrpc": "2.0", "id": i + 1, "method": "tools/call",
                          "params": {"name": nom, "arguments": arguments}})
              for i, (nom, arguments) in enumerate(appels)]
    p = subprocess.run([CHEMIN], input="\n".join(lignes) + "\n", capture_output=True,
                       text=True, env=ENV, timeout=60)
    return [json.loads(l)["result"] for l in p.stdout.splitlines() if l.strip()]


def taper(*textes):
    return appeler(*[("clavier_taper", {"texte": t}) for t in textes])[-1]


def xdotool(*arguments):
    subprocess.run([os.path.join(T, "bin", "xdotool")] + [str(a) for a in arguments], env=ENV)


def nom_disposition(carte):
    t = re.search(r'xkb_symbols "([^"]*)"', carte)
    return t.group(1).replace("_", "+") if t else "?"


def lire(nom):
    chemin = os.path.join(T, nom)
    return open(chemin).read() if os.path.exists(chemin) else ""


def carte_de(n):
    return nom_disposition(lire("carte-%d" % n)) if lire("carte-%d" % n) else None


def poses():
    return [l.split()[l.split().index("-i") + 1] for l in lire("journal").splitlines()
            if l.startswith("xkbcomp") and not l.rstrip().endswith(" -")]



print("le défaut, tel qu'il était :")
poser()
xdotool("type", "--delay", 8, "--", "sitemap.xml")
verifier(lire("arrive") == "site;qp<x;l", "sans la correction, « sitemap.xml » arrive « %s » (« site;qp<x » vu le 2 décembre)" % lire("arrive"))
poser()
xdotool("key", "--", "ctrl+a")
verifier(lire("arrive") == "ctrl+q", "sans la correction, ctrl+a devient %s (ferme le navigateur)" % lire("arrive"))

print("la personne a tapé en dernier (maître français, virtuel américain) :")
for texte in ("sitemap.xml", "https://grenos.vercel.app/about", "été à ç ù : / . @ < > ; ! ? , m",
              "Bonjour, ça marche ? Oui : 100 % à 9 h."):
    poser()
    r = taper(texte)
    verifier(lire("arrive") == texte and not r["isError"], "« %s » arrive tel quel" % texte)
poser()
taper("sitemap.xml")
verifier(carte_de(5) == "pc+fr+inet(evdev)", "le clavier virtuel a pris la carte française")
verifier(poses() == ["5"], "seul le clavier virtuel reçoit une carte (le maître est déjà juste)")
verifier(carte_de(10) == "pc+fr+inet(evdev)", "le vrai clavier garde sa carte")
journal = lire("journal")
pose = next((i for i, l in enumerate(journal.splitlines()) if l.startswith("xkbcomp -w 0 -i 5 -")), None)
frappe = next((i for i, l in enumerate(journal.splitlines()) if l.startswith("xdotool type")), None)
verifier(pose is not None and frappe is not None and pose < frappe, "la carte est posée AVANT la frappe")
poser()
appeler(("clavier_touches", {"touches": "ctrl+a BackSpace"}))
verifier(lire("arrive") == "ctrl+a BackSpace", "clavier_touches : ctrl+a reste ctrl+a (%s)" % lire("arrive"))

print("Claude a tapé en dernier avec l'ancienne version (maître = virtuel américain) :")
poser(maitre="us")
taper("sitemap.xml")
verifier(lire("arrive") == "sitemap.xml", "« sitemap.xml » arrive tel quel")
verifier(sorted(poses()) == ["3", "5"], "le maître reçoit aussi la carte, sinon xdotool lirait l'ancienne")

print("déjà aligné :")
poser(virtuel="fr")
taper("sitemap.xml")
verifier(poses() == [] and lire("arrive") == "sitemap.xml", "rien n'est reposé, et le texte arrive")
poser(env={"FAUX_RELU_AUTREMENT": "1"})
taper("a", "b", "c")
verifier(poses() == ["5"], "une carte relue un peu autrement par X n'est posée qu'une fois (%s)" % poses())
poser(env={"FAUX_RELU_COMME_X": "1"})
taper("a")
taper("sitemap.xml")            # grenos-mcp relancé : il a tout oublié
verifier(poses() == ["5"] and lire("arrive").endswith("sitemap.xml"),
         "« pc_fr_inet » relu par X : même clavier, pas reposé après une relance (%s)" % poses())

print("plusieurs claviers :")
deux = PC + [(20, "Clavier suisse", False)]
poser(claviers=deux, maitre="ch", autres={20: "ch"})
taper("x")
verifier(carte_de(5) == "pc+ch+inet(evdev)", "le virtuel prend la carte du dernier clavier utilisé (suisse)")
poser(claviers=deux, maitre="us", autres={20: "ch"})
taper("x")
verifier(carte_de(5) == "pc+fr+inet(evdev)", "dernier utilisé inconnu : la carte la plus répandue (française)")
poser(claviers=[(3, "Virtual core keyboard", True), (5, "Virtual core XTEST keyboard", False)], maitre="us")
r = taper("x")
verifier(poses() == [] and lire("arrive") == "x" and not r["isError"], "aucun vrai clavier : rien n'est posé, la frappe a lieu")

print("quand ça ne marche pas, on tape quand même :")
poser(sans_xkbcomp=True)
r = taper("abc")
verifier("xdotool type" in lire("journal") and not r["isError"], "xkbcomp absent : la frappe a lieu, sans erreur")
poser(env={"FAUX_POSE_REFUSEE": "1"})
r = taper("abc")
verifier("xdotool type" in lire("journal") and not r["isError"], "X refuse la carte : la frappe a lieu, sans erreur")


poser(env={"GRENOS_MCP_ESSAI_CLAVIERS": "illisible"})
r = taper("abc")
verifier("xdotool type" in lire("journal") and not r["isError"], "claviers illisibles : la frappe a lieu, sans erreur")
print("l'arrêt d'urgence passe avant tout :")
poser(claviers=PC, env={"FAUX_POINTEUR": "0,0"})
r = taper("abc")
verifier(r["isError"] and "ARRÊT" in r["content"][0]["text"] and poses() == []
         and "xdotool type" not in lire("journal"),
         "pointeur dans le coin : ni carte posée, ni frappe")
print("par le protocole, comme Claude l'appelle :")
poser()
p = subprocess.run([CHEMIN], input=json.dumps({"jsonrpc": "2.0", "id": 7, "method": "tools/call",
                   "params": {"name": "clavier_taper", "arguments": {"texte": "sitemap.xml"}}}) + "\n",
                   capture_output=True, text=True, env=ENV, timeout=60)
reponse = json.loads(p.stdout)
verifier(reponse["id"] == 7 and reponse["result"]["isError"] is False and lire("arrive") == "sitemap.xml",
         "tools/call clavier_taper : « sitemap.xml » arrive")
print("le presse-papiers de la personne :")
tout = (lire("tout") + lire("journal")).splitlines()
verifier(any(l.startswith("xdotool type") for l in tout)
         and not any(l.split()[0] in ("xclip", "xsel") for l in tout),
         "jamais touché, sur tous les cas (ni xclip ni xsel)")

print()
if FAUTES:
    print(f"{FAUTES} faute(s) sur {CAS} cas")
    sys.exit(1)
print(f"{CAS} cas, tous justes")
