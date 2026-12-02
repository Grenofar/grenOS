#!/usr/bin/env python3
"""Efface du dépôt APT les paquets que plus personne ne peut installer.

    python3 linux/tools/elaguer-depot.py [--packages FICHIER] [--garder 2] [--essai]

LE 2 DÉCEMBRE, LE PROJET SUPABASE A ÉTÉ BLOQUÉ. Chaque publication depuis
`main` déposait les deux paquets neufs (grenos-systeme et grenos-desktop, 8,6 Mo
à eux deux) à côté des anciens, et n'en effaçait jamais aucun : 286 versions,
545 fichiers, 2,3 Go dans le bucket `apt`, pour un stockage gratuit de 1 Go.
Supabase a fini par répondre 402 à TOUT — le dépôt (plus aucune mise à jour
possible), le catalogue du magasin, les nouveautés. L'index `Packages`, lui,
n'annonçait que la dernière version : 2 284 Mo ne servaient à personne.

Ce script garde ce que `Packages` annonce, plus les paquets des versions les
plus récentes (`--garder`, 2 par défaut) : une machine qui a lu l'index juste
avant une publication télécharge encore la version d'avant, et la trouve. Le
reste est effacé par l'API de stockage — jamais en SQL : Supabase l'interdit
(`protect_objects_delete`) et le fichier resterait orphelin.

Il refuse d'effacer quoi que ce soit si l'index est vide ou illisible, ou s'il
annonce un fichier que le bucket n'a pas : le dépôt serait déjà cassé, et ce
n'est pas le moment de deviner. Seuls les `.deb` des dossiers que l'index
nomme sont concernés.

Codes de sortie : 0 fait (ou rien à faire), 1 refus ou erreur, 2 clé absente,
3 projet bloqué par Supabase (402).
"""
import argparse
import json
import os
import re
import sys
import urllib.error
import urllib.request

BUCKET = "apt"
INDEX = "dists/stable/main/binary-amd64/Packages"
PAGE = 1000         # ce que l'API rend au plus par liste
LOT = 500           # ce qu'on efface par requête (l'API en accepte 1000)


class Bloque(Exception):
    """Supabase répond 402 : le projet est restreint (quota dépassé)."""


def appel(url, cle, methode="GET", corps=None):
    donnees = None if corps is None else json.dumps(corps).encode("utf-8")
    requete = urllib.request.Request(url, data=donnees, method=methode, headers={
        "Authorization": "Bearer " + cle, "apikey": cle, "content-type": "application/json"})
    try:
        with urllib.request.urlopen(requete, timeout=60) as r:
            return r.read()
    except urllib.error.HTTPError as e:
        texte = e.read().decode("utf-8", "replace")[:300]
        if e.code == 402:
            raise Bloque(texte)
        raise RuntimeError("%s %s : HTTP %d %s" % (methode, url, e.code, texte))


def fichiers_annonces(texte):
    """Les « Filename: » de l'index Packages."""
    return {l.split(":", 1)[1].strip() for l in texte.splitlines() if l.startswith("Filename:")}


def lister(base, cle, dossier):
    """Tous les objets d'un dossier du bucket : {chemin: (taille, date)}."""
    rendu, debut = {}, 0
    while True:
        page = json.loads(appel("%s/storage/v1/object/list/%s" % (base, BUCKET), cle, "POST", {
            "prefix": dossier + "/", "limit": PAGE, "offset": debut,
            "sortBy": {"column": "name", "order": "asc"}}))
        for o in page:
            if o.get("id") is None:         # un sous-dossier, pas un fichier
                continue
            rendu[dossier + "/" + o["name"]] = (int((o.get("metadata") or {}).get("size") or 0),
                                                o.get("updated_at") or o.get("created_at") or "")
        if len(page) < PAGE:
            return rendu
        debut += PAGE


def version(chemin):
    """« grenos-desktop_1.0.202611281113_all.deb » -> « 1.0.202611281113 »."""
    morceaux = os.path.basename(chemin).split("_")
    return morceaux[1] if len(morceaux) >= 3 else None


