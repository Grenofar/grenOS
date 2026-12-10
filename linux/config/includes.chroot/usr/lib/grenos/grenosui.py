"""Ce qui donne son visage à grenOS : les couleurs, le texte, les fenêtres.

Toutes les fenêtres du système — l'accueil, les Réglages, GrenPlace, la barre,
le bureau — passent par ici. Un seul endroit décide de la teinte du fond, du
rayon des coins, du rythme des espacements et de la façon dont un bouton réagit
au survol ; changer le style, c'est changer ce fichier, et tout le système suit.

Deux principes tiennent tout le reste :

  - **Le jour et la nuit sont deux palettes, pas deux thèmes.** Le code ne
    connaît que des rôles — fond, texte, accent —, jamais des codes couleur.
  - **Rien de ce qui est beau ici ne coûte cher.** Pas de flou, pas de grandes
    ombres portées, pas de transparence entre fenêtres : uniquement des
    dégradés courts, des bordures et des transitions de couleur, que le
    processeur dessine sans effort. C'est ce qui permet d'avoir une interface
    soignée *et* fluide sur une machine sans accélération 3D.
"""
import os
import shlex
import subprocess
import sys

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
from gi.repository import Gdk, GLib, Gtk  # noqa: E402

REGLAGES = os.path.expanduser("~/.config/grenos")
IDENTITE = "/etc/grenos/identite"

# La deuxième édition (19 novembre) : les couleurs du portfolio de Grenofar
# (un site personnel), les mêmes que style.css de grenos-ui. La barre, le
# menu et les panneaux natifs les lisent ici (natif/src/theme.rs).
NUIT = {
    "fond": "#07080d",
    "fond-haut": "#0f121b",
    "fond-clair": "#151927",
    "fond-creux": "#05060a",
    "bord": "#1b1f2c",
    "bord-clair": "#2a2f42",
    "texte": "#e7e9f1",
    "texte-faible": "#9aa1b5",
    "accent": "#7c5cff",
    "accent-clair": "#a796ff",
    "accent-sombre": "#5b3fe0",
    "second": "#22d3ee",
    "survol": "#181c29",
    "danger": "#ef4d5e",
    "reussi": "#2bc48a",
    "ombre": "rgba(0, 0, 0, 0.45)",
}

JOUR = {
    "fond": "#f3f6fc",
    "fond-haut": "#ffffff",
    "fond-clair": "#ffffff",
    "fond-creux": "#e9eef8",
    "bord": "#d7dee9",
    "bord-clair": "#c5cfdf",
    "texte": "#0f1729",
    "texte-faible": "#5a6880",
    "accent": "#2563eb",
    "accent-clair": "#3b82f6",
    "accent-sombre": "#1e40af",
    "second": "#7c4df0",
    "survol": "#e6ecf8",
    "danger": "#d02a3a",
    "reussi": "#10916a",
    "ombre": "rgba(15, 23, 41, 0.14)",
}

