#!/usr/bin/env python3
"""grenos-steam-proton, sans Steam (4 décembre).

    python3 linux/tools/essai-steam-proton.py

L'interface de BeamNG.drive en version Linux (son Chromium intégré) tombait
plusieurs fois par partie, laissant des écrans gris. Le veilleur fait démarrer
le jeu par sa version Windows (Proton Experimental), dans config.vdf, Steam
fermé. Ici : le réglage à la bonne place et rien d'autre, un outil déjà choisi
respecté, et une passe complète — rien tant que Steam tourne, une fois
seulement, rien sur un fichier illisible.
"""
import importlib.machinery
import importlib.util
import os
import sys
import tempfile

ICI = os.path.dirname(os.path.abspath(__file__))
CHEMIN = os.path.join(ICI, "../config/includes.chroot/usr/lib/grenos/grenos-steam-proton")
chargeur = importlib.machinery.SourceFileLoader("grenos_steam_proton", CHEMIN)
spec = importlib.util.spec_from_loader("grenos_steam_proton", chargeur)
m = importlib.util.module_from_spec(spec)
chargeur.exec_module(m)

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


# La forme de config.vdf telle que Steam l'écrit, valeurs neutres : pas encore
# de CompatToolMapping (aucun jeu n'a d'outil choisi), un bloc « Tools » avec
# le même numéro de jeu, qui n'est pas celui-là.
VRAI = '''"InstallConfigStore"
{
\t"Software"
\t{
\t\t"Valve"
\t\t{
\t\t\t"Steam"
\t\t\t{
\t\t\t\t"AutoUpdateWindowEnabled"\t\t"0"
\t\t\t\t"ShaderCacheManager"
\t\t\t\t{
\t\t\t\t\t"DisableShaderCache"\t\t"1"
\t\t\t\t}
\t\t\t\t"Tools"
\t\t\t\t{
\t\t\t\t\t"284160"
\t\t\t\t\t{
\t\t\t\t\t\t"SizeOnDisk"\t\t"0"
\t\t\t\t\t}
\t\t\t\t}
\t\t\t}
\t\t}
\t}
\t"WebStorage"
\t{
\t\t"store"\t\t"{\\"version\\":2,\\"data\\":[{\\"appid\\":284160}]}"
\t}
}
'''
ENTREE = ('\n\t\t\t\t\t"284160"\n\t\t\t\t\t{'
          '\n\t\t\t\t\t\t"name"\t\t"proton_experimental"'
          '\n\t\t\t\t\t\t"config"\t\t""'
          '\n\t\t\t\t\t\t"priority"\t\t"250"'
          '\n\t\t\t\t\t}')
BLOC_NEUF = '\n\t\t\t\t"CompatToolMapping"\n\t\t\t\t{' + ENTREE + '\n\t\t\t\t}'


def outil(texte, jeu="284160"):
    _, valeurs = m.lire_vdf(texte)
    place = valeurs.get(m.BLOC + (jeu, "name"))
    return texte[place[0]:place[1]] if place else None


print("steam proton :")
verifier(outil(VRAI) is None, "le fichier de départ : aucun outil pour BeamNG.drive")

nouveau, change = m.regler(VRAI)
verifier(change and outil(nouveau) == "proton_experimental", "Proton Experimental posé pour BeamNG.drive")
_, valeurs = m.lire_vdf(nouveau)
verifier(nouveau[slice(*valeurs[m.BLOC + ("284160", "priority")])] == "250"
         and m.BLOC + ("284160", "config") in valeurs, "avec config et priority, comme Steam les écrit")
verifier('\t\t\t"Steam"\n\t\t\t{' + BLOC_NEUF + '\n\t\t\t\t"AutoUpdateWindowEnabled"' in nouveau,
         "sans CompatToolMapping : il est créé en tête du bloc Steam, à sa tabulation")
verifier(nouveau.replace(BLOC_NEUF, "", 1) == VRAI, "rien d'autre ne bouge")
verifier(m.regler(nouveau) == (nouveau, False), "une seconde fois : rien à changer")
verifier('"Tools"\n\t\t\t\t{\n\t\t\t\t\t"284160"\n\t\t\t\t\t{\n\t\t\t\t\t\t"SizeOnDisk"' in nouveau,
         "le « 284160 » du bloc Tools n'est pas touché")

autre = ('\n\t\t\t\t\t"252950"\n\t\t\t\t\t{\n\t\t\t\t\t\t"name"\t\t"proton_9"'
         '\n\t\t\t\t\t\t"config"\t\t""\n\t\t\t\t\t\t"priority"\t\t"250"\n\t\t\t\t\t}')
