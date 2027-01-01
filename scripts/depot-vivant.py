#!/usr/bin/env python3
"""Les PC peuvent-ils se mettre à jour, LÀ, MAINTENANT ? (1er janvier 2027)

Le 1er janvier, le dépôt des mises à jour est resté sans index signé, et seul le
hasard l'a fait voir. Ce contrôle lit les dépôts comme le fait apt : l'index, sa
signature avec la clé que les machines ont, les empreintes, et la présence de
chaque paquet. Il ne change rien, et n'a besoin d'aucun secret.

    python3 scripts/depot-vivant.py

Sort en 1 si un dépôt est cassé : GitHub prévient alors le propriétaire.
"""
import hashlib
import os
import re
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request

BASE = "https://github.com/Grenofar/grenOS/releases/download/"
CLE = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "serveur", "systeme", "grenos-apt.gpg")
DEPOTS = ("depot-apt", "depot-serveur")


def lire(adresse, tete=False):
    for essai in range(3):
        try:
            r = urllib.request.Request(adresse, method="HEAD" if tete else "GET", headers={"User-Agent": "grenos-depot-vivant"})
            with urllib.request.urlopen(r, timeout=30) as f:
                return b"" if tete else f.read()
        except urllib.error.HTTPError as e:
            if e.code == 404:
                return None  # il n'y est pas : réessayer n'y changera rien
        except OSError:
            pass
        time.sleep(5 * (essai + 1))
    return None


def signe(texte, cle):
    """Le contenu signé, ou None. gpg n'écrit que dans un dossier jetable."""
    with tempfile.TemporaryDirectory() as d:
        os.chmod(d, 0o700)
        r = subprocess.run(["gpg", "--homedir", d, "--batch", "--quiet", "--no-default-keyring", "--keyring", os.path.abspath(cle),
                            "--trust-model", "always", "--decrypt"], input=texte, capture_output=True)
        return r.stdout if r.returncode == 0 else None


def juger(depot, lire=lire, cle=CLE):
    """Ce qui ne va pas dans ce dépôt, en phrases."""
    ici = BASE + depot + "/"
    brut = lire(ici + "InRelease")
    if brut is None:
        return ["InRelease est introuvable : aucune machine ne peut se mettre à jour"]
    index = signe(brut, cle)
    if index is None:
        return ["InRelease n'est pas signé par la clé des machines : elles le refusent"]
    sha = index.decode("utf-8", "replace").split("SHA256:", 1)[-1]
    voulues = {nom: (somme, int(taille)) for somme, taille, nom in re.findall(r"^ ([0-9a-f]{64}) +(\d+) (\S+)$", sha, re.M)}
    mal = [] if "Packages" in voulues else ["InRelease ne dit rien de Packages"]
    paquets = b""
    for nom, (somme, _taille) in voulues.items():
        contenu = lire(ici + nom)
        if contenu is None:
            mal.append(f"{nom} est introuvable")
        elif hashlib.sha256(contenu).hexdigest() != somme:
            mal.append(f"{nom} ne correspond pas à l'index signé")
        elif nom == "Packages":
            paquets = contenu
    noms = re.findall(r"^Filename: (?:\./)?(\S+)$", paquets.decode("utf-8", "replace"), re.M)
    if paquets and not noms:
        mal.append("l'index ne nomme aucun paquet")
    mal += [f"{n} est annoncé, mais introuvable" for n in noms if lire(ici + n, True) is None]
    return mal


def main():
    casses = 0
    for depot in DEPOTS:
        mal = juger(depot)
        if mal:
            # Une publication en cours change l'index en plusieurs gestes : on
            # relit avant d'alarmer qui que ce soit.
            time.sleep(float(os.environ.get("GRENOS_PAUSE", "90")))
            mal = juger(depot)
        for phrase in mal:
            print(f"::error::{depot} : {phrase}")
        casses += bool(mal)
        if not mal:
            print(f"{depot} : les machines peuvent se mettre à jour")
    if casses:
        print("::error::Pour réparer : Actions › linux (ou serveur) › la dernière exécution sur main › Re-run failed jobs.")
    return 1 if casses else 0


if __name__ == "__main__":
    sys.exit(main())
