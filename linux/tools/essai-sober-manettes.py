#!/usr/bin/env python3
"""grenos-sober-manettes, sans Sober (5 décembre).

    python3 linux/tools/essai-sober-manettes.py

Roblox (Sober) ne voyait pas la manette : son réglage
allow_gamepad_permission est faux par défaut. Ici : la valeur passée à vrai
sans toucher au reste (les commentaires « // » de Sober compris), le choix de
la personne respecté, et une passe complète — rien tant que Sober tourne ou
n'a jamais été lancé, une fois seulement.
"""
import importlib.machinery
import importlib.util
import os
import sys
import tempfile

ICI = os.path.dirname(os.path.abspath(__file__))
CHEMIN = os.path.join(ICI, "../config/includes.chroot/usr/lib/grenos/grenos-sober-manettes")
chargeur = importlib.machinery.SourceFileLoader("grenos_sober_manettes", CHEMIN)
spec = importlib.util.spec_from_loader("grenos_sober_manettes", chargeur)
m = importlib.util.module_from_spec(spec)
chargeur.exec_module(m)

FAUTES = 0
CAS = 0


def verifier(vrai, texte):
    global FAUTES, CAS
    CAS += 1
    if not vrai:
        FAUTES += 1
        print("FAUTE :", texte)


# Le fichier tel que Sober 1.8.0 l'écrit (en-tête abrégé).
SOBER = """// !!! STOP !!!
// This file is not meant to be edited by hand.
{
    "allow_gamepad_permission": false,
    "close_on_leave": false,
    "enable_gamemode": true,
    "fflags": {
        "FFlagExample": true
    },
    "use_opengl": false
}"""

nouveau = m.regler(SOBER)
verifier('"allow_gamepad_permission": true,' in nouveau, "la valeur passe à vrai")
verifier(nouveau.replace('"allow_gamepad_permission": true', '"allow_gamepad_permission": false') == SOBER,
         "rien d'autre ne change")
verifier(nouveau.startswith("// !!! STOP !!!"), "les commentaires restent")
verifier('"use_opengl": false' in nouveau and '"close_on_leave": false' in nouveau,
         "les autres « false » restent")
verifier(m.regler(nouveau) is None, "déjà permises : rien à faire")
verifier(m.regler(SOBER.replace(": false,", ":false,", 1)) is not None, "sans espace aussi")

sans = SOBER.replace('    "allow_gamepad_permission": false,\n', "")
ajoute = m.regler(sans)
verifier('"allow_gamepad_permission": true,' in ajoute, "clé absente : ajoutée")
verifier(ajoute.count("{") == sans.count("{"), "clé absente : l'objet reste un objet")
try:
    m.regler("// rien\n")
    verifier(False, "pas d'objet : refusé")
except ValueError:
    verifier(True, "pas d'objet : refusé")

with tempfile.TemporaryDirectory() as d:
    config, etat = f"{d}/sober/config.json", f"{d}/etat/sober-manettes"
    ouvert = [False]
    passe = lambda: m.passe(config, etat, tourne=lambda: ouvert[0])

    verifier(passe() is None, "Sober jamais lancé : à refaire")
    verifier(not os.path.exists(etat), "Sober jamais lancé : rien de noté")

    os.makedirs(os.path.dirname(config))
    with open(config, "w", encoding="utf-8") as f:
        f.write(SOBER)
    ouvert[0] = True
    verifier(passe() is None, "Sober ouvert : à refaire")
    verifier(open(config, encoding="utf-8").read() == SOBER, "Sober ouvert : fichier intact")

    ouvert[0] = False
    verifier(passe() == "écrit", "Sober fermé : écrit")
    verifier(open(config, encoding="utf-8").read() == nouveau, "Sober fermé : le bon texte")
    verifier(os.path.exists(etat), "Sober fermé : noté")
    verifier(not os.path.exists(config + ".grenos"), "pas de fichier provisoire laissé")

    # La personne le recoupe dans les réglages de Sober : on n'y revient pas.
    with open(config, "w", encoding="utf-8") as f:
        f.write(SOBER)
    verifier(passe() == "fait", "une fois seulement")
    verifier(open(config, encoding="utf-8").read() == SOBER, "le choix de la personne reste")

    os.remove(etat)
    with open(config, "w", encoding="utf-8") as f:
        f.write(nouveau)
    verifier(passe() == "déjà", "déjà permises : noté sans écrire")
    verifier(os.path.exists(etat), "déjà permises : noté")

print(f"{CAS - FAUTES}/{CAS} cas")
sys.exit(1 if FAUTES else 0)