MODELE = """
* {
    font-family: "Inter", "DejaVu Sans", sans-serif;
    font-size: 14px;
}

window, .fenetre { background-color: @fond; color: @texte; }

/* ---- Le texte : une échelle, et on s'y tient --------------------------- */
.titre {
    font-size: 27px;
    font-weight: 800;
    letter-spacing: -0.5px;
    color: @texte;
}
.sous { font-size: 13.5px; color: @texte-faible; }
.section {
    font-size: 11px;
    font-weight: 800;
    letter-spacing: 1.2px;
    color: @texte-faible;
}
.entree-titre { font-weight: 600; }
.grand-chiffre { font-size: 22px; font-weight: 700; color: @accent-clair; }

/* ---- La carte : l'unité de mise en page de tout le système ------------- */
.carte {
    background-image: linear-gradient(to bottom, @fond-clair, @fond-haut);
    border: 1px solid @bord;
    border-radius: 16px;
    padding: 18px;
}
.carte:hover { border-color: @bord-clair; }

.carte-accent {
    background-image: linear-gradient(135deg, alpha(@accent, 0.18), alpha(@second, 0.14));
    border: 1px solid alpha(@accent, 0.45);
    border-radius: 18px;
    padding: 20px;
}

/* ---- Les boutons ------------------------------------------------------- */
/* `background-image: none` n'est pas une coquetterie : le thème GTK du
   système peint ses boutons avec une image de dégradé, et une image couvre la
   couleur de fond. Sans cette ligne, tous nos boutons restent gris. */
button, .bouton {
    color: @texte;
    background-color: @fond-clair;
    background-image: none;
    border: 1px solid @bord;
    border-radius: 12px;
    padding: 10px 18px;
    font-weight: 600;
    box-shadow: none;
    text-shadow: none;
    transition: background-color 140ms ease, border-color 140ms ease, color 140ms ease;
}
button:hover, .bouton:hover {
    background-color: @survol;
    background-image: none;
    border-color: @accent;
}
button:active {
    background-color: @accent-sombre;
    background-image: none;
    color: #ffffff;
    border-color: @accent-sombre;
}
button:disabled {
    color: @texte-faible;
    background-color: @fond-creux;
    background-image: none;
    border-color: @bord;
}

.principal {
    background-image: linear-gradient(to bottom, @accent-clair, @accent);
    color: #ffffff;
    border: 1px solid @accent-sombre;
}
.principal:hover {
    background-image: linear-gradient(to bottom, @accent-clair, @accent-clair);
    border-color: @accent;
}
.principal:disabled {
    background-image: none;
    background-color: @fond-creux;
    color: @texte-faible;
    border-color: @bord;
}

.discret {
    background-color: transparent;
    background-image: none;
    border-color: transparent;
    font-weight: 500;
}
.discret:hover { background-color: @survol; border-color: @bord; }

.danger { color: @danger; border-color: alpha(@danger, 0.4); }
.danger:hover { background-color: @danger; background-image: none; color: #ffffff; }

/* ---- Les champs -------------------------------------------------------- */
entry {
    background-color: @fond-creux;
    background-image: none;
    color: @texte;
    border: 1px solid @bord;
    border-radius: 12px;
    padding: 11px 14px;
    caret-color: @accent;
    transition: border-color 140ms ease;
}
entry:focus { border-color: @accent; }
entry image { color: @texte-faible; }

.apercu {
    font-family: "Hack", monospace;
    color: @accent-clair;
    font-size: 16px;
    letter-spacing: 0.3px;
}
.erreur { color: @danger; font-size: 13px; }
.reussi { color: @reussi; font-size: 13px; }

/* ---- Les listes et les onglets latéraux -------------------------------- */
stacksidebar {
    background-color: @fond-creux;
    border-right: 1px solid @bord;
}
stacksidebar list { background-color: transparent; }
stacksidebar row {
    border-radius: 10px;
    margin: 3px 8px;
    padding: 9px 12px;
    color: @texte-faible;
    transition: background-color 130ms ease, color 130ms ease;
}
stacksidebar row:hover { background-color: @survol; color: @texte; }
stacksidebar row:selected {
    background-image: linear-gradient(to right, alpha(@accent, 0.30), alpha(@accent, 0.14));
    color: @texte;
    box-shadow: inset 3px 0 0 @accent;
}
stacksidebar row label { font-weight: 600; }

/* ---- Les barres de défilement, fines et discrètes ---------------------- */
scrollbar { background-color: transparent; border: none; }
scrollbar slider {
    background-color: @bord-clair;
    border-radius: 10px;
    min-width: 8px;
    min-height: 34px;
    border: 3px solid transparent;
    background-clip: padding-box;
}
scrollbar slider:hover { background-color: @accent; }

/* ---- Le reste ---------------------------------------------------------- */
separator { background-color: @bord; min-height: 1px; min-width: 1px; }

progressbar trough {
    background-color: @fond-creux;
    border: 1px solid @bord;
    border-radius: 999px;
    min-height: 10px;
}
progressbar progress {
    background-image: linear-gradient(to right, @accent, @second);
    border-radius: 999px;
    min-height: 10px;
}

switch {
    background-color: @fond-creux;
    border: 1px solid @bord;
    border-radius: 999px;
}
switch:checked { background-color: @accent; border-color: @accent; }
switch slider { border-radius: 999px; }

scale trough {
    background-color: @fond-creux;
    border: 1px solid @bord;
    border-radius: 999px;
    min-height: 8px;
}
scale highlight {
    background-image: linear-gradient(to right, @accent, @accent-clair);
    border-radius: 999px;
}
scale slider {
    background-color: #ffffff;
    border: 1px solid @bord-clair;
    border-radius: 999px;
    min-width: 18px;
    min-height: 18px;
}

expander title { color: @texte-faible; font-weight: 600; }
expander title:hover { color: @texte; }

textview, textview text {
    background-color: @fond-creux;
    color: @texte-faible;
    font-family: "Hack", monospace;
    font-size: 12.5px;
}

/* LES INFOBULLES (9 décembre). Grenofar : « du texte en blanc sur fond blanc
   en thème clair » et « problème avec les border-radius des aperçus de nom
   d'app ». Adwaita (gtk-contained.css) écrit `tooltip * { color: white }`, une
   ombre de texte noire, `tooltip.background` sombre, et arrondit le CADRE
   d'une infobulle composée à 5 px (`tooltip.csd decoration`) : notre bulle
   claire gardait son texte blanc, et ses coins à 10 px sortaient d'un cadre
   à 5 px. Chaque nœud est donc dit ici, au même rayon. */
tooltip, tooltip.background {
    background-color: @fond-haut;
    background-clip: padding-box;
    border: 1px solid @bord;
    border-radius: 10px;
    box-shadow: none;
    color: @texte;
    text-shadow: none;
}
tooltip * {
    background-color: transparent;
    color: @texte;
    text-shadow: none;
}
tooltip decoration, tooltip.csd decoration {
    background-color: transparent;
    border-radius: 10px;
    box-shadow: none;
}

menu, .menu {
    background-color: @fond-haut;
    border: 1px solid @bord;
    border-radius: 12px;
    padding: 6px;
}
menuitem {
    border-radius: 8px;
    padding: 8px 12px;
    color: @texte;
}
menuitem:hover { background-color: @accent; color: #ffffff; }

/* L'anneau qui marque la personne : une pastille avec son initiale. */
.avatar {
    background-image: linear-gradient(135deg, @accent, @second);
    color: #ffffff;
    font-size: 19px;
    font-weight: 800;
    border-radius: 999px;
    padding: 10px 16px;
}
"""


