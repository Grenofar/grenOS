#!/usr/bin/env python3
"""grenos-steam-overlay, sans Steam (4 décembre).

    python3 linux/tools/essai-steam-overlay.py

« Le processus d'interface utilisateur ne répond pas » : l'overlay de Steam,
injecté dans le Chromium intégré de BeamNG.drive (Linux natif), faisait tomber
son interface. Le veilleur coupe l'overlay de ce jeu dans localconfig.vdf,
Steam fermé. Ici : le réglage à la bonne place et rien d'autre, le choix de la
personne respecté, et une passe complète — rien tant que Steam tourne, une
fois par compte, rien sur un fichier illisible.
"""
import importlib.machinery
import importlib.util
import os
import sys
import tempfile

ICI = os.path.dirname(os.path.abspath(__file__))
CHEMIN = os.path.join(ICI, "../config/includes.chroot/usr/lib/grenos/grenos-steam-overlay")
chargeur = importlib.machinery.SourceFileLoader("grenos_steam_overlay", CHEMIN)
spec = importlib.util.spec_from_loader("grenos_steam_overlay", chargeur)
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


# La forme de localconfig.vdf telle que Steam l'écrit (4 décembre), valeurs
# neutres : un bloc « apps » de premier niveau, et un autre « apps » plus bas,
# dans Software › Valve › Steam, qui n'est pas celui de l'overlay.
VRAI = '''"UserLocalConfigStore"
{
\t"Broadcast"
\t{
\t\t"Permissions"\t\t"1"
\t}
\t"system"
\t{
\t\t"OverlayLogCleanupDone"\t\t"1"
\t}
\t"Software"
\t{
\t\t"Valve"
\t\t{
\t\t\t"Steam"
\t\t\t{
\t\t\t\t"apps"
\t\t\t\t{
\t\t\t\t\t"284160"
\t\t\t\t\t{
\t\t\t\t\t\t"LastPlayed"\t\t"1796415420"
\t\t\t\t\t}
\t\t\t\t}
\t\t\t}
\t\t}
\t}
\t"WebStorage"
\t{
\t\t"store"\t\t"{\\"version\\":2,\\"data\\":[{\\"appid\\":284160}]}"
\t}
\t"apps"
\t{
\t\t"767560"
\t\t{
\t\t\t"UseSteamControllerConfig"\t\t"1"
\t\t}
\t}
}
'''
NOUVEAU_JEU = '\n\t\t"284160"\n\t\t{\n\t\t\t"OverlayAppEnable"\t\t"0"\n\t\t}'


def overlay(texte, jeu="284160"):
    _, valeurs = m.lire_vdf(texte)
    place = valeurs.get(m.APPS + (jeu, "overlayappenable"))
    return texte[place[0]:place[1]] if place else None


print("steam overlay :")
verifier(overlay(VRAI) is None, "le fichier de départ : pas de réglage (overlay allumé)")

nouveau, change = m.regler(VRAI)
verifier(change and overlay(nouveau) == "0", "overlay coupé pour BeamNG.drive")
verifier('\t"apps"\n\t{' + NOUVEAU_JEU + '\n\t\t"767560"' in nouveau,
         "en tête du bloc apps de premier niveau, à la tabulation de Steam")
verifier(nouveau.replace(NOUVEAU_JEU, "", 1) == VRAI, "rien d'autre ne bouge")
verifier(m.regler(nouveau) == (nouveau, False), "une seconde fois : rien à changer")
verifier('"LastPlayed"\t\t"1796415420"\n\t\t\t\t\t}' in nouveau,
         "le « apps » de Software › Valve › Steam n'est pas touché")

avec_bloc = VRAI.replace('\t\t"767560"\n', '\t\t"284160"\n\t\t{\n\t\t\t"LaunchOptions"\t\t"-x"\n\t\t}\n\t\t"767560"\n')
regle, change = m.regler(avec_bloc)
verifier(change and overlay(regle) == "0"
         and '"284160"\n\t\t{\n\t\t\t"OverlayAppEnable"\t\t"0"\n\t\t\t"LaunchOptions"\t\t"-x"' in regle,
         "le jeu a déjà son bloc : la valeur y est ajoutée, ses options gardées")
verifier(regle.count('"284160"') == avec_bloc.count('"284160"'), "et le bloc du jeu n'est pas doublé")

for choix in ("1", "0"):
    deja = VRAI.replace('\t\t"767560"\n', f'\t\t"284160"\n\t\t{{\n\t\t\t"overlayappenable"\t\t"{choix}"\n\t\t}}\n\t\t"767560"\n')
    verifier(m.regler(deja) == (deja, False), f"une valeur « {choix} » déjà là (casse de Steam ou non) : le choix de la personne, gardé")

