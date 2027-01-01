#!/usr/bin/env python3
"""Nos dépendances Rust ont-elles une faille connue ? (1er janvier 2027)

Sept programmes, plus de deux mille lignes de Cargo.lock, et personne ne les
relisait : `zbus` est resté avec trois failles publiées. On demande à osv.dev,
qui reprend la base RustSec. Il ne reçoit que des noms et des versions de
paquets publics, déjà lisibles dans ce dépôt.

    python3 scripts/verif-dependances.py            # interroge osv.dev
    python3 scripts/verif-dependances.py --essai    # sans réseau

Une FAILLE fait échouer, sauf si elle est dans ACCEPTEES avec sa raison. Un
paquet abandonné ou « unsound » est seulement dit. Sans réseau : 2, et non 0 —
ne pas savoir n'est pas « tout va bien ».
"""
import glob
import json
import re
import sys
import urllib.request

# Identifiant → pourquoi on vit avec, et jusqu'à quand. Vide, c'est le but.
ACCEPTEES = {}

API = "https://api.osv.dev/v1/"


def paquets(texte):
    """{(nom, version)} d'un Cargo.lock, sans nos propres programmes."""
    trouves = set()
    for bloc in texte.split("[[package]]")[1:]:
        champs = dict(re.findall(r'^(name|version|source) = "(.+?)"', bloc, re.M))
        if champs.get("source", "").startswith("registry+"):
            trouves.add((champs["name"], champs["version"]))
    return trouves


def demander(chemin, corps=None):
    donnees = json.dumps(corps).encode() if corps is not None else None
    r = urllib.request.Request(API + chemin, donnees, {"Content-Type": "application/json", "User-Agent": "verif-dependances"})
    with urllib.request.urlopen(r, timeout=45) as f:
        return json.load(f)


def genre(avis):
    """« faille », ou ce que RustSec dit d'un avis qui n'en est pas une."""
    for a in avis.get("affected", []):
        info = (a.get("database_specific") or {}).get("informational")
        if info:
            return info
    return "faille"


def juger(trouves, avis_de, acceptees):
    """[(grave, phrase)] : trouves = {(nom, version): [identifiants]}."""
    dits = []
    for (nom, version), ids in sorted(trouves.items()):
        for i in sorted(ids):
            if not i.startswith("RUSTSEC"):
                continue  # le même avis, sous son nom GitHub
            avis = avis_de(i)
            g = genre(avis)
            phrase = f"{nom} {version} : {avis.get('summary', '?')} ({i}, {g})"
            if g == "faille" and i in acceptees:
                dits.append((False, f"{phrase} — acceptée : {acceptees[i]}"))
            else:
                dits.append((g == "faille", phrase))
    return dits


def essai():
    verrou = ('[[package]]\nname = "a"\nversion = "1.0.0"\nsource = "registry+https://x"\n\n'
              '[[package]]\nname = "grenos-ui"\nversion = "0.1.0"\n')
    assert paquets(verrou) == {("a", "1.0.0")}, "nos programmes ne sont pas sur crates.io"
    avis = {"RUSTSEC-1": {"summary": "trou"}, "RUSTSEC-2": {"summary": "vieux", "affected": [{"database_specific": {"informational": "unmaintained"}}]}}
    vu = {("a", "1.0.0"): ["GHSA-x", "RUSTSEC-1", "RUSTSEC-2"]}
    assert [g for g, _ in juger(vu, avis.get, {})] == [True, False]
    assert [g for g, _ in juger(vu, avis.get, {"RUSTSEC-1": "raison"})] == [False, False]
    assert juger({}, avis.get, {}) == []
    print("dependances : 4 cas, tout est juste")


def main():
    verrous = sorted(glob.glob("linux/*/Cargo.lock") + glob.glob("linux/console/app/Cargo.lock")
                     + glob.glob("createur/Cargo.lock") + glob.glob("serveur/*/Cargo.lock"))
    if not verrous:
        print("::error::aucun Cargo.lock : lancer depuis la racine du dépôt")
        return 1
    ou = {}
    for v in verrous:
        with open(v, encoding="utf-8") as f:
            for p in paquets(f.read()):
                ou.setdefault(p, []).append(v.rsplit("/", 1)[0])
    cles = sorted(ou)
    try:
        trouves = {}
        for i in range(0, len(cles), 500):
            lot = cles[i:i + 500]
            r = demander("querybatch", {"queries": [{"package": {"name": n, "ecosystem": "crates.io"}, "version": v} for n, v in lot]})
            for p, x in zip(lot, r["results"]):
                if x.get("vulns"):
                    trouves[p] = [a["id"] for a in x["vulns"]]
        dits = juger(trouves, lambda i: demander("vulns/" + i), ACCEPTEES)
    except OSError as e:
        print(f"::warning::osv.dev ne répond pas ({e}) : rien n'a été vérifié")
        return 2
    for grave, phrase in dits:
        print(("::error::" if grave else "  à savoir : ") + phrase)
    graves = sum(g for g, _ in dits)
    print(f"dependances : {len(cles)} paquets dans {len(verrous)} programmes, {graves} faille(s), {len(dits) - graves} à savoir")
    return 1 if graves else 0


if __name__ == "__main__":
    if "--essai" in sys.argv:
        essai()
    else:
        sys.exit(main())