# Les couleurs d'accent proposées par l'assistant et grenos-ui — les MÊMES
# valeurs que `style.css` de grenos-ui. Choisir « violet » au premier écran
# doit se voir partout, y compris dans les fenêtres qui n'ont pas encore migré.
ACCENTS = {
    "violet": ("#7c5cff", "#a796ff", "#5b3fe0", "#22d3ee"),
    "bleu": ("#3b82f6", "#7cb0ff", "#1d4ed8", "#22d3ee"),
    "vert": ("#10b981", "#4ade9f", "#047857", "#22d3ee"),
    "orange": ("#f97316", "#fdae6b", "#c2410c", "#fbbf24"),
    "rose": ("#ec4899", "#f58ac4", "#be185d", "#a855f7"),
    "cyan": ("#06b6d4", "#5ad8ee", "#0e7490", "#7c5cff"),
}


def _reglage(nom):
    try:
        with open(os.path.join(REGLAGES, nom), encoding="utf-8") as fichier:
            return fichier.read().strip()
    except OSError:
        return ""


def palette():
    """La palette du moment : nuit par défaut, jour si choisi, et l'accent."""
    base = dict(JOUR if _reglage("theme") == "jour" else NUIT)
    accent = ACCENTS.get(_reglage("accent"))
    if accent:
        base["accent"], base["accent-clair"], base["accent-sombre"], base["second"] = accent
    return base


def feuille(couleurs=None):
    """Le CSS complet, les noms de rôles remplacés par les couleurs choisies."""
    couleurs = couleurs or palette()
    entete = "".join(f"@define-color {nom} {valeur};\n" for nom, valeur in couleurs.items())
    return (entete + MODELE).encode("utf-8")


def charger(fournisseur, css):
    """Charge une feuille de style sans jamais faire tomber le programme.

    GTK refuse une feuille entière pour une seule propriété qu'il ne connaît
    pas, et PyGObject transforme ce refus en exception. Une faute de style ne
    doit pas coûter un bureau : on la signale sur la sortie d'erreur, et on
    continue sans elle. Le vrai garde-fou est ailleurs — la construction de
    l'image vérifie toutes nos feuilles et refuse de produire une image dont
    le style ne se charge pas.
    """
    try:
        fournisseur.load_from_data(css if isinstance(css, bytes) else css.encode("utf-8"))
        return True
    except GLib.Error as souci:
        print(f"grenos: style refuse par GTK : {souci}", file=sys.stderr)
        return False


def nommer():
    """Chaque programme dit son nom aux fenêtres qu'il ouvre.

    Nos programmes commencent par `#!/usr/bin/env python3`, et GTK annonçait
    donc **toutes** nos fenêtres sous la même classe : « python3 ». La barre
    des tâches, qui reconnaît une application à cette classe, les rangeait
    toutes ensemble — Bienvenue, le gestionnaire de tâches et GrenPlace dans
    une seule tuile — et aucune ne rejoignait jamais son icône épinglée.

    C'est la cause commune de deux choses qu'il avait signalées : « les apps
    ouvertes ont leur logo en bas qui n'est pas le leur », et le petit trait
    sous une application déjà épinglée qui n'apparaissait pas. Vu en comptant
    les tuiles sur une capture : quatre épinglées, et une seule pour trois
    fenêtres.

    À appeler avant d'ouvrir quoi que ce soit — la classe est lue quand la
    fenêtre est créée, pas après.
    """
    nom = os.path.basename(sys.argv[0]) or "grenos"
    GLib.set_prgname(nom)
    Gdk.set_program_class(nom)
    return nom