def rang(v):
    """Pour classer les versions : « 1.0.202611281113 » -> (1, 0, 202611281113).
    Le numéro, pas la date de dépôt : un fichier redéposé change de date."""
    return tuple((int(p), "") if p.isdigit() else (-1, p) for p in re.split(r"[.+~-]", v))


def a_effacer(annonces, objets, garder):
    """Ce qu'on efface, et pourquoi on refuse s'il le faut."""
    if not annonces:
        raise ValueError("l'index n'annonce aucun paquet : rien ne sera effacé")
    absents = sorted(a for a in annonces if a not in objets)
    if absents:
        raise ValueError("l'index annonce %d fichier(s) absent(s) du bucket (%s) : rien ne sera effacé"
                         % (len(absents), ", ".join(absents[:3])))
    debs = [c for c in objets if c.endswith(".deb") and version(c)]
    gardees = set(sorted({version(c) for c in debs}, key=rang, reverse=True)[:garder])
    return sorted(c for c in debs if c not in annonces and version(c) not in gardees)


def effacer(base, cle, chemins):
    for i in range(0, len(chemins), LOT):
        lot = chemins[i:i + LOT]
        rendu = json.loads(appel("%s/storage/v1/object/%s" % (base, BUCKET), cle, "DELETE", {"prefixes": lot}) or b"[]")
        if len(rendu) != len(lot):
            raise RuntimeError("l'API a effacé %d fichier(s) sur %d" % (len(rendu), len(lot)))


def mo(octets):
    return "%.1f Mo" % (octets / 1e6)


def main(arguments=None):
    p = argparse.ArgumentParser(description="Efface du dépôt APT les paquets qu'aucun index n'annonce.")
    p.add_argument("--packages", help="l'index à suivre (par défaut, celui du bucket)")
    p.add_argument("--garder", type=int, default=2, help="versions récentes gardées en plus de l'index (2)")
    p.add_argument("--essai", action="store_true", help="dire ce qui serait effacé, sans rien effacer")
    a = p.parse_args(arguments)
    base = os.environ.get("SUPABASE_URL", "https://tpqzhzuoyqpfairatdrw.supabase.co").rstrip("/")
    cle = os.environ.get("SUPABASE_SERVICE_ROLE_KEY", "")
    if not cle:
        print("::error::SUPABASE_SERVICE_ROLE_KEY absent : rien n'est effacé.")
        return 2
    try:
        if a.packages:
            texte = open(a.packages, encoding="utf-8").read()
        else:
            texte = appel("%s/storage/v1/object/%s/%s" % (base, BUCKET, INDEX), cle).decode("utf-8")
        annonces = fichiers_annonces(texte)
        objets = {}
        for dossier in sorted({os.path.dirname(f) for f in annonces}):
            objets.update(lister(base, cle, dossier))
        cibles = a_effacer(annonces, objets, max(0, a.garder))
        libere = sum(objets[c][0] for c in cibles)
        reste = sum(t for c, (t, _) in objets.items() if c not in cibles)
        print("dépôt : %d fichier(s), %s ; l'index en annonce %d"
              % (len(objets), mo(libere + reste), len(annonces)))
        for c in cibles[:5]:
            print("  à effacer : %s" % c)
        if len(cibles) > 5:
            print("  … et %d autre(s)" % (len(cibles) - 5))
        if not cibles:
            print("rien à effacer")
            return 0
        if a.essai:
            print("essai : %d fichier(s) seraient effacés, %s libérés ; il resterait %s"
                  % (len(cibles), mo(libere), mo(reste)))
            return 0
        effacer(base, cle, cibles)
        print("effacé : %d fichier(s), %s libérés ; il reste %s" % (len(cibles), mo(libere), mo(reste)))
        return 0
    except Bloque as souci:
        print("::warning::Supabase a bloqué le projet (HTTP 402, quota dépassé) : rien n'a pu être "
              "effacé. Le blocage se lève au début du cycle de facturation suivant, ou tout de suite "
              "en passant à l'offre Pro. %s" % souci)
        return 3
    except (ValueError, RuntimeError, OSError) as souci:
        print("::error::%s" % souci)
        return 1


if __name__ == "__main__":
    sys.exit(main())
