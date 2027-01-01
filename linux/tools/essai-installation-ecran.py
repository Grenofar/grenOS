#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""L'écran et le moteur de l'installation font-ils le MÊME calcul ? (22 novembre)

    python3 linux/tools/essai-installation-ecran.py      (demande node)

L'écran (installation.js) montre ce qui sera supprimé et créé ; le moteur
(grenos-installation) le refait avant d'écrire. Un Mio d'écart et la personne
confirme autre chose que ce qui sera fait. On tire des milliers de disques
et de clics au hasard (graine fixe) : l'écran calcule le plan, le moteur doit
l'accepter et tomber sur les mêmes bornes ; là où l'écran ne propose rien,
il n'y a pas de plan.

Le 9 décembre, le moteur est en Rust (linux/outils) : cet essai le lance
(`grenos-installation calculer`, pur calcul, sans root), et tire aussi des
Windows qui se réduisent.
"""
import json
import os
import random
import subprocess
import sys
import tempfile

ICI = os.path.dirname(os.path.abspath(__file__))
LINUX = os.path.dirname(ICI)
OUTILS = os.path.join(LINUX, "outils")
MOTEUR = os.environ.get("GRENOS_MOTEUR") or os.path.join(OUTILS, "target", "release", "grenos-installation")
ECRAN = os.path.join(LINUX, "ui", "web", "installation.js")
TOURS = 20000

# Les mêmes que src/installation/mod.rs.
MINIMUM_RACINE_MIO, EFI_MIO, TROU_MINIMUM_MIO, EFI_MINIMUM_MIO, BOOT_MIO = 14 * 1024, 512, 1024, 90, 1024
REGLES = {"minimum_mio": MINIMUM_RACINE_MIO, "efi_mio": EFI_MIO, "boot_mio": BOOT_MIO, "trou_minimum_mio": TROU_MINIMUM_MIO}

NODE = """
const fs = require("fs");
const { calculer, parDefaut } = require(process.argv[2]);
const W = { dev: "/dev/w", etat: "gpt", partitions: [{ genre: "efi" }, { genre: "windows" }] };
const F = { dev: "/dev/f", etat: "effacer", partitions: [] };
const L = { dev: "/dev/l", etat: "gpt", partitions: [{ genre: "linux" }] };
const V = { dev: "/dev/v", etat: "vide", partitions: [] };
for (const [disques, attendu] of [[[W, F], null], [[W, L], "/dev/l"], [[W, L, V], "/dev/v"], [[], null]]) {
  if (parDefaut(disques) !== attendu) { console.error("le disque de Windows serait choisi d'office"); process.exit(1); }
}
const entree = JSON.parse(fs.readFileSync(0, "utf8"));
process.stdout.write(JSON.stringify(entree.cas.map((c) => calculer(c.disque, c.choix, entree.regles))));
"""


def tirer(h):
    taille = h.choice([9000, 21000, 64000, 238475, 953869, 1907729])
    etat = h.choice(["gpt", "gpt", "gpt", "gpt", "vide", "effacer", "occupe"])
    partitions = []
    if etat != "vide":
        position = h.choice([1, 1, 1, 2, 300])
        for i in range(h.randint(0, 6)):
            position += h.choice([0, 0, 0, 1, 900, 1024, 25000, 80000])
            longueur = h.choice([16, 100, 512, 944, 5325, 20480, 60000, 200000])
            if position + longueur > taille - 1:
                break
            efi = h.random() < .2
            windows = not efi and h.random() < .35
            p = {"dev": f"/dev/sdz{i + 1}", "debut_mio": position,
                 "fin_mio": position + longueur, "taille_mio": longueur,
                 "fs": "vfat" if efi else "ntfs" if windows else "ext4",
                 "genre": "efi" if efi else "windows" if windows else "linux",
                 "nom": "Partition", "efi_utilisable": efi and longueur >= EFI_MINIMUM_MIO}
            if windows and h.random() < .8:
                p["reductible_mio"] = h.choice([10240, 15000, 30000, longueur // 2, max(1, longueur - 20000)])
            partitions.append(p)
            position += longueur
    disque = {"dev": "/dev/sdz", "modele": "Disque d'essai", "taille_mio": taille, "etat": etat,
              "raison": "pas ici", "premier_mio": 1, "fin_mio": taille - 1,
              "partitions": partitions, "empreinte": f"e{h.random()}"}
    effacer = h.random() < .2
    choix = {"effacer": effacer,
             "supprimer": [p["dev"] for p in partitions if h.random() < .4],
             "point": 1 if effacer else h.choice([None] + [1] + [p["debut_mio"] for p in partitions]
                                                + [p["fin_mio"] for p in partitions]),
             "taille": h.choice([0, 0, 20480, 40960, 61440, 102400, 4000000, 5]),
             "reduire": None,
             "chiffre": h.random() < .3}
    reductibles = [p for p in partitions if "reductible_mio" in p]
    if reductibles and h.random() < .6:
        p = h.choice(reductibles)
        garde = h.choice([p["reductible_mio"], p["reductible_mio"] - 1, p["taille_mio"] // 2,
                          p["taille_mio"] - 14336, p["taille_mio"], 30000])
        choix["reduire"] = {"dev": p["dev"], "taille": garde}
        choix["effacer"] = h.random() < .05
        choix["point"] = h.choice([p["debut_mio"] + max(garde, p["reductible_mio"]), p["fin_mio"], choix["point"]])
    return {"disque": disque, "choix": choix}


def moteur(paires):
    """Le calcul du moteur Rust pour chaque (disque, plan)."""
    if not os.environ.get("GRENOS_MOTEUR"):
        subprocess.run(["cargo", "build", "--release", "--quiet", "--bin", "grenos-installation"],
                       cwd=OUTILS, check=True)
    r = subprocess.run([MOTEUR, "calculer"], capture_output=True, text=True, encoding="utf-8", check=True,
                       input=json.dumps({"cas": [{"disque": d, "plan": p} for d, p in paires]}))
    return json.loads(r.stdout)


def main():
    h = random.Random(22112026)
    cas = [tirer(h) for _ in range(TOURS)]
    with tempfile.TemporaryDirectory() as d:
        lanceur = os.path.join(d, "calcul.js")
        with open(lanceur, "w", encoding="utf-8") as f:
            f.write(NODE)
        r = subprocess.run(["node", lanceur, ECRAN], capture_output=True, text=True, encoding="utf-8",
                           input=json.dumps({"regles": REGLES, "cas": cas}))
    if r.returncode != 0:
        print(f"installation-ecran : node a echoue : {r.stderr[:800]}")
        return 1
    fautes, plans, reductions, chiffres = [], 0, 0, 0
    vus = json.loads(r.stdout)
    avec_plan = [(c, vu) for c, vu in zip(cas, vus) if vu["plan"]]
    ops = moteur([(c["disque"], vu["plan"]) for c, vu in avec_plan])
    for (c, vu), op in zip(avec_plan, ops):
        plans += 1
        if "erreur" in op:
            fautes.append(f"le moteur refuse le plan de l'écran ({op['erreur']}) : {c}")
            continue
        k = vu["creation"]
        r_vu = vu["reduction"]
        montre = (k["debut_mio"], k["taille"], k["efi"]["dev"] if k["efi"] else None,
                  sorted(p["dev"] for p in vu["partent"]),
                  (r_vu["partition"]["dev"], r_vu["garde"]) if r_vu else None)
        # Ce que prend grenOS en tout : /boot et la racine, collés, si c'est chiffré.
        boot = op["boot_debut_mio"]
        if (boot is not None) != c["choix"]["chiffre"] or (boot is not None and boot + BOOT_MIO != op["racine_debut_mio"]):
            fautes.append(f"chiffrement mal compris ({boot}) : {c}")
            continue
        chiffres += boot is not None
        if op["racine_mio"] < MINIMUM_RACINE_MIO:
            fautes.append(f"racine trop petite : {c}")
        debut = op["racine_debut_mio"] if boot is None else boot
        fera = (debut, op["racine_debut_mio"] + op["racine_mio"] - debut, op["efi"], sorted(op["partent"]),
                (op["reduire"]["dev"], op["reduire"]["taille_mio"]) if op["reduire"] else None)
        reductions += bool(op["reduire"])
        if montre != fera:
            fautes.append(f"montré {montre}, ferait {fera} : {c}")
            continue
        # Rien de ce qui reste n'est recouvert par ce qui se crée.
        a = op["efi_debut_mio"] if op["efi"] is None else debut
        b = op["racine_debut_mio"] + op["racine_mio"]
        for p in c["disque"]["partitions"]:
            fin = p["fin_mio"]
            if op["reduire"] and op["reduire"]["dev"] == p["dev"]:
                fin = p["debut_mio"] + op["reduire"]["taille_mio"]
                if op["reduire"]["taille_mio"] < p.get("reductible_mio", 1 << 60):
                    fautes.append(f"Windows réduit sous ce qu'il occupe : {c}")
            if p["dev"] not in op["partent"] and p["debut_mio"] < b and fin > a:
                fautes.append(f"recouvre {p['dev']}, qui reste : {c}")
        if b > c["disque"]["taille_mio"] - 1:
            fautes.append(f"dépasse le disque : {c}")
    for f in fautes[:8]:
        print("FAUX", f)
    if plans < TOURS // 10 or reductions < TOURS // 100 or chiffres < TOURS // 100:
        print(f"FAUX trop peu de plans tirés ({plans}, {reductions} réductions) : l'essai ne prouve rien")
        return 1
    print(f"installation-ecran : {TOURS} tirages, {plans} plans dont {reductions} réductions et {chiffres} chiffrés, {len(fautes)} faute(s)")
    return 1 if fautes else 0


if __name__ == "__main__":
    sys.exit(main())
