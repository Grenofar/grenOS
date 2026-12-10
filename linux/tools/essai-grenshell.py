#!/usr/bin/env python3
"""GrenShell (usr/bin/grenshell) et les codes Alt (usr/lib/grenos/grenos-alt-codes).

Grenofar, le 28 novembre : un petit langage de terminal « comme PowerShell
version grenOS », en français ET en anglais, « aller », « citer », « ouvrir »,
« creer <type> <nom> », « supprimer » seulement dans le dossier, « modifier »
dans VS Code pour du code, la tabulation qui complète ou, sinon, dit comment
écrire la commande — et « ne remplace rien ». Puis Alt + le pavé numérique,
comme Windows : Alt+123 = {, Alt+125 = }.

Ce que cet essai tient pour vrai, sans écran ni réseau :
  - chaque commande marche sous ses deux noms, avec ou sans accent ;
  - `supprimer` refuse tout ce qui n'est pas dans le dossier courant, ne
    devine jamais un nom, et met à la Corbeille (le .trashinfo de Fichiers) ;
  - `modifier` donne le code à VS Code et le texte à l'éditeur de texte ;
  - la complétion et la ligne d'aide, par `--completion` et dans un vrai pty ;
  - ~/.bashrc n'est jamais touché, et une commande Linux passe telle quelle ;
  - les deux tables de codes Alt donnent la même chose pour 0 à 999.

    python3 linux/tools/essai-grenshell.py
"""
import json
import os
import pty
import re
import select
import shutil
import subprocess
import sys
import tempfile

import time

RACINE = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
DEDANS = os.path.join(RACINE, "linux", "config", "includes.chroot")
OUTILS = os.path.join(RACINE, "linux", "outils")
# GrenShell est en Rust depuis le 9 décembre (linux/outils) : le binaire posé
# dans l'image par construire-outils.sh, ou celui de GRENOS_GRENSHELL.
GRENSHELL = os.path.abspath(os.environ.get("GRENOS_GRENSHELL") or os.path.join(DEDANS, "usr", "bin", "grenshell"))

FAUTES = []
CAS = [0]


def cas(vrai, quoi):
    CAS[0] += 1
    if not vrai:
        FAUTES.append(quoi)
        print(f"  ✗ {quoi}")


def binaire():
    global GRENSHELL
    if not os.path.exists(GRENSHELL):
        subprocess.run(["cargo", "build", "--release", "--quiet", "--bin", "grenshell"], cwd=OUTILS, check=True)
        GRENSHELL = os.path.join(OUTILS, "target", "release", "grenshell")


def environnement(maison, langue="fr", **plus):
    env = {k: v for k, v in os.environ.items() if k not in ("DISPLAY", "WAYLAND_DISPLAY", "NO_COLOR")}
    env.update(HOME=maison, XDG_CONFIG_HOME=os.path.join(maison, ".config"),
               XDG_DATA_HOME=os.path.join(maison, ".local", "share"),
               XDG_STATE_HOME=os.path.join(maison, ".local", "state"),
               LANG="fr_FR.UTF-8" if langue == "fr" else "en_US.UTF-8", NO_COLOR="1")
    env.update(plus)
    return env


def gs(maison, lignes, dossier=None, langue="fr", **plus):
    """Les lignes données à GrenShell comme un script ; (code, sortie)."""
    fin = subprocess.run([GRENSHELL], input="\n".join(lignes) + "\n", text=True,
                         capture_output=True, cwd=dossier or maison, env=environnement(maison, langue, **plus))
    return fin.returncode, fin.stdout + fin.stderr


