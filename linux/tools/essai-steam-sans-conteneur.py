#!/usr/bin/env python3
"""grenos-steam-sans-conteneur, sans Steam (4 décembre).

    python3 linux/tools/essai-steam-sans-conteneur.py

Les écrans des voitures de BeamNG.drive (« NO TEXTURE » sur le volant)
restaient vides : le Chromium intégré du jeu tombait dans le conteneur de
Steam. Le veilleur pose une option de lancement qui, Steam fermé, fait partir
le jeu hors du conteneur, sans LD_AUDIT ni overlay. Ici : l'option elle-même,
EXÉCUTÉE avec sh sur la commande que Steam donne vraiment (relevée chez
Grenofar le 4 décembre), sur Proton et sur d'autres formes qu'elle doit
laisser passer ; son écriture dans localconfig.vdf et sa relecture ; le choix
de la personne respecté ; une passe complète — rien tant que Steam tourne, une
fois par compte, rien sur un fichier illisible.
"""
import importlib.machinery
import importlib.util
import os
import subprocess
import sys
import tempfile

ICI = os.path.dirname(os.path.abspath(__file__))
CHEMIN = os.path.join(ICI, "../config/includes.chroot/usr/lib/grenos/grenos-steam-sans-conteneur")
chargeur = importlib.machinery.SourceFileLoader("grenos_steam_sans_conteneur", CHEMIN)
spec = importlib.util.spec_from_loader("grenos_steam_sans_conteneur", chargeur)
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


def lancer(commande_steam, dossier):
    """Ce que fait Steam : %command% remplacé, puis sh -c, dans le dossier du
    jeu, avec son environnement (LD_AUDIT, LD_PRELOAD, couche de l'overlay)."""
    env = dict(os.environ, LD_AUDIT="/nulle/part/libshared-library-guard.so",
               LD_PRELOAD="", ENABLE_VK_LAYER_VALVE_steam_overlay_1="1",
               SteamAppId="284160")
    sortie = subprocess.run(["sh", "-c", m.LANCEMENT.replace("%command%", commande_steam)],
                            capture_output=True, text=True, cwd=dossier, env=env, timeout=20)
    return sortie.stdout.strip()


print("steam sans conteneur :")
with tempfile.TemporaryDirectory() as d:
    jeu = os.path.join(d, "Steam Library/common/BeamNG.drive")
    os.makedirs(f"{jeu}/BinLinux")
    with open(f"{jeu}/BinLinux/BeamNG.drive.x64", "w") as f:
        f.write('#!/bin/sh\necho "JEU|$(pwd)|$*|audit=${LD_AUDIT-absent}|preload=${LD_PRELOAD-absent}'
                '|couche=${ENABLE_VK_LAYER_VALVE_steam_overlay_1-absente}|appid=$SteamAppId"\n')
    with open(f"{d}/chaine", "w") as f:
        f.write('#!/bin/sh\necho "STEAM|$*|audit=${LD_AUDIT-absent}"\n')
    os.chmod(f"{jeu}/BinLinux/BeamNG.drive.x64", 0o755)
    os.chmod(f"{d}/chaine", 0o755)
    binaire = f"'{jeu}/BinLinux/BeamNG.drive.x64'"

    # La commande que Steam a donnée chez Grenofar (console_log.txt, 23:05:46),
    # chemins remplacés ; deux espaces avant le jeu, comme dans l'original.
    native = (f"{d}/chaine -- /s/steamrt64/reaper SteamLaunch AppId=284160 -- "
              f"'/s/common/SteamLinuxRuntime_sniper'/_v2-entry-point --verb=waitforexitandrun --  "
              f"{binaire} -forceCloud on")
    sortie = lancer(native, d)
    champs = sortie.split("|")
    verifier(champs[0] == "JEU", "la chaîne du runtime : le jeu part directement")
    verifier(len(champs) > 2 and champs[1] == jeu, "depuis son dossier (chemin avec espace compris)")
    verifier(len(champs) > 2 and champs[2] == "-forceCloud on", "avec les arguments que Steam lui donne")
    verifier("audit=absent" in sortie and "preload=absent" in sortie and "couche=absente" in sortie,
             "sans LD_AUDIT, LD_PRELOAD ni couche de l'overlay")
    verifier("appid=284160" in sortie, "le reste de l'environnement de Steam est gardé (SteamAppId)")

    proton = (f"{d}/chaine -- reaper SteamLaunch AppId=284160 -- '/s/SLR'/_v2-entry-point "
              f"--verb=waitforexitandrun -- '/s/proton' waitforexitandrun '{jeu}/Bin64/BeamNG.drive.x64.exe'")
    verifier(lancer(proton, d).startswith("STEAM|"), "Proton : la commande de Steam passe telle quelle")
    sans = f"{d}/chaine -- reaper SteamLaunch AppId=284160 -- {binaire} -forceCloud on"
    verifier(lancer(sans, d).startswith("STEAM|"), "sans runtime : la commande de Steam passe telle quelle")
    autre = f"{d}/chaine --verb=waitforexitandrun -- /s/autre.x64"
    verifier(lancer(autre, d).startswith("STEAM|"), "un autre jeu : la commande passe telle quelle")
    verifier(lancer(proton, d).endswith("audit=/nulle/part/libshared-library-guard.so"),
             "et dans ces cas, l'environnement de Steam n'est pas touché")