def marque_du_programme(nom):
    """L'icône qu'une fenêtre de ce programme doit porter.

    Trois réponses, dans cet ordre : une icône qui porte son nom si nous en
    avons dessiné une ; sinon celle que déclare son entrée de menu ; sinon la
    marque du système.

    Le deuxième cas manquait, et cela se voyait : les Réglages portaient une
    clé à molette dans la barre des tâches — l'icône de leur `.desktop` — et
    le G de grenOS dans leur barre de titre. La même application avec deux
    visages, c'est-à-dire exactement ce que Grenofar reprochait.
    """
    # On repasse par le thème, et c'est une marche arrière assumée.
    #
    # J'avais remplacé cet appel par une lecture de répertoire, parce que le
    # chronomètre montrait 610 ms passées ici à chaque lancement. Le total n'a
    # pas bougé d'un millimètre : GTK charge le thème plus tard, quand la
    # fenêtre réclame ses icônes. Le temps s'était seulement déplacé de la
    # colonne « icone » vers la colonne « fenetre » — exactement le risque que
    # j'avais écrit avant de mesurer.
    #
    # **Et pour GrenPlace, c'était pire : 900 ms devenus 2740.** Il construit
    # 42 tuiles avant de s'afficher, chacune réclamant une icône ; le thème se
    # chargeait donc au milieu de cette boucle au lieu d'être déjà chaud. Cet
    # appel, qu'on prenait pour un coût, était en fait un PRÉCHAUFFAGE : il
    # paie une fois ce que la suite aurait payé plus cher, morceau par morceau.
    #
    # Ce qui reste vrai, et qui est le vrai sujet : le thème Papirus coûte
    # ~610 ms au premier accès, dans chaque application. Le supprimer demande
    # de changer de thème d'icônes, c'est-à-dire de changer l'allure du
    # système — un arbitrage pour Grenofar, pas une optimisation.
    theme = Gtk.IconTheme.get_default()
    if theme.has_icon(nom):
        return nom
    entree = f"/usr/share/applications/{nom}.desktop"
    try:
        with open(entree, encoding="utf-8") as fichier:
            for ligne in fichier:
                if ligne.startswith("Icon="):
                    declare = ligne.split("=", 1)[1].strip()
                    # Le thème est déjà chaud depuis la ligne ci-dessus :
                    # cette vérification ne coûte plus rien, et elle garde le
                    # repli sur notre marque quand le nom déclaré ne désigne
                    # rien.
                    if declare and theme.has_icon(declare):
                        return declare
                    break
    except OSError:
        pass
    return "grenos"


def habiller(couleurs=None):
    """Applique le style à tout l'écran : toute fenêtre ouverte ensuite le suit.

    Et la marque avec. `fenetre()` posait l'icône, mais une seule application
    s'en servait : les autres construisent leur fenêtre elles-mêmes, et
    portaient donc l'icône générique de GTK — dans leur barre de titre comme
    dans la barre des tâches. Le défaut se voyait sur chaque capture sans que
    personne ne le nomme. Une icône par défaut vaut pour toutes les fenêtres
    ouvertes ensuite, et chaque programme passe par ici.
    """
    # Chaque application porte sa propre marque quand elle en a une, et celle
    # du système sinon. On le décide en demandant au thème s'il connaît une
    # icône du nom du programme — une liste écrite à la main vieillirait au
    # premier programme ajouté, et personne ne s'en apercevrait.
    Gtk.Window.set_default_icon_name(marque_du_programme(nommer()))
    # Quatrième repère, et il devrait être le dernier.
    #
    # `habiller()` coûte 620 à 641 ms dans les six applications — une constante,
    # donc un travail fixe et non proportionnel à ce que chacune affiche. Deux
    # choses seulement se passent ici : demander au thème d'icônes s'il connaît
    # un nom, et faire analyser notre feuille de style par GTK. Papirus compte
    # des dizaines de milliers d'entrées, et le premier accès au thème les
    # charge ; la feuille, elle, fait quelques centaines de lignes. Le soupçon
    # penche d'un côté, mais un soupçon n'est pas une mesure.
    global APRES_ICONE
    if APRES_ICONE is None:
        APRES_ICONE = _age_du_processus()
    fournisseur = Gtk.CssProvider()
    charger(fournisseur, feuille(couleurs))
    Gtk.StyleContext.add_provider_for_screen(
        Gdk.Screen.get_default(), fournisseur, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION
    )
    # Troisième repère du chronomètre, posé après que la mesure précédente a
    # renversé l'hypothèse.
    #
    # On croyait le temps perdu dans Python et GTK : la mesure a répondu
    # 110 ms, et sept cents à mille millisecondes DANS NOTRE CODE. Reste à
    # savoir si c'est l'habillage — lire le thème, fabriquer la feuille de
    # style, la faire analyser par GTK — ou la fenêtre que chaque application
    # construit ensuite. Les deux se corrigent, mais pas de la même façon.
    global APRES_HABILLAGE
    if APRES_HABILLAGE is None:
        APRES_HABILLAGE = _age_du_processus()
    return fournisseur


def ajouter_style(css, couleurs=None):
    """Ajoute un style propre à une fenêtre, par-dessus celui du système."""
    couleurs = couleurs or palette()
    entete = "".join(f"@define-color {nom} {valeur};\n" for nom, valeur in couleurs.items())
    fournisseur = Gtk.CssProvider()
    charger(fournisseur, entete + css)
    Gtk.StyleContext.add_provider_for_screen(
        Gdk.Screen.get_default(), fournisseur, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION + 1
    )
    return fournisseur