def essai_commandes(maison):
    print("Les commandes")
    code, sortie = gs(maison, ["aide"])
    for nom_fr, nom_en in (("aller", "go"), ("citer", "list"), ("creer", "create"), ("ouvrir", "open"),
                           ("modifier", "edit"), ("supprimer", "delete"), ("aide", "help")):
        cas(re.search(rf"^  {nom_fr}\b.*\b{nom_en}\b", sortie, re.M) is not None, f"aide montre {nom_fr} · {nom_en}")
    code, sortie = gs(maison, ["help"], langue="en")
    cas("Getting around" in sortie and re.search(r"^  create <type> <name>\s+creer", sortie, re.M) is not None,
        "help en anglais montre create <type> <name> et son nom français")

    gs(maison, ["creer python bonjour", "creer dossier Mes photos", "creer html site", "creer bash lancer",
                "creer texte liste de courses", "creer notes.md", "create text english", "Créer fichier vide",
                "creer .toml config"])
    for nom in ("bonjour.py", "site.html", "lancer.sh", "liste de courses.txt", "notes.md", "english.txt", "vide", "config.toml"):
        cas(os.path.isfile(os.path.join(maison, nom)), f"creer fait {nom}")
    cas(os.path.isdir(os.path.join(maison, "Mes photos")), "creer dossier fait un dossier, espaces compris")
    with open(os.path.join(maison, "site.html"), encoding="utf-8") as f:
        cas("<!DOCTYPE html>" in f.read(), "creer html pose le squelette d'une page")
    cas(os.access(os.path.join(maison, "lancer.sh"), os.X_OK), "creer bash rend le script exécutable")

    code, sortie = gs(maison, ["creer python bonjour"])
    cas(code == 1 and "existe déjà" in sortie, "creer ne remplace jamais un fichier existant")
    code, sortie = gs(maison, ["creer fichier ../dehors"])
    cas(code == 2 and not os.path.exists(os.path.join(os.path.dirname(maison), "dehors")), "creer refuse un nom avec /")
    code, sortie = gs(maison, ["creer bonjour"])
    cas(code == 2 and "<type>" in sortie, "creer sans type dit comment l'écrire")
    code, sortie = gs(maison, ["creer pyton x"])
    cas("creer python x" in sortie, "un type mal écrit propose le bon")

    os.makedirs(os.path.join(maison, ".cache"), exist_ok=True)
    code, sortie = gs(maison, ["citer"])
    cas("Mes photos/" in sortie and "bonjour.py" in sortie and ".cache" not in sortie, "citer montre dossiers et fichiers, sans les cachés")
    code, sortie = gs(maison, ["citer tout"])
    cas(".cache/" in sortie, "citer tout montre aussi les cachés")
    code, sortie = gs(maison, ["list"], langue="en")
    cas("1 folder" in sortie, "list en anglais compte les dossiers")

    code, sortie = gs(maison, ["aller mes photos", "ici", "retour", "ici"])
    lignes = sortie.splitlines()
    cas(lignes[0] == "~/Mes photos" and lignes[1].endswith("/Mes photos") and lignes[-1] == maison,
        "aller pardonne majuscules et accents ; retour revient")
    code, sortie = gs(maison, ["aller bonjour.py"])
    cas(code == 1 and "pas un dossier" in sortie, "aller dans un fichier est refusé")
    code, sortie = gs(maison, ["cd Mes photos", "ici"])
    cas(sortie.strip().endswith("/Mes photos"), "cd marche aussi dans GrenShell")

    gs(maison, ["renommer liste de courses.txt courses.txt", "copier courses.txt Mes photos",
                "deplacer site.html Mes photos"])
    cas(os.path.isfile(os.path.join(maison, "courses.txt")), "renommer coupe deux noms avec espaces")
    cas(os.path.isfile(os.path.join(maison, "Mes photos", "courses.txt")) and os.path.isfile(os.path.join(maison, "courses.txt")),
        "copier garde l'original")
    cas(os.path.isfile(os.path.join(maison, "Mes photos", "site.html")) and not os.path.exists(os.path.join(maison, "site.html")),
        "deplacer déplace")
    code, sortie = gs(maison, ["copier Mes photos Mes photos"])
    cas(code == 1, "un dossier ne se copie pas dans lui-même")

    code, sortie = gs(maison, ["chercher SITE"])
    cas("Mes photos/site.html" in sortie, "chercher trouve plus bas, sans majuscules")
    with open(os.path.join(maison, "poeme.txt"), "w", encoding="utf-8") as f:
        f.write("un\ndeux\n")
    code, sortie = gs(maison, ["lire poeme.txt"])
    cas(re.search(r"1  un\n2  deux", sortie) is not None, "lire numérote les lignes")
    code, sortie = gs(maison, ["infos poeme.txt"])
    cas("fichier texte" in sortie and "Lignes" in sortie, "infos donne le type et les lignes")

    code, sortie = gs(maison, ["echo depuis bash", "!echo force"])
    cas("depuis bash" in sortie and "force" in sortie, "une commande Linux passe telle quelle, ! la force")
    code, sortie = gs(maison, ["creeer"])
    cas(code == 127 and "Tu voulais dire creer" in sortie, "une faute de frappe propose la bonne commande")
    cas(not os.path.exists(os.path.join(maison, ".bashrc")), "GrenShell n'écrit jamais ~/.bashrc")