avec = VRAI.replace('\t\t\t\t"AutoUpdateWindowEnabled"',
                    '\t\t\t\t"CompatToolMapping"\n\t\t\t\t{' + autre + '\n\t\t\t\t}\n\t\t\t\t"AutoUpdateWindowEnabled"')
regle, change = m.regler(avec)
verifier(change and outil(regle) == "proton_experimental" and outil(regle, "252950") == "proton_9",
         "CompatToolMapping déjà là : BeamNG.drive ajouté, l'autre jeu garde son outil")
verifier('"CompatToolMapping"\n\t\t\t\t{' + ENTREE + autre in regle and regle.count('"CompatToolMapping"') == 1,
         "dans le bloc existant, en tête, sans le doubler")

for choix in ("proton_9", ""):
    deja = VRAI.replace('\t\t\t\t"AutoUpdateWindowEnabled"',
                        '\t\t\t\t"compattoolmapping"\n\t\t\t\t{\n\t\t\t\t\t"284160"\n\t\t\t\t\t{\n'
                        f'\t\t\t\t\t\t"name"\t\t"{choix}"\n\t\t\t\t\t}}\n\t\t\t\t}}\n\t\t\t\t"AutoUpdateWindowEnabled"')
    verifier(m.regler(deja) == (deja, False),
             f"un outil « {choix or 'vide'} » déjà choisi (casse de Steam ou non) : le choix de la personne, gardé")

deux, change = m.regler(VRAI, jeux={"284160": "a", "1": "b"})
verifier(change and outil(deux) == "proton_experimental" and outil(deux, "1") == "proton_experimental",
         "plusieurs jeux : chacun le sien")

for mauvais, quoi in (("", "vide"), ('"autre"\n{\n}\n', "un autre fichier"),
                      ('"InstallConfigStore"\n{\n\t"Software"\n\t{\n', "coupé"),
                      (VRAI.replace('"AutoUpdateWindowEnabled"', 'AutoUpdateWindowEnabled'), "un mot sans guillemets"),
                      (VRAI + "}\n", "une accolade en trop")):
    try:
        m.regler(mauvais)
        verifier(False, f"illisible ({quoi}) : refusé")
    except ValueError:
        verifier(True, f"illisible ({quoi}) : refusé")

with tempfile.TemporaryDirectory() as d:
    steam, etat = f"{d}/Steam", f"{d}/etat/steam-proton"
    config = f"{steam}/{m.CONFIG}"
    appels = []

    def passe(tourne=False):
        def regarde():
            appels.append(1)
            return tourne
        return m.passe(steam=steam, etat=etat, tourne=regarde)

    verifier(passe() is None and not os.path.exists(etat), "Steam jamais ouvert (pas de config.vdf) : on attend, rien n'est noté")
    os.makedirs(f"{steam}/config")
    open(config, "w").write(VRAI)
    verifier(passe(tourne=True) is None and open(config).read() == VRAI and not os.path.exists(etat),
             "Steam ouvert : rien n'est écrit (il réécrirait config.vdf)")
    verifier(passe() == "écrit" and outil(open(config).read()) == "proton_experimental", "Steam fermé : écrit")
    verifier(open(f"{config}.avant-grenos").read() == VRAI, "l'ancien config.vdf gardé à côté")
    verifier(os.path.exists(etat), "noté comme fait")

    # La personne remet la version Linux : Steam efface l'entrée du jeu.
    open(config, "w").write(VRAI)
    appels.clear()
    verifier(passe() == "fait" and open(config).read() == VRAI and not appels,
             "remis en version Linux par la personne : jamais reposé")

    # Un outil déjà choisi : noté, rien d'écrit, Steam pas même regardé.
    os.remove(etat)
    os.remove(f"{config}.avant-grenos")
    open(config, "w").write(nouveau)
    appels.clear()
    verifier(passe() == "déjà" and open(config).read() == nouveau and os.path.exists(etat)
             and not os.path.exists(f"{config}.avant-grenos") and not appels,
             "déjà choisi : noté, config.vdf n'est pas touché")

    # Un config.vdf illisible : on n'y touche pas, et on réessaiera.
    os.remove(etat)
    open(config, "w").write('"InstallConfigStore"\n{\n')
    try:
        passe()
        verifier(False, "config.vdf illisible : refusé")
    except ValueError:
        verifier(open(config).read() == '"InstallConfigStore"\n{\n' and not os.path.exists(etat),
                 "config.vdf illisible : rien n'est écrit ni noté")

if FAUTES:
    print(f"steam proton : {FAUTES} faute(s) sur {CAS} cas")
    sys.exit(1)
print(f"steam proton : {CAS} cas, 0 faute")