def identite():
    """Le nom choisi au premier démarrage : compte, nom affiché, machine."""
    valeurs = {"login": os.environ.get("USER", "grenos"), "nom": "", "machine": "grenos"}
    try:
        with open(IDENTITE, encoding="utf-8") as fichier:
            for ligne in fichier:
                if "=" in ligne:
                    cle, valeur = ligne.strip().split("=", 1)
                    valeurs[cle.strip()] = valeur.strip()
    except OSError:
        pass
    return valeurs


def adresse():
    """Ce qui s'écrit dans le terminal et sur l'écran de connexion : nom@machine."""
    valeurs = identite()
    return f"{valeurs['login']}@{valeurs['machine']}"


def lancer(commande, terminal=False):
    """Lance une commande détachée : si elle meurt, ce qui l'a lancée survit."""
    if terminal:
        commande = f"x-terminal-emulator -e {commande}"
    return subprocess.Popen(["/bin/sh", "-c", commande], start_new_session=True)


def dire(texte):
    """Dit une phrase au journal de la machine, quoi qu'elle contienne.

    Chaque programme construisait sa commande à la main, ce qui marche tant
    que le texte n'a pas d'apostrophe. Le magasin voulait dire « (livré avec
    l'image) » : cette apostrophe-là fermait la chaîne du shell au milieu de
    la phrase, et le message se serait perdu sans que rien ne le signale.
    """
    return lancer("grenos-dire " + shlex.quote(str(texte)))


RAYON_COINS = 14


def region_arrondie(largeur, hauteur, rayon=RAYON_COINS):
    """Un rectangle aux coins arrondis, découpé ligne par ligne.

    X11 tourne ici **sans composition** : c'est ce qui rend la souris fluide
    sans carte 3D, et on ne revient pas dessus. Mais sans composition il n'y a
    pas de transparence : un `border-radius` ne fait que *ne pas peindre* les
    coins, et ce qui apparaît dessous est le noir de la fenêtre. Grenofar l'a
    vu du premier coup d'œil : « les bords sont noirs ».

    La seule façon d'avoir de vrais coins arrondis sans composition est de
    retirer les coins **de la fenêtre elle-même**. Les pixels hors de la
    région ne lui appartiennent plus, et c'est le bureau qu'on voit à travers.

    Cette fonction vivait dans `grenos-son`, donc une seule fenêtre en
    profitait. Le 28 septembre, en mesurant les captures, le menu — la surface
    la plus utilisée du système — portait encore **32 pixels noirs purs** dans
    son coin haut gauche et 25 dans le coin droit, quand le panneau de son en
    avait zéro sur ses quatre coins. Le correctif existait ; il n'avait
    simplement jamais été porté. Il est ici maintenant, en un seul exemplaire.
    """
    # Importé ici et pas en tête : `grenosui` est chargé par les douze
    # programmes, et la moitié n'a pas de coins à retirer. On mesure chaque
    # milliseconde d'ouverture depuis le 27, ce n'est pas le moment d'en
    # ajouter à tout le monde pour deux fenêtres.
    import cairo
    region = cairo.Region()
    for y in range(hauteur):
        if y < rayon:
            ecart = rayon - 1 - y
        elif y >= hauteur - rayon:
            ecart = y - (hauteur - rayon)
        else:
            ecart = 0
        creux = rayon - int((rayon * rayon - ecart * ecart) ** 0.5) if ecart else 0
        region.union(cairo.RectangleInt(creux, y, max(1, largeur - 2 * creux), 1))
    return region


def arrondir(fenetre, rayon=RAYON_COINS):
    """Retire les coins de cette fenêtre, et les reretire à chaque taille neuve.

    À rebrancher sur `map-event` et sur `size-allocate` : demander le masque
    avant que X ait affiché la fenêtre ne donne rien — c'est le même piège que
    l'attrape du pointeur, qui échouait en silence pour la même raison.
    """
    def decouper(*_):
        cadre = fenetre.get_window()
        if cadre is None:
            return False
        largeur, hauteur = fenetre.get_size()
        if (largeur, hauteur) == getattr(fenetre, "_coins_retires", None):
            return False
        fenetre._coins_retires = (largeur, hauteur)
        cadre.shape_combine_region(region_arrondie(largeur, hauteur, rayon), 0, 0)
        return False

    fenetre.connect("map-event", decouper)
    fenetre.connect("size-allocate", decouper)
    return decouper


def nombre(valeur, decimales=1):
    """Un nombre écrit en français : la virgule, jamais le point.

    « 2.9 Go de mémoire », « 1.5 % », « 0.5 Go sur 2.9 Go » : trouvé le
    28 septembre en agrandissant les captures du mode Jeux et du gestionnaire
    de tâches, après des semaines à l'écran. C'est exactement la faute sans
    accent — ça se lit encore, donc personne ne la voit.
    """
    return ("%.*f" % (decimales, valeur)).replace(".", ",")


def icone(nom, taille=24):
    """L'image d'un nom d'icône du système, ou rien si le thème ne l'a pas."""
    if not nom:
        return None
    try:
        pixbuf = Gtk.IconTheme.get_default().load_icon(
            nom, taille, Gtk.IconLookupFlags.FORCE_SIZE)
        return Gtk.Image.new_from_pixbuf(pixbuf)
    except GLib.Error:
        return None


