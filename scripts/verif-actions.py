#!/usr/bin/env python3
"""Ce que les flux GitHub ont le droit de faire (1er janvier 2027).

Un flux a les clés de la maison : celle qui signe les mises à jour de toutes
les machines, et celle de la base. Trois fautes les donnent à n'importe qui, et
aucune ne se voit à la relecture :

1. UNE ACTION NOMMÉE PAR UNE ÉTIQUETTE (`actions/checkout@v4`). L'étiquette se
   déplace : celui qui prend le dépôt de l'action y met ce qu'il veut, et nos
   flux l'exécutent le jour même. Une empreinte de 40 signes ne se déplace pas.
2. UN SECRET HORS DE L'ENVIRONNEMENT « publication ». GitHub n'ouvre cet
   environnement qu'à `main`. Un secret lu ailleurs se lit depuis n'importe
   quelle branche : il suffit d'y réécrire le flux.
3. DES DROITS NON DITS. Sans `permissions:`, le jeton du dépôt prend ceux que
   règle le dépôt, qui peuvent changer sans que ce fichier bouge.

    python3 scripts/verif-actions.py [dossier des flux]

Sort en 0 si tout va bien, en 1 sinon, en nommant chaque ligne.
"""
import os
import re
import sys

USES = re.compile(r"^\s*(?:-\s+)?uses:\s*(\S+)(?:\s+#\s*(\S+))?\s*$")
EMPREINTE = re.compile(r"^[0-9a-f]{40}$")
SECRET = re.compile(r"\bsecrets\.([A-Za-z_][A-Za-z0-9_]*)|\bsecrets\[")
TRAVAIL = re.compile(r"^  ([A-Za-z_][\w-]*):\s*$")
# Le jeton que GitHub fabrique pour chaque exécution, et reprend après : ses
# droits sont ceux de `permissions:`.
JETON = "GITHUB_TOKEN"


def travaux(lignes):
    """Chaque travail : (nom, première ligne, lignes), d'après l'indentation."""
    try:
        debut = next(i for i, l in enumerate(lignes) if l.rstrip() == "jobs:") + 1
    except StopIteration:
        return []
    trouves = []
    for i in range(debut, len(lignes)):
        m = TRAVAIL.match(lignes[i])
        if m:
            trouves.append([m.group(1), i, []])
        if trouves:
            trouves[-1][2].append(lignes[i])
    return trouves


def fautes(texte):
    """[(numéro de ligne, phrase)] pour un flux."""
    lignes = texte.splitlines()
    mal = []
    for i, ligne in enumerate(lignes, 1):
        m = USES.match(ligne)
        if not m or m.group(1).startswith("./"):
            continue
        action, _, version = m.group(1).partition("@")
        if not EMPREINTE.match(version):
            mal.append((i, f"{action} est nommée par « {version or 'rien'} » : il faut l'empreinte de 40 signes"))
        elif not m.group(2):
            mal.append((i, f"{action} : la version lisible manque après l'empreinte (# v1.2.3)"))
    groupes = travaux(lignes)
    haut = "\n".join(lignes[: groupes[0][1]] if groupes else lignes)
    for nom, debut, bloc in groupes:
        corps = "\n".join(bloc)
        garde = re.search(r"^    environment:\s*(.+)$", corps, re.M)
        protege = bool(garde) and "publication" in garde.group(1)
        for k, ligne in enumerate(bloc):
            if ligne.lstrip().startswith("#"):
                continue
            for s in SECRET.finditer(ligne):
                if s.group(1) != JETON and not protege:
                    mal.append((debut + k + 1, f"« {nom} » lit le secret {s.group(1) or '?'} hors de l'environnement « publication »"))
        if not re.search(r"^permissions:", haut, re.M) and not re.search(r"^    permissions:", corps, re.M):
            mal.append((debut + 1, f"« {nom} » ne dit pas ses droits (permissions:)"))
    for i, ligne in enumerate(haut.splitlines(), 1):
        if not ligne.lstrip().startswith("#"):
            for s in SECRET.finditer(ligne):
                if s.group(1) != JETON:
                    mal.append((i, f"le secret {s.group(1) or '?'} est donné à tous les travaux du flux"))
    return sorted(mal)


def main(dossier):
    total = 0
    noms = sorted(n for n in os.listdir(dossier) if n.endswith((".yml", ".yaml")))
    if not noms:
        print(f"::error::aucun flux dans {dossier}")
        return 1
    for nom in noms:
        chemin = os.path.join(dossier, nom)
        with open(chemin, encoding="utf-8") as f:
            for ligne, phrase in fautes(f.read()):
                print(f"::error file={chemin},line={ligne}::{phrase}")
                total += 1
    print(f"flux : {len(noms)} lus, {total} faute(s)")
    return 1 if total else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1] if len(sys.argv) > 1 else ".github/workflows"))