VRAI = '''"UserLocalConfigStore"
{
\t"Broadcast"
\t{
\t\t"Permissions"\t\t"1"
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
\t"apps"
\t{
\t\t"284160"
\t\t{
\t\t\t"OverlayAppEnable"\t\t"0"
\t\t}
\t}
}
'''


def option(texte):
    _, valeurs = m.lire_vdf(texte)
    place = valeurs.get(m.APPS + ("284160", "launchoptions"))
    return m.lire_valeur(texte[place[0]:place[1]]) if place else None


verifier(option(VRAI) is None, "le fichier de départ : pas d'option de lancement")
nouveau, change = m.regler(VRAI)
verifier(change and option(nouveau) == m.LANCEMENT, "l'option écrite se relit à l'identique (guillemets échappés)")
verifier('\t\t\t\t\t"284160"\n\t\t\t\t\t{\n\t\t\t\t\t\t"LaunchOptions"' in nouveau,
         "dans Software › Valve › Steam › apps › 284160, à la tabulation de Steam")
verifier('\t\t"284160"\n\t\t{\n\t\t\t"OverlayAppEnable"\t\t"0"\n\t\t}' in nouveau,
         "le bloc « apps » du haut (l'overlay) n'est pas touché")
ligne = nouveau.split("\n")[[i for i, l in enumerate(nouveau.split("\n")) if "LaunchOptions" in l][0]]
verifier(nouveau.replace(ligne + "\n", "", 1) == VRAI, "rien d'autre ne bouge")
verifier(m.regler(nouveau) == (nouveau, False), "une seconde fois : rien à changer")

for choix in ("-novid", ""):
    deja = VRAI.replace('"LastPlayed"', f'"launchoptions"\t\t"{choix}"\n\t\t\t\t\t\t"LastPlayed"')
    verifier(m.regler(deja) == (deja, False), f"une option « {choix or 'vide'} » déjà là : le choix de la personne, gardé")

sans_jeu = VRAI.replace('\t\t\t\t\t"284160"\n\t\t\t\t\t{\n\t\t\t\t\t\t"LastPlayed"\t\t"1796415420"\n\t\t\t\t\t}\n', "")
cree, change = m.regler(sans_jeu)
verifier(change and option(cree) == m.LANCEMENT, "jeu jamais lancé : son bloc est créé")
sans_apps = sans_jeu.replace('\t\t\t\t"apps"\n\t\t\t\t{\n\t\t\t\t}\n', "")
cree, change = m.regler(sans_apps)
verifier(change and option(cree) == m.LANCEMENT and cree.count('"apps"') == 2, "sans bloc apps : il est créé dans Steam")

for mauvais, quoi in (("", "vide"), ('"autre"\n{\n}\n', "un autre fichier"),
                      ('"UserLocalConfigStore"\n{\n\t"Software"\n\t{\n', "coupé"),
                      (VRAI + "}\n", "une accolade en trop")):
    try:
        m.regler(mauvais)
        verifier(False, f"illisible ({quoi}) : refusé")
    except ValueError:
        verifier(True, f"illisible ({quoi}) : refusé")

with tempfile.TemporaryDirectory() as d:
    steam, etat = f"{d}/Steam", f"{d}/etat/steam-sans-conteneur"
    config = f"{steam}/userdata/12345678/config/localconfig.vdf"
    autre = f"{steam}/userdata/87654321/config/localconfig.vdf"
    appels = []

    def passe(tourne=False):
        def regarde():
            appels.append(1)
            return tourne
        return m.passe(steam=steam, etat=etat, tourne=regarde)

    verifier(passe() is None and not os.path.exists(etat), "Steam jamais ouvert (pas de compte) : on attend")
    os.makedirs(os.path.dirname(config))
    open(config, "w").write(VRAI)
    verifier(passe(tourne=True) is None and open(config).read() == VRAI, "Steam ouvert : rien n'est écrit")
    verifier(passe() == "écrit" and option(open(config).read()) == m.LANCEMENT, "Steam fermé : écrit")
    verifier(open(f"{config}.avant-grenos").read() == VRAI, "l'ancien localconfig.vdf gardé à côté")
    verifier(open(etat).read() == "12345678\n", "le compte noté comme fait")

    open(config, "w").write(VRAI)
    appels.clear()
    verifier(passe() == "fait" and open(config).read() == VRAI and not appels,
             "option retirée par la personne : jamais reposée")

    os.makedirs(os.path.dirname(autre))
    open(autre, "w").write(VRAI)
    verifier(passe() == "écrit" and option(open(autre).read()) == m.LANCEMENT and open(config).read() == VRAI,
             "un nouveau compte : réglé à son tour, le premier laissé tel quel")

    os.remove(etat)
    open(config, "w").write('"UserLocalConfigStore"\n{\n')
    try:
        passe()
        verifier(False, "localconfig.vdf illisible : refusé")
    except ValueError:
        verifier(open(config).read() == '"UserLocalConfigStore"\n{\n' and not os.path.exists(etat),
                 "localconfig.vdf illisible : rien n'est écrit ni noté")

if FAUTES:
    print(f"steam sans conteneur : {FAUTES} faute(s) sur {CAS} cas")
    sys.exit(1)
print(f"steam sans conteneur : {CAS} cas, 0 faute")