def essai_supprimer(maison):
    print("supprimer : seulement ici, et à la Corbeille")
    d = os.path.join(maison, "sup")
    os.makedirs(os.path.join(d, "sous"))
    for nom in ("a.txt", "Notes.txt", os.path.join("sous", "b.txt")):
        open(os.path.join(d, nom), "w").close()
    os.makedirs(os.path.join(d, "plein"))
    open(os.path.join(d, "plein", "x"), "w").close()
    code, sortie = gs(maison, ["supprimer sous/b.txt", "supprimer ../sup/a.txt", "supprimer /etc/hostname", "supprimer .."], dossier=d)
    cas(code == 2 and os.path.exists(os.path.join(d, "sous", "b.txt")) and os.path.exists(os.path.join(d, "a.txt")),
        "un chemin vers ailleurs est refusé, rien n'est touché")
    code, sortie = gs(maison, ["supprimer notes.txt"], dossier=d)
    cas(code == 1 and os.path.exists(os.path.join(d, "Notes.txt")) and "supprimer Notes.txt" in sortie,
        "un nom presque juste n'est pas supprimé, il est proposé")
    code, sortie = gs(maison, ["supprimer a.txt"], dossier=d)
    corbeille = os.path.join(maison, ".local", "share", "Trash")
    cas(code == 0 and not os.path.exists(os.path.join(d, "a.txt"))
        and os.path.isfile(os.path.join(corbeille, "files", "a.txt")), "supprimer met à la Corbeille")
    try:
        with open(os.path.join(corbeille, "info", "a.txt.trashinfo"), encoding="utf-8") as f:
            fiche = f.read()
    except OSError:
        fiche = ""
    cas(f"Path={d}/a.txt" in fiche and "DeletionDate=" in fiche, "la fiche .trashinfo dit d'où il vient")
    open(os.path.join(d, "a.txt"), "w").close()
    gs(maison, ["supprimer a.txt"], dossier=d)
    cas(os.path.isfile(os.path.join(corbeille, "files", "a.2.txt")), "un deuxième a.txt ne remplace pas le premier")
    code, sortie = gs(maison, ["supprimer plein"], dossier=d)
    cas(code == 1 and os.path.isdir(os.path.join(d, "plein")), "un dossier plein demande confirmation (refusé sans clavier)")
    code, sortie = gs(maison, ["supprimer plein --oui"], dossier=d)
    cas(code == 0 and not os.path.exists(os.path.join(d, "plein")), "--oui confirme")


def essai_modifier(maison):
    print("modifier : VS Code pour le code")
    faux = os.path.join(maison, "faux-bin")
    os.makedirs(faux)
    trace = os.path.join(maison, "trace")
    for programme in ("code", "mousepad"):
        with open(os.path.join(faux, programme), "w") as f:
            f.write(f'#!/bin/sh\necho "{programme} $1" >> "{trace}"\n')
        os.chmod(os.path.join(faux, programme), 0o755)
    chemin = faux + ":" + os.environ.get("PATH", "/usr/bin:/bin")
    gs(maison, ["modifier bonjour.py", "modifier poeme.txt"], DISPLAY=":99", PATH=chemin)
    for _i in range(40):
        if os.path.exists(trace) and len(open(trace).read().splitlines()) >= 2:
            break
        time.sleep(0.05)
    lu = open(trace).read() if os.path.exists(trace) else ""
    cas(f"code {maison}/bonjour.py" in lu, "modifier bonjour.py ouvre VS Code")
    cas(f"mousepad {maison}/poeme.txt" in lu, "modifier poeme.txt ouvre l'éditeur de texte")
    code, sortie = gs(maison, ["modifier inexistant.py"], DISPLAY=":99", PATH=chemin)
    cas(code == 1 and "creer <type> inexistant.py" in sortie, "un fichier absent : comment le créer")


