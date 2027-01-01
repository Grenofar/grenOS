#!/usr/bin/env python3
"""Déposer des fichiers dans une Release GitHub sans jamais la laisser trouée.

LA PANNE (1er janvier 2027, 16 h 55). `gh release upload --clobber` EFFACE
l'ancien fichier, puis envoie le nouveau. GitHub a répondu « 500 » entre les
deux : `InRelease`, `Release` et `Release.gpg` avaient disparu du dépôt des mises
à jour, et plus aucun grenOS ne pouvait se mettre à jour.

ICI : le nouveau fichier arrive d'abord À CÔTÉ (`InRelease.neuf`), entier et
vérifié. Ensuite seulement l'ancien part, et le neuf prend son nom : deux
demandes très courtes, sans rien à envoyer. Chaque geste est réessayé, et à la
fin on relit la Release : ce qui manque ou diffère est une erreur, jamais un
silence. Relancé après une coupure, il finit le travail.

    python3 scripts/deposer-release.py <étiquette> <fichier>…

Dans l'ordre donné : l'index en dernier, pour qu'une machine qui le lit trouve
déjà ses paquets. Il faut `gh`, avec GH_TOKEN et GH_REPO. GRENOS_GH et
GRENOS_PAUSE : pour l'essai (scripts/test-deposer-release.py).
"""
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time

GH = os.environ.get("GRENOS_GH", "gh").split()
PAUSE = float(os.environ.get("GRENOS_PAUSE", "4"))
ESSAIS = 7
NEUF = ".neuf"


class Rate(Exception):
    pass


def gh(*arguments):
    r = subprocess.run([*GH, *arguments], capture_output=True, text=True, encoding="utf-8")
    if r.returncode != 0:
        raise Rate((r.stderr.strip() or r.stdout.strip() or "gh a échoué").splitlines()[-1])
    return r.stdout


def obstinement(quoi, geste):
    """Réessaie, de plus en plus lentement : un « 500 » dure rarement."""
    for essai in range(1, ESSAIS + 1):
        try:
            return geste()
        except Rate as e:
            if essai == ESSAIS:
                raise Rate(f"{quoi} : {e} (après {ESSAIS} essais)") from e
            print(f"::warning::{quoi} : {e} — essai {essai}, on recommence")
            time.sleep(PAUSE * essai)


def depot():
    return os.environ["GH_REPO"]


def presents(etiquette):
    """{nom: fichier de la Release}. Un envoi coupé n'est pas « uploaded »."""
    v = json.loads(gh("api", f"repos/{depot()}/releases/tags/{etiquette}"))
    return {a["name"]: a for a in v["assets"]}


def empreinte(chemin):
    h = hashlib.sha256()
    with open(chemin, "rb") as f:
        for bloc in iter(lambda: f.read(1 << 20), b""):
            h.update(bloc)
    return "sha256:" + h.hexdigest()


def conforme(a, attendue, taille):
    return bool(a) and a.get("state") == "uploaded" and a.get("size") == taille and a.get("digest") in (attendue, None)


def effacer(a):
    gh("api", "-X", "DELETE", f"repos/{depot()}/releases/assets/{a['id']}")


def poser(etiquette, chemin):
    nom, attendue, taille = os.path.basename(chemin), empreinte(chemin), os.path.getsize(chemin)
    la = presents(etiquette)
    if conforme(la.get(nom), attendue, taille) and la[nom].get("digest"):
        # Déjà le bon (relance après une coupure). Un « .neuf » oublié part.
        if nom + NEUF in la:
            effacer(la[nom + NEUF])
        return
    if not conforme(la.get(nom + NEUF), attendue, taille) or not la[nom + NEUF].get("digest"):
        if nom + NEUF in la:
            effacer(la[nom + NEUF])
        with tempfile.TemporaryDirectory() as d:
            copie = os.path.join(d, nom + NEUF)
            shutil.copyfile(chemin, copie)
            gh("release", "upload", etiquette, copie, "-R", depot())
        la = presents(etiquette)
        if not conforme(la.get(nom + NEUF), attendue, taille):
            raise Rate("l'envoi est arrivé abîmé")
    # Le neuf est entier chez GitHub : c'est seulement maintenant que l'ancien part.
    if nom in la:
        effacer(la[nom])
    gh("api", "-X", "PATCH", f"repos/{depot()}/releases/assets/{la[nom + NEUF]['id']}", "-f", f"name={nom}")


def verifier(etiquette, chemins):
    la = presents(etiquette)
    mal = [os.path.basename(c) for c in chemins
           if not conforme(la.get(os.path.basename(c)), empreinte(c), os.path.getsize(c))]
    if mal:
        raise Rate("manque ou diffère : " + ", ".join(mal))


def main():
    if len(sys.argv) < 3:
        print("usage : deposer-release.py <étiquette> <fichier>…", file=sys.stderr)
        return 2
    etiquette, chemins = sys.argv[1], sys.argv[2:]
    absents = [c for c in chemins if not os.path.isfile(c)]
    if absents:
        print(f"::error::rien n'a été déposé, il manque : {', '.join(absents)}")
        return 1
    rates = []
    for c in chemins:
        try:
            obstinement(os.path.basename(c), lambda c=c: poser(etiquette, c))
            print(f"déposé : {os.path.basename(c)}")
        except Rate as e:
            # On continue : mieux vaut un fichier manquant que six.
            print(f"::error::{e}")
            rates.append(c)
    try:
        obstinement("relecture", lambda: verifier(etiquette, chemins))
    except Rate as e:
        print(f"::error::{etiquette} est incomplet : {e}. Relancer ce travail le répare.")
        return 1
    print(f"{etiquette} : {len(chemins)} fichier(s) déposés et relus")
    return 1 if rates else 0


if __name__ == "__main__":
    sys.exit(main())