sans_apps = VRAI[:VRAI.index('\t"apps"\n\t{\n\t\t"767560"')] + "}\n"
cree, change = m.regler(sans_apps)
verifier(change and overlay(cree) == "0", "sans bloc apps (compte neuf) : il est créé")
verifier(cree.startswith('"UserLocalConfigStore"\n{\n\t"apps"\n\t{' + NOUVEAU_JEU + '\n\t}\n\t"Broadcast"'),
         "dans UserLocalConfigStore, à sa tabulation")

deux, change = m.regler(VRAI, jeux={"284160": "a", "1": "b"})
verifier(change and overlay(deux) == "0" and overlay(deux, "1") == "0", "plusieurs jeux : chacun le sien")

for mauvais, quoi in (("", "vide"), ('"autre"\n{\n}\n', "un autre fichier"),
                      ('"UserLocalConfigStore"\n{\n\t"apps"\n\t{\n', "coupé"),
                      (VRAI.replace('"Permissions"', 'Permissions'), "un mot sans guillemets"),
                      (VRAI + "}\n", "une accolade en trop")):
    try:
        m.regler(mauvais)
        verifier(False, f"illisible ({quoi}) : refusé")
    except ValueError:
        verifier(True, f"illisible ({quoi}) : refusé")

with tempfile.TemporaryDirectory() as d:
    steam, etat = f"{d}/Steam", f"{d}/etat/steam-overlay"
    config = f"{steam}/userdata/12345678/config/localconfig.vdf"
    autre = f"{steam}/userdata/87654321/config/localconfig.vdf"
    appels = []

    def passe(tourne=False):
        def regarde():
            appels.append(1)
            return tourne
        return m.passe(steam=steam, etat=etat, tourne=regarde)

    verifier(passe() is None and not os.path.exists(etat),
             "Steam jamais ouvert (pas de compte) : on attend, rien n'est noté")
    os.makedirs(os.path.dirname(config))
    open(config, "w").write(VRAI)
    verifier(passe(tourne=True) is None and open(config).read() == VRAI and not os.path.exists(etat),
             "Steam ouvert : rien n'est écrit (il réécrirait localconfig.vdf)")
    verifier(passe() == "écrit" and overlay(open(config).read()) == "0", "Steam fermé : écrit")
    verifier(open(f"{config}.avant-grenos").read() == VRAI, "l'ancien localconfig.vdf gardé à côté")
    verifier(open(etat).read() == "12345678\n", "le compte noté comme fait")

    # La personne rallume l'overlay : Steam peut aussi bien effacer la valeur.
    open(config, "w").write(VRAI)
    appels.clear()
    verifier(passe() == "fait" and open(config).read() == VRAI and not appels,
             "rallumé par la personne : jamais recoupé")

    # Un second compte Steam se connecte : lui aussi, une fois, l'autre intact.
    os.makedirs(os.path.dirname(autre))
    open(autre, "w").write(VRAI)
    verifier(passe() == "écrit" and overlay(open(autre).read()) == "0" and open(config).read() == VRAI
             and open(etat).read() == "12345678\n87654321\n",
             "un nouveau compte : réglé à son tour, le premier laissé tel quel")

    # Déjà coupé dans Steam : noté, rien d'écrit, Steam pas même regardé.
    os.remove(etat)
    os.remove(f"{config}.avant-grenos")
    os.remove(f"{autre}.avant-grenos")
    open(config, "w").write(nouveau)
    open(autre, "w").write(nouveau)
    appels.clear()
    verifier(passe() == "déjà" and open(config).read() == nouveau and os.path.exists(etat)
             and not os.path.exists(f"{config}.avant-grenos") and not appels,
             "déjà coupé : noté, localconfig.vdf n'est pas touché")

    # Un localconfig.vdf illisible : on n'y touche pas, et on réessaiera.
    os.remove(etat)
    open(config, "w").write('"UserLocalConfigStore"\n{\n')
    try:
        passe()
        verifier(False, "localconfig.vdf illisible : refusé")
    except ValueError:
        verifier(open(config).read() == '"UserLocalConfigStore"\n{\n' and not os.path.exists(etat),
                 "localconfig.vdf illisible : rien n'est écrit ni noté")

if FAUTES:
    print(f"steam overlay : {FAUTES} faute(s) sur {CAS} cas")
    sys.exit(1)
print(f"steam overlay : {CAS} cas, 0 faute")