def essai_completion(maison):
    print("La complétion")

    def ctx(texte, langue="fr"):
        fin = subprocess.run([GRENSHELL, "--completion", texte], capture_output=True, text=True,
                             cwd=maison, env=environnement(maison, langue))
        return json.loads(fin.stdout or "{}")

    cas(ctx("cr").get("candidats") == ["creer "], "cr → creer, sans hésiter avec create")
    cas(ctx("c").get("candidats", [])[:2] == ["citer ", "creer "], "c → les commandes françaises d'abord")
    cas(ctx("crea").get("candidats") == ["create "], "crea → create : l'autre langue quand la sienne ne va pas")
    cas(ctx("creer ").get("modele") == "<type> <nom>", "creer suivi d'un blanc montre <type> <nom>")
    cas(ctx("creer py").get("candidats") == ["python "], "creer py → python")
    c = ctx("creer python ")
    cas(c.get("candidats") == [] and "<nom>" in c.get("formulation", ""), "rien à compléter : la formulation")
    cas(ctx("aller mes p").get("candidats") == ["Mes photos/"], "un nom avec espaces se complète sans guillemets")
    cas(ctx("supprimer bon").get("candidats") == ["bonjour.py "], "supprimer complète les fichiers d'ici")
    cas(ctx('lire "Mes').get("guillemet") == '"', "un guillemet ouvert est gardé")
    cas(ctx("lire l'été.txt").get("mots") == ["lire", "l'été.txt"], "l'apostrophe d'un nom reste une apostrophe")
    cas(ctx("cr", "en").get("candidats") == ["create "] and ctx("create ", "en").get("modele") == "<type> <name>",
        "en anglais : create <type> <name>")


def essai_pty(maison):
    print("Dans un vrai terminal")
    env = environnement(maison, TERM="xterm-256color")
    pid, fd = pty.fork()
    if pid == 0:
        os.chdir(maison)
        os.execve(GRENSHELL, [GRENSHELL], env)

    def lire(attente=0.5):
        sortie, fin = b"", time.time() + attente
        while time.time() < fin:
            if select.select([fd], [], [], 0.05)[0]:
                try:
                    sortie += os.read(fd, 65536)
                except OSError:
                    break
        return re.sub(r"\x1b\[[0-9;?]*[A-Za-z]|\x1b\][^\x07]*\x07", "", sortie.decode("utf-8", "replace"))

    def taper(texte, attente=0.5):
        os.write(fd, texte.encode())
        return lire(attente)

    lire(1.5)
    taper("cr")
    cas("creer" in taper("\t"), "Tab complète cr en creer")
    cas("python" in taper("py\t"), "Tab complète le type")
    vu = taper("\t")
    cas("↳" in vu and "<nom>" in vu, "Tab sans rien à compléter montre comment l'écrire")
    taper("\x15")

    # La liste des propositions, façon VS Code (3 décembre).
    vu = taper("c")
    cas("citer" in vu and "creer" in vu and "↑↓" in vu, "taper c ouvre la liste : citer, creer…")
    cas("Tab" in vu and "/" in vu, "la liste dit où l'on en est et comment accepter")
    vu = taper("\x1b[B")
    cas("2/" in vu, "↓ descend dans la liste")
    vu = taper("\x1b[A")
    cas("1/" in vu, "↑ remonte")
    taper("\x1b[B")
    vu = taper("\t")
    cas("creer" in vu and "↑↓" not in vu, "Tab accepte la proposition choisie et ferme la liste")
    taper("\x15")
    taper("c")
    vu = taper("\x1b", 0.4)
    cas("↑↓" not in vu, "Échap ferme la liste")
    taper("\x15")
    # Un clic : le terminal dit d'abord où est la ligne (ici au rang 5), puis
    # le clic tombe sur la 2e proposition (rang 5 + 1 + 1).
    taper("c")
    taper("\x1b[5;1R", 0.2)
    vu = taper("\x1b[<0;4;7M", 0.4)
    cas("creer" in vu and "↑↓" not in vu, "un clic sur une proposition l'accepte")
    taper("\x15")
    vu = taper("\x1b1\x1b2\x1b3", 0.3)
    cas("Alt + 123 → {" in vu, "Alt+123 s'annonce sous la ligne")
    vu = taper("", 1.2)
    vu += taper("\x1b1\x1b2\x1b5", 0.2) + taper("", 1.2)
    cas("{}" in vu, "Alt+123 puis Alt+125 posent { et }")
    taper("\x15quitter\r", 0.8)
    try:
        _p, statut = os.waitpid(pid, 0)
        cas(os.WIFEXITED(statut) and os.WEXITSTATUS(statut) == 0, "quitter ferme GrenShell")
    except ChildProcessError:
        cas(False, "quitter ferme GrenShell")