def titre(texte, sous_texte=""):
    """Le bloc de tête d'une fenêtre : un titre, et une phrase qui explique."""
    boite = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
    etiquette = Gtk.Label(label=texte, xalign=0)
    etiquette.get_style_context().add_class("titre")
    boite.pack_start(etiquette, False, False, 0)
    if sous_texte:
        sous = Gtk.Label(label=sous_texte, xalign=0)
        sous.get_style_context().add_class("sous")
        sous.set_line_wrap(True)
        boite.pack_start(sous, False, False, 0)
    return boite


def avatar(nom, taille=20):
    """La pastille à l'initiale : ce qui rend une machine personnelle."""
    lettre = (nom or "?").strip()[:1].upper() or "?"
    etiquette = Gtk.Label(label=lettre)
    etiquette.get_style_context().add_class("avatar")
    etiquette.set_size_request(taille * 2, taille * 2)
    return etiquette


def carte(*enfants, espace=10, genre="carte"):
    """Un bloc encadré : l'unité de mise en page de tout le système."""
    boite = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=espace)
    boite.get_style_context().add_class(genre)
    for enfant in enfants:
        boite.pack_start(enfant, False, False, 0)
    return boite


def bouton(texte, action=None, genre="", nom_icone="", taille_icone=18):
    """Un bouton, son style, son icône, et ce qu'il fait."""
    widget = Gtk.Button()
    contenu = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=9)
    contenu.set_halign(Gtk.Align.CENTER)
    image = icone(nom_icone, taille_icone) if nom_icone else None
    if image is not None:
        contenu.pack_start(image, False, False, 0)
    if texte:
        contenu.pack_start(Gtk.Label(label=texte), False, False, 0)
    widget.add(contenu)
    for classe in genre.split():
        widget.get_style_context().add_class(classe)
    if action is not None:
        widget.connect("clicked", lambda _: action())
    return widget


# La barre mange le bas de l'écran, et le gestionnaire de fenêtres ajoute une
# barre de titre en haut. Une fenêtre qui demande toute la hauteur de l'écran
# déborde donc des deux côtés. Ces deux nombres sont les mêmes que ceux de
# `grenos-shell` et du thème openbox ; s'ils y changent, ils changent ici.
BARRE = 72  # le dock par defaut (64 + 8 d'air) depuis le 19 novembre
TITRE = 30


def ecran_utile():
    """Ce qui reste vraiment à une fenêtre, en pixels.

    Rien dans grenOS n'a le droit de supposer un écran de 1920×1080. Grenofar
    a démarré grenOS en 1280×720 et « on ne voit pas tout » : les Réglages
    demandaient 660 pixels de haut, la page Jeux et GrenPlace 720, et la
    hauteur disponible sous la barre n'est que de 668 — moins la barre de
    titre, 638. Les boutons du bas tombaient sous l'écran, là où aucune souris
    ne va les chercher.

    On lit la zone de travail que le gestionnaire de fenêtres annonce
    (`_NET_WORKAREA`, que notre barre pose elle-même) ; si X ne la donne pas,
    on retranche la barre à la main plutôt que de deviner.
    """
    ecran = Gdk.Screen.get_default()
    if ecran is None:
        return 1280, 668
    largeur, hauteur = ecran.get_width(), ecran.get_height()
    # La hauteur sous la barre, calculee a la main. Elle sert de plafond : la
    # zone de travail annoncee vaut parfois tout l'ecran, parce que la barre
    # n'a pas encore pose sa bande (`_NET_WM_STRUT`) quand une fenetre s'ouvre
    # tot dans la session. Prendre la plus petite des deux evite de croire a
    # une place qui n'existera plus une seconde plus tard.
    sous_la_barre = max(240, hauteur - BARRE)
    try:
        zone = ecran.get_monitor_workarea(ecran.get_primary_monitor())
        if zone.width > 0 and zone.height > 0:
            return min(largeur, zone.width), min(sous_la_barre, zone.height)
    except (AttributeError, TypeError):
        pass
    return largeur, sous_la_barre


def poser_taille(cadre, largeur, hauteur):
    """La taille voulue, ramenée à ce que l'écran peut montrer.

    On ne rétrécit **que** ce qui déborde : sur un grand écran, une fenêtre
    garde exactement la taille pensée pour elle. Sur un petit, elle prend tout
    ce qu'il y a et pas un pixel de plus — et comme le contenu de nos fenêtres
    est dans une zone qui défile, rien n'est perdu, seulement à faire défiler.
    """
    utile_l, utile_h = ecran_utile()
    largeur = max(320, min(largeur, utile_l - 16))
    hauteur = max(240, min(hauteur, utile_h - TITRE))
    cadre.set_default_size(largeur, hauteur)
    # Sans cela, un contenu qui exige plus de place que l'écran rouvre la
    # fenêtre trop grande malgré la taille demandée : GTK respecte toujours le
    # minimum de ce qu'il contient, et la taille par défaut n'est qu'un vœu.
    cadre.set_resizable(True)
    cadre.connect("map-event", _dire_la_taille)
    return largeur, hauteur


