#!/usr/bin/env python3
"""Les vieux paquets du dépôt APT à retirer du bucket Supabase.

POURQUOI CE FICHIER EXISTE — et c'est une panne, pas une précaution.

Chaque publication de `main` déposait ses .deb dans `apt/pool/…` en écrasant
les fichiers du même nom, mais une nouvelle version porte un nouveau nom :
les anciennes n'étaient jamais retirées. Le 2 décembre, 545 paquets
(2,3 Go) remplissaient un stockage limité à 1 Go ; Supabase a bloqué TOUT le
stockage (HTTP 402, « exceed_storage_size_quota ») : plus de clé de signature
pour la CI, plus de dépôt APT pour les machines — aucune mise à jour pour
personne.

`Packages` ne nomme que la version qu'on vient de publier. On garde les
`garder` dernières versions (une machine qui a lu l'index une minute avant
la publication est encore servie), et on retire le reste — par l'API
Storage, jamais en SQL : une ligne effacée de storage.objects laisse le
fichier orphelin et la place prise.

Ne retire QUE des noms de la forme <paquet>_<version>_<arch>.deb : un nom
inattendu reste où il est.

    curl … /storage/v1/object/list/apt | python3 linux/tools/apt-menage.py 3
    python3 linux/tools/apt-menage.py --essai
"""
import json
import re
import sys

POOL = "pool/main/g/grenos-desktop/"
NOM = re.compile(r"^[a-z0-9][a-z0-9.+-]*_([0-9][A-Za-z0-9.+~:-]*)_[a-z0-9]+\.deb$")


def cle(version):
    """1.0.202611281113 → (1, 0, 202611281113) : comparer en nombres."""
    return tuple(int(p) if p.isdigit() else 0 for p in re.split(r"[.+~:-]", version))


def a_retirer(objets, garder=3):
    """Les chemins (depuis la racine du bucket) des .deb trop vieux."""
    versions = {}
    for o in objets:
        nom = o.get("name", "") if isinstance(o, dict) else ""
        m = NOM.match(nom)
        if m:
            versions.setdefault(m.group(1), []).append(nom)
    gardees = sorted(versions, key=cle, reverse=True)[:max(1, garder)]
    return sorted(POOL + nom for v, noms in versions.items() if v not in gardees for nom in noms)


def essai():
    fautes = []

    def cas(vrai, quoi):
        if not vrai:
            fautes.append(quoi)
            print(f"  ✗ {quoi}")

    def objets(*noms):
        return [{"name": n} for n in noms]

    liste = objets(
        "grenos-desktop_1.0.202611281113_all.deb", "grenos-systeme_1.0.202611281113_all.deb",
        "grenos-desktop_1.0.202611271801_all.deb", "grenos-systeme_1.0.202611271801_all.deb",
        "grenos-desktop_1.0.202611271342_all.deb", "grenos-systeme_1.0.202611271342_all.deb",
        "grenos-desktop_1.0.202609181200_all.deb", "grenos-desktop_1.0.202610011200_all.deb",
        "grenos-systeme_1.0.202610011200_all.deb",
    )
    r = a_retirer(liste, 3)
    cas(r == [POOL + "grenos-desktop_1.0.202609181200_all.deb", POOL + "grenos-desktop_1.0.202610011200_all.deb",
              POOL + "grenos-systeme_1.0.202610011200_all.deb"], "les trois dernières versions restent, le reste part")
    cas(not any("202611281113" in x for x in a_retirer(liste, 1)), "la version publiée n'est jamais retirée")
    cas(a_retirer(liste, 0) == a_retirer(liste, 1), "garder 0 garde quand même la dernière")
    cas(a_retirer(objets("lisez-moi.txt", "grenos-desktop.deb", "x_1.0_all.deb.old"), 1) == [],
        "un nom inattendu n'est jamais retiré")
    cas(a_retirer(objets("a_1.0.9_all.deb", "a_1.0.10_all.deb"), 1) == [POOL + "a_1.0.9_all.deb"],
        "les versions se comparent en nombres (10 > 9)")
    cas(a_retirer([], 3) == [] and a_retirer([{"id": None}], 3) == [], "une liste vide ou bizarre ne retire rien")
    print(f"apt-menage : {6 - len(fautes)} cas sur 6 justes")
    return 1 if fautes else 0


def main(argv):
    if argv and argv[0] == "--essai":
        return essai()
    garder = int(argv[0]) if argv else 3
    try:
        objets = json.load(sys.stdin)
    except ValueError:
        print("[]")
        return 0
    print(json.dumps(a_retirer(objets if isinstance(objets, list) else [], garder)))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