# Rendu absolu tout de suite : les essais changent de dossier en route.
ALT_CODES_DONNE = os.path.abspath(os.environ["GRENOS_ALT_CODES"]) if os.environ.get("GRENOS_ALT_CODES") else ""


def alt_codes_rust():
    """grenos-alt-codes est en Rust depuis le 9 décembre (linux/outils) :
    sa table, lue dans `--codes`. {(code, page): caractère ou None}."""
    outils = os.path.join(os.path.dirname(DEDANS), "..", "outils")
    pose = os.path.join(DEDANS, "usr", "lib", "grenos", "grenos-alt-codes")
    binaire = ALT_CODES_DONNE or (pose if os.path.exists(pose) else os.path.join(outils, "target", "release", "grenos-alt-codes"))
    if not os.path.exists(binaire):
        subprocess.run(["cargo", "build", "--release", "--quiet", "--bin", "grenos-alt-codes"], cwd=outils, check=True)
    table = {}
    for page, langue in (("cp850", "fr"), ("cp437", "en")):
        config = tempfile.mkdtemp(prefix="essai-alt-")
        os.makedirs(os.path.join(config, "grenos"))
        with open(os.path.join(config, "grenos", "langue"), "w", encoding="utf-8") as f:
            f.write(langue)
        fin = subprocess.run([binaire, "--codes"], capture_output=True, text=True,
                             env=dict(os.environ, XDG_CONFIG_HOME=config))
        shutil.rmtree(config, ignore_errors=True)
        for ligne in fin.stdout.split("\n"):
            if not ligne.startswith("Alt+"):
                continue
            gauche, _, droite = ligne.partition("    Alt+0")
            n = gauche[4:8].strip()
            table[(n, page)] = gauche[9:] or None
            table[("0" + n, page)] = droite[5:] or None
    return binaire, table


def essai_alt():
    print("Les codes Alt, comme Windows")
    # GrenShell et grenos-alt-codes partagent maintenant la même table
    # (outils::alt_codes) : on vérifie la table, et GrenShell dans le pty.
    binaire_alt, rust = alt_codes_rust()
    for code, attendu in (("123", "{"), ("125", "}"), ("91", "["), ("93", "]"), ("64", "@"), ("92", "\\"),
                          ("124", "|"), ("126", "~"), ("130", "é"), ("135", "ç"), ("0128", "€"),
                          ("0233", "é"), ("0", None), ("0129", None)):
        if (code, "cp850") in rust:
            cas(rust[(code, "cp850")] == attendu, f"grenos-alt-codes : Alt+{code} = {attendu!r}")
    cas(rust.get(("155", "cp850")) == "ø" and rust.get(("155", "cp437")) == "¢",
        "la page OEM suit la langue : 850 en français, 437 sinon")
    cas(len(rust) > 800, "la table couvre 0 à 999")
    sans_x = subprocess.run([binaire_alt], capture_output=True, text=True,
                            env={k: v for k, v in os.environ.items() if k != "DISPLAY"}, timeout=10)
    cas(sans_x.returncode == 1, "sans écran X, grenos-alt-codes s'arrête proprement")


def main():
    ici = os.getcwd()
    maison = tempfile.mkdtemp(prefix="essai-grenshell-")
    try:
        maison = os.path.realpath(maison)
        binaire()
        essai_commandes(maison)
        essai_supprimer(maison)
        essai_modifier(maison)
        essai_completion(maison)
        essai_pty(maison)
        essai_alt()
    finally:
        os.chdir(ici)
        shutil.rmtree(maison, ignore_errors=True)
    if FAUTES:
        print(f"grenshell : {len(FAUTES)} faute(s) sur {CAS[0]} cas")
        return 1
    print(f"grenshell : {CAS[0]} cas, tous justes")
    return 0


if __name__ == "__main__":
    sys.exit(main())