def _dire_la_taille(cadre, _evenement):
    """Une fois la fenêtre à l'écran : la remonter s'il le faut, puis le dire.

    Demander une taille n'est pas l'obtenir : GTK agrandit une fenêtre au-delà
    de ce qu'on demande dès qu'un enfant exige plus de place. La seule mesure
    qui compte est celle d'après l'affichage — et c'est celle-là qu'on écrit
    sur le port série, pour que la CI puisse la juger au lieu de nous croire.

    Et tenir ne suffit pas : `Gtk.WindowPosition.CENTER` centre sur **l'écran
    entier**, barre comprise. Une fenêtre de la bonne taille finissait donc
    quand même avec son bas caché derrière la barre — vu sur la capture de la
    construction en 720p, où la page Jeux dépassait de quelques pixels. On la
    remonte, une seule fois, au premier affichage : après, la fenêtre
    appartient à la personne, et on ne déplace plus ce qu'elle a placé.
    """
    if getattr(cadre, "_deja_place", False):
        return False
    cadre._deja_place = True

    largeur, hauteur = cadre.get_size()
    utile_l, utile_h = ecran_utile()

    x, y = cadre.get_position()
    # La barre de titre que le gestionnaire de fenêtres ajoute au-dessus : elle
    # n'est pas dans get_size(), et c'est pourtant elle qui pousse le bas.
    bas = y + hauteur
    if bas > utile_h:
        y = max(TITRE, utile_h - hauteur)
        cadre.move(x, y)

    tient = largeur <= utile_l and (y + hauteur) <= utile_h
    dire("fenetre %s %dx%d en %d,%d dans %dx%d : %s"
         % (cadre.get_title() or "sans nom", largeur, hauteur, x, y,
            utile_l, utile_h, "tient" if tient else "DEBORDE"))
    return False


class Attrape:
    """Attrape le pointeur pour une fenêtre, dès qu'elle est vraiment affichée.

    Pourquoi ce n'est pas une ligne de code : `present()` rend la main **avant**
    que X ait affiché la fenêtre. Une attrape demandée dans la foulée reçoit
    `GDK_GRAB_NOT_VIEWABLE` — X refuse de donner le pointeur à une fenêtre qu'il
    n'a pas encore mise à l'écran. L'erreur était ignorée, et le panneau du son
    comme le menu vivaient depuis toujours sans attrape : cliquer à côté ne les
    fermait pas.

    Ce n'est pas une supposition. La construction `36109710684` l'a écrit noir
    sur blanc : « clic ailleurs par le focus seul », puis, quand la CI a enfin
    cliqué à côté pour de vrai, « Un clic a cote n a pas referme le panneau ».
    Deux mois de fenêtres qui ne se fermaient qu'à Échap, pour une course entre
    deux appels.

    On réessaie donc, toutes les trente millisecondes, jusqu'à ce que la fenêtre
    soit affichable — puis on attrape. Et si l'attrape échoue quand même, la
    perte du focus reste le second filet.
    """

    def __init__(self, cadre, quand_pris=None, essais=40):
        self.cadre = cadre
        self.siege = None
        self.restants = essais
        self.quand_pris = quand_pris
        GLib.timeout_add(30, self._essayer)

    def _essayer(self):
        self.restants -= 1
        fenetre = self.cadre.get_window()
        if fenetre is None or not fenetre.is_viewable():
            return self.restants > 0

        siege = Gdk.Display.get_default().get_default_seat()
        if siege is None:
            return False
        pris = siege.grab(fenetre, Gdk.SeatCapabilities.ALL_POINTING, True,
                          None, None, None, None)
        if pris == Gdk.GrabStatus.SUCCESS:
            self.siege = siege
            if self.quand_pris is not None:
                self.quand_pris(True)
            return False
        if self.restants > 0:
            return True
        if self.quand_pris is not None:
            self.quand_pris(False)
        return False

    def lacher(self):
        if self.siege is not None:
            self.siege.ungrab()
            self.siege = None


def fenetre(nom, largeur=820, hauteur=600):
    """Une fenêtre ordinaire de grenOS, déjà habillée et centrée."""
    habiller()
    cadre = Gtk.Window(title=nom)
    poser_taille(cadre, largeur, hauteur)
    cadre.set_position(Gtk.WindowPosition.CENTER)
    cadre.set_icon_name("grenos")
    cadre.connect("destroy", Gtk.main_quit)
    chronometrer(cadre, nom)
    return cadre


def chronometrer(cadre, nom=None):
    """Faire dire à cette fenêtre combien de temps elle a mis à s'afficher.

    Appelée d'office par `fenetre()`, et **à la main par les sept applications
    qui construisent leur propre `Gtk.Window`**. C'est le premier passage qui
    l'a dit : une seule ligne `ouverture :` est revenue du port série, celle de
    l'accueil, parce que lui seul passe par l'aide partagée. Un instrument qui
    ne mesure qu'un cas sur huit ne mesure rien — et il aurait été facile de
    croire, sur cette unique ligne, que tout allait bien.
    """
    cadre.connect("map-event", _premier_affichage,
                  nom or cadre.get_title() or "fenêtre")


def _premier_affichage(cadre, _evenement, nom):
    """Dit, une seule fois, combien de temps la fenêtre a mis à s'afficher.

    Grenofar : « dans certaines applications ça met du temps à ouvrir, trouve
    une solution ». Avant de chercher une solution, il faut un chiffre — et
    personne n'en a jamais eu. On sait seulement, par accident, qu'ouvrir Jeux
    a laissé un écran vide vingt-cinq secondes à cause d'un `vulkaninfo`, et
    que la machine d'intégration attend douze à trente secondes après chaque
    ouverture « pour être sûre ». Ces délais disent que le problème est réel ;
    ils ne disent pas lequel est lent.

    `map-event` est le moment où X affiche vraiment la fenêtre, pas celui où on
    la lui demande : c'est l'instant que la personne voit. Et l'origine est
    `/proc/self/stat`, donc le lancement du PROCESSUS — l'interpréteur Python,
    les imports de GTK et tout ce qui précède comptent, puisque tout cela est
    du temps où l'écran ne montre rien.
    """
    if getattr(cadre, "_grenos_affichee", False):
        return False
    cadre._grenos_affichee = True
    millisecondes = _age_du_processus()
    if millisecondes is None:
        return False
    # Le chiffre est découpé en deux, parce qu'un total ne dit pas où agir.
    #
    # La pré-compilation de nos modules n'a rien changé — 810 ms avant, 810 ms
    # après, tout dans le bruit. Ce n'est donc pas notre Python qui coûte, et
    # continuer à deviner reviendrait à corriger au hasard.
    #
    # `AVANT_NOTRE_CODE` est pris à la toute fin de l'import de ce module,
    # c'est-à-dire une fois `gi`, `Gdk`, `GLib` et `Gtk` chargés : tout ce qui
    # précède est du temps qu'on ne contrôle pas sans changer de langage. La
    # différence, elle, est à nous — construction de la fenêtre, feuille de
    # style, icônes, lectures.
    if AVANT_NOTRE_CODE is None:
        dire("ouverture : %s en %d ms" % (nom, millisecondes))
    elif APRES_HABILLAGE is None:
        dire("ouverture : %s en %d ms (dont %d avant notre code)"
             % (nom, millisecondes, AVANT_NOTRE_CODE))
    else:
        # Trois nombres, parce qu'il y a trois responsables possibles et qu'un
        # seul chiffre ne dit pas lequel : ce qui précède notre code, notre
        # habillage, puis la fenêtre elle-même.
        icone = (APRES_ICONE - AVANT_NOTRE_CODE) if APRES_ICONE else -1
        style = (APRES_HABILLAGE - APRES_ICONE) if APRES_ICONE else -1
        dire("ouverture : %s en %d ms (%d avant nous, %d icone, %d style, %d fenetre)"
             % (nom, millisecondes, AVANT_NOTRE_CODE, icone, style,
                millisecondes - APRES_HABILLAGE))
    return False


def _age_du_processus():
    """Depuis combien de millisecondes ce processus existe-t-il ?

    Le champ 22 de `/proc/self/stat` est l'instant du démarrage, en tics depuis
    celui de la machine ; `/proc/uptime` donne l'âge de la machine. La
    différence est l'âge du processus. On lit deux fichiers, on ne lance rien.
    """
    try:
        with open("/proc/self/stat", encoding="utf-8") as fichier:
            stat = fichier.read()
        champs = stat[stat.rfind(")") + 1:].split()
        # champs[0] est le 3e champ du fichier, donc le 22e est a l'indice 19.
        depart = int(champs[19]) / float(os.sysconf("SC_CLK_TCK"))
        with open("/proc/uptime", encoding="utf-8") as fichier:
            debout = float(fichier.read().split()[0])
        return int(max(0.0, debout - depart) * 1000)
    except (OSError, ValueError, IndexError, ZeroDivisionError):
        return None


# L'âge du processus au moment où ce module finit de se charger.
#
# Autrement dit : tout le temps passé avant que la moindre ligne de grenOS ne
# s'exécute — démarrage de l'interpréteur, `import gi`, chargement de GTK et de
# ses bibliothèques. C'est un plancher que nous ne pouvons pas descendre sans
# quitter Python, et il faut savoir combien il vaut avant de chercher ailleurs.
#
# Mesuré ici, à la dernière ligne, et pas au début : au début, GTK n'est pas
# encore chargé, et c'est précisément lui qu'on soupçonne.
APRES_ICONE = None
APRES_HABILLAGE = None
AVANT_NOTRE_CODE = _age_du_processus()
