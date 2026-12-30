#!/usr/bin/env python3
"""Les icônes de grenOS, calculées comme les fonds d'écran.

Ce qui est à nous doit porter notre marque. GrenPlace et l'explorateur
portaient l'icône générique d'un thème, ce qui les faisait ressembler à
n'importe quoi ; et l'icône `grenos`, que **toutes** nos fenêtres demandent,
n'existait nulle part — la barre des tâches montrait donc, pour « Bienvenue
dans grenOS », un dossier avec une maison. Celles-ci sont dessinées par ce script,
en numpy et zlib, sans bibliothèque d'images — comme les fonds d'écran, elles
sont produites à la construction de l'ISO et jamais sur la machine de
quelqu'un.

Le dessin est volontairement simple : à seize pixels de côté, dans une barre
des tâches, seules les grandes formes se voient. Un sac pour la boutique, un
dossier pour les fichiers, aux couleurs du système.

    python3 icones.py <dossier> [taille]
"""
import os
import struct
import sys
import zlib

import numpy as np

ACCENT = (0x3B, 0x82, 0xF6)
ACCENT_CLAIR = (0x60, 0xA5, 0xFA)
SECOND = (0x7C, 0x4D, 0xF0)
CLAIR = (0xEE, 0xF2, 0xFA)
# Le trait des icones de la barre EN MODE JOUR (11 decembre) : la barre y est
# claire, et le haut-parleur, l'ecran de l'Ethernet et les arcs du Wi-Fi,
# dessines en CLAIR, s'y effacaient. Grenofar : « en mode jour on peut pas voir
# le logo son et wifi ethernet ». C'est le « texte » de la palette JOUR.
SOMBRE = (0x0F, 0x17, 0x29)
# Le fond de la barre de jour, pour detacher la pastille de « aucun reseau ».
FOND_JOUR = (0xF3, 0xF6, 0xFC)


def png(chemin, pixels):
    """Écrit un tableau (hauteur, largeur, 4) d'octets en PNG avec transparence."""
    hauteur, largeur, _ = pixels.shape
    brut = np.concatenate(
        [np.zeros((hauteur, 1), dtype=np.uint8), pixels.reshape(hauteur, largeur * 4)],
        axis=1)

    def bloc(genre, donnees):
        return (struct.pack('>I', len(donnees)) + genre + donnees
                + struct.pack('>I', zlib.crc32(genre + donnees) & 0xFFFFFFFF))

    entete = struct.pack('>IIBBBBB', largeur, hauteur, 8, 6, 0, 0, 0)
    corps = zlib.compress(brut.tobytes(), 9)
    with open(chemin, 'wb') as fichier:
        fichier.write(b'\x89PNG\r\n\x1a\n' + bloc(b'IHDR', entete)
                      + bloc(b'IDAT', corps) + bloc(b'IEND', b''))
    print(f'{chemin}: {largeur}x{largeur}')


def toile(taille):
    """Une toile transparente, et les coordonnées de 0 à 1."""
    image = np.zeros((taille, taille, 4), dtype=float)
    ys, xs = np.mgrid[0:taille, 0:taille].astype(float)
    return image, xs / (taille - 1), ys / (taille - 1)


def octets(image):
    """La toile en octets, PAREILLE sur toutes les machines (K3, 18 novembre).

    numpy choisit a l'execution ses versions SIMD de arctan2, sin, tanh… :
    AVX-512 sur une machine de la CI, AVX2 sur l'autre, et le dernier chiffre
    change. Tronquer 127,9999999 ou 128,0000001 en octet donne 127 ou 128 —
    c'est ce qui rendait grenos-secours.png different d'une construction a
    l'autre (deux constructions comparees octet par octet). On arrondit a
    trois decimales AVANT de tronquer : un ecart de 1e-13 ne franchit plus
    la frontiere d'un octet.
    """
    return np.clip(np.round(image, 3), 0, 255).astype(np.uint8)


def poser(image, masque, couleur, force=1.0):
    """Pose une couleur là où le masque vaut 1, en gardant les bords doux."""
    alpha = np.clip(masque, 0.0, 1.0)[..., None] * force
    teinte = np.array(couleur + (255,), dtype=float)
    image *= 1.0 - alpha
    image += teinte * alpha


def rectangle(u, v, x0, y0, x1, y1, rayon=0.0, flou=0.01):
    """Un rectangle aux coins arrondis, en coordonnées de 0 à 1."""
    cx = np.clip(np.minimum(u - x0, x1 - u), -1, 1)
    cy = np.clip(np.minimum(v - y0, y1 - v), -1, 1)
    if rayon <= 0:
        return np.clip(np.minimum(cx, cy) / flou, 0.0, 1.0)
    # Distance au rectangle réduit, puis arrondi par le rayon.
    dx = np.maximum(np.abs(u - (x0 + x1) / 2) - ((x1 - x0) / 2 - rayon), 0.0)
    dy = np.maximum(np.abs(v - (y0 + y1) / 2) - ((y1 - y0) / 2 - rayon), 0.0)
    return np.clip((rayon - np.hypot(dx, dy)) / flou, 0.0, 1.0)


def grenplace(chemin, taille):
    """Le sac de GrenPlace : un cabas, anse comprise."""
    image, u, v = toile(taille)

    corps = rectangle(u, v, 0.16, 0.34, 0.84, 0.90, rayon=0.10)
    # Un dégradé du bleu vers le violet, de gauche à droite.
    melange = np.clip((u - 0.16) / 0.68, 0.0, 1.0)
    couleur = (np.array(ACCENT, dtype=float)[None, None, :] * (1 - melange[..., None])
               + np.array(SECOND, dtype=float)[None, None, :] * melange[..., None])
    alpha = corps[..., None]
    image[..., :3] = image[..., :3] * (1 - alpha) + couleur * alpha
    image[..., 3:] = image[..., 3:] * (1 - alpha) + 255.0 * alpha

    # L'anse : un arc épais, ouvert vers le bas.
    # Un anneau, pas un disque : c'est l'epaisseur du trait qui compte, et ma
    # premiere version remplissait tout le dome.
    rayon = np.hypot(u - 0.5, v - 0.40)
    anse = (np.clip((0.042 - np.abs(rayon - 0.21)) / 0.014, 0.0, 1.0)
            * (v < 0.40))
    poser(image, anse, CLAIR, 0.95)

    # Une pastille claire au centre du sac : un repère qui se voit petit.
    point = np.clip((0.055 - np.hypot(u - 0.5, v - 0.62)) / 0.012, 0.0, 1.0)
    poser(image, point, CLAIR, 0.92)

    png(chemin, octets(image))


def fichiers(chemin, taille):
    """Le dossier de l'explorateur : une chemise, onglet compris."""
    image, u, v = toile(taille)

    onglet = rectangle(u, v, 0.12, 0.24, 0.48, 0.36, rayon=0.05)
    poser(image, onglet, ACCENT, 1.0)

    corps = rectangle(u, v, 0.10, 0.32, 0.90, 0.82, rayon=0.09)
    melange = np.clip((v - 0.32) / 0.50, 0.0, 1.0)
    couleur = (np.array(ACCENT_CLAIR, dtype=float)[None, None, :] * (1 - melange[..., None])
               + np.array(ACCENT, dtype=float)[None, None, :] * melange[..., None])
    alpha = corps[..., None]
    image[..., :3] = image[..., :3] * (1 - alpha) + couleur * alpha
    image[..., 3:] = image[..., 3:] * (1 - alpha) + 255.0 * alpha

    # Une feuille qui dépasse : sans elle, ce n'est qu'un rectangle bleu.
    feuille = rectangle(u, v, 0.30, 0.40, 0.70, 0.62, rayon=0.03)
    poser(image, feuille, CLAIR, 0.90)

    png(chemin, octets(image))


def son(chemin, taille, niveau=2, trait_=CLAIR):
    """Le haut-parleur de la barre : un trapeze et des ondes.

    Dessine plutot qu'emprunte a un emoji : un emoji depend de la police
    installee, change de style d'une machine a l'autre, et ne se teinte pas.
    Celui-ci est clair, plat, et lisible a seize pixels de cote.

    `niveau` donne le nombre d'ondes : 0 pour le silence (une croix), 1 ou 2
    pour un son faible ou fort.
    """
    image, u, v = toile(taille)

    # Le corps du haut-parleur : un carre, puis le pavillon en triangle.
    #
    # Le tout est decale vers la gauche par rapport a la version d'avant. La
    # capture agrandie de `linux-20260926-1422` montrait pourquoi : la premiere
    # onde naissait a 0.52 et le pavillon finissait a 0.53. Elles se touchaient,
    # et l'onde se lisait comme un eclat colle au pavillon — pas comme une onde.
    corps = rectangle(u, v, 0.12, 0.40, 0.28, 0.60, rayon=0.03)
    poser(image, corps, trait_, 1.0)

    # Le pavillon : tout ce qui est a droite de 0.24 et dans le triangle.
    largeur = np.clip((u - 0.24) / 0.22, 0.0, 1.0)
    dans = (np.abs(v - 0.50) < 0.06 + largeur * 0.26) & (u > 0.24) & (u < 0.47)
    poser(image, dans.astype(float), trait_, 1.0)

    if niveau <= 0:
        # Le silence : une croix, plutot qu'un haut-parleur barre qu'on ne
        # distingue pas d'un haut-parleur normal en petit.
        for pente in (1.0, -1.0):
            trait = np.clip(
                (0.035 - np.abs((v - 0.50) - pente * (u - 0.72))) / 0.014, 0.0, 1.0)
            trait *= ((u > 0.60) & (u < 0.86)).astype(float)
            poser(image, trait, trait_, 0.95)
    else:
        # Les ondes, decoupees par un ANGLE et non par un rectangle.
        #
        # La version d'avant gardait la portion « u > 0.55 et |v-0.5| petit ».
        # Une droite qui coupe un cercle le coupe en biais : l'arc arrivait au
        # bord en rasant, l'antialiasing n'avait qu'une fraction de pixel a se
        # mettre sous la dent, et l'onde finissait en POINTILLES. Vu sur la
        # planche rendue a 16, 20 et 24 pixels — invisible en lisant la formule.
        #
        # Un masque angulaire coupe l'arc net, perpendiculairement a lui.
        rayon = np.hypot(u - 0.34, v - 0.50)
        angle = np.abs(np.arctan2(v - 0.50, u - 0.34))
        ouvert = np.clip((0.95 - angle) / 0.18, 0.0, 1.0)
        for index, (distance, epaisseur) in enumerate(((0.29, 0.042), (0.48, 0.042))):
            if index >= niveau:
                break
            onde = np.clip((epaisseur - np.abs(rayon - distance)) / 0.022, 0.0, 1.0)
            poser(image, onde * ouvert, trait_, 0.95 - index * 0.10)

    png(chemin, octets(image))


def nuage(chemin, taille):
    """Le jeu en nuage : un nuage, et le triangle qu'on connait."""
    image, u, v = toile(taille)

    # Trois cercles et une base plate : c'est ainsi qu'on dessine un nuage.
    forme = np.zeros_like(u)
    for cx, cy, rayon in ((0.36, 0.48, 0.15), (0.54, 0.42, 0.19), (0.68, 0.50, 0.14)):
        forme = np.maximum(forme, np.clip((rayon - np.hypot(u - cx, v - cy)) / 0.012,
                                          0.0, 1.0))
    forme = np.maximum(forme, rectangle(u, v, 0.28, 0.48, 0.74, 0.64, rayon=0.07))

    melange = np.clip((u - 0.28) / 0.46, 0.0, 1.0)
    couleur = (np.array(ACCENT, dtype=float)[None, None, :] * (1 - melange[..., None])
               + np.array(SECOND, dtype=float)[None, None, :] * melange[..., None])
    alpha = forme[..., None]
    image[..., :3] = image[..., :3] * (1 - alpha) + couleur * alpha
    image[..., 3:] = image[..., 3:] * (1 - alpha) + 255.0 * alpha

    # Le triangle de lecture, au centre du nuage.
    dans = ((u > 0.46) & (u < 0.60)
            & (np.abs(v - 0.50) < (0.60 - u) * 0.72))
    poser(image, dans.astype(float), CLAIR, 0.95)

    png(chemin, octets(image))


def segment(u, v, x0, y0, x1, y1, epaisseur, flou=0.012):
    """Un trait epais entre deux points, bouts arrondis.

    La distance d'un point au SEGMENT, pas a la droite : c'est ce qui donne
    des bouts ronds sans les dessiner, et une poignee de manette n'est rien
    d'autre qu'un trait epais qui descend en biais.
    """
    dx, dy = x1 - x0, y1 - y0
    longueur = dx * dx + dy * dy
    t = np.clip(((u - x0) * dx + (v - y0) * dy) / longueur, 0.0, 1.0) if longueur else 0.0
    return np.clip((epaisseur - np.hypot(u - (x0 + t * dx), v - (y0 + t * dy)))
                   / flou, 0.0, 1.0)


def manette(chemin, taille):
    """La manette de la page Jeux : un corps large et deux vraies poignees.

    POURQUOI ELLE A ETE REFAITE

    Mesuree le 28 septembre sur la capture de l'accueil : l'encre de la
    manette faisait **22x12** quand le sac de GrenPlace, juste au-dessus dans
    la meme liste, faisait 20x22. Elle n'occupait que 37 % de sa toile la ou
    toutes les autres en remplissent 88 %. A cote d'elles, elle se lisait comme
    une bavure — et sur la barre de titre de Jeux elle tombait a 11x5.

    La cause n'est pas le dessin, elle est la PROPORTION : une manette vue de
    face est large et plate, donc elle n'occupe que les rangees du milieu. Une
    vraie manette a des poignees qui DESCENDENT ; les dessiner remplit la boite
    et rend la silhouette plus juste, pas seulement plus grande.

    C'est la regle du 27 septembre appliquee a une icone qui n'y etait jamais
    passee : une icone se juge a sa taille, sur son fond, a cote de ses voisines.
    """
    image, u, v = toile(taille)

    # Le corps, en haut. Il descend jusqu'aux poignees.
    corps = rectangle(u, v, 0.16, 0.24, 0.84, 0.58, rayon=0.15)
    # Les deux poignees, en biais vers le bas et vers l'exterieur.
    for depart, arrivee in ((0.30, 0.19), (0.70, 0.81)):
        corps = np.maximum(corps, segment(u, v, depart, 0.44, arrivee, 0.82, 0.13))
    # Le creux entre les deux, la ou les pouces passent : sans lui, c'est un
    # pain. Il est retire du masque, pas peint par-dessus.
    #
    # Sa profondeur est ce qui decide de la lisibilite a SEIZE pixels, et le
    # premier essai l'avait trop creuse : les jambes ne faisaient plus qu'une
    # rangee et demie, et l'icone se lisait comme une ARCHE, pas comme une
    # manette. Vu sur la planche, invisible dans la formule.
    creux = np.clip((0.20 - np.hypot((u - 0.5) * 1.0, (v - 1.14) * 0.55)) / 0.012,
                    0.0, 1.0)
    corps = np.clip(corps - creux, 0.0, 1.0)

    melange = np.clip((u - 0.16) / 0.68, 0.0, 1.0)
    couleur = (np.array(ACCENT, dtype=float)[None, None, :] * (1 - melange[..., None])
               + np.array(SECOND, dtype=float)[None, None, :] * melange[..., None])
    alpha = corps[..., None]
    image[..., :3] = image[..., :3] * (1 - alpha) + couleur * alpha
    image[..., 3:] = image[..., 3:] * (1 - alpha) + 255.0 * alpha

    # La croix a gauche, deux boutons a droite, remontes avec le corps.
    croix = np.maximum(rectangle(u, v, 0.22, 0.375, 0.38, 0.415, rayon=0.012),
                       rectangle(u, v, 0.28, 0.315, 0.32, 0.475, rayon=0.012))
    poser(image, croix, CLAIR, 0.95)
    for cx, cy in ((0.64, 0.35), (0.73, 0.43)):
        point = np.clip((0.038 - np.hypot(u - cx, v - cy)) / 0.010, 0.0, 1.0)
        poser(image, point, CLAIR, 0.95)

    png(chemin, octets(image))


def feuille(u, v, x0, y0, angle, longueur, largeur, flou=0.012):
    """Une feuille : un fuseau qui part de (x0, y0) dans la direction `angle`.

    Dans son propre repère, le bord suit largeur * sin(pi * x / longueur) :
    pointu aux deux bouts, plein au milieu. La distance au bord est approchée
    verticalement, ce qui suffit à un antialiasing propre à toutes les tailles.
    """
    c, s = np.cos(angle), np.sin(angle)
    x = (u - x0) * c + (v - y0) * s
    y = -(u - x0) * s + (v - y0) * c
    dedans = (x > 0) & (x < longueur)
    bord = largeur * np.sin(np.pi * np.clip(x / longueur, 0, 1))
    return np.where(dedans, np.clip((bord - np.abs(y)) / flou, 0.0, 1.0), 0.0)


def marque(chemin, taille):
    """La marque de grenOS : une pousse, et pas une lettre.

    Demandé le 17 novembre : « pas de lettre, des formes ». Deux feuilles qui
    sortent d'une même graine, et un point de lumière au-dessus — le grain
    (gren) qui pousse. C'est aussi ce qui tient à seize pixels : deux masses
    nettes et un point, là où une lettre devient une tache.
    """
    image, u, v = toile(taille)

    # L'écusson, au dégradé bleu-violet de toute la famille d'icônes.
    fond = rectangle(u, v, 0.06, 0.06, 0.94, 0.94, rayon=0.24)
    melange = np.clip((u + v - 0.12) / 1.64, 0.0, 1.0)
    couleur = (np.array(ACCENT, dtype=float)[None, None, :] * (1 - melange[..., None])
               + np.array(SECOND, dtype=float)[None, None, :] * melange[..., None])
    alpha = fond[..., None]
    image[..., :3] = image[..., :3] * (1 - alpha) + couleur * alpha
    image[..., 3:] = image[..., 3:] * (1 - alpha) + 255.0 * alpha

    # La graine, en bas au centre : les deux feuilles en partent.
    gx, gy = 0.50, 0.78
    # Feuille gauche, plus grande, claire ; feuille droite, translucide : leur
    # recouvrement dessine une troisième nuance, sans trait de plus.
    poser(image, feuille(u, v, gx, gy, np.radians(-128), 0.56, 0.16), CLAIR, 1.0)
    poser(image, feuille(u, v, gx, gy, np.radians(-58), 0.46, 0.13), CLAIR, 0.62)
    # Le point de lumière : il donne la direction, vers le haut.
    point = np.clip((0.062 - np.hypot(u - 0.67, v - 0.24)) / 0.012, 0.0, 1.0)
    poser(image, point, CLAIR, 1.0)

    png(chemin, octets(image))


def connexions(chemin, taille):
    """Les connexions : les arcs du Wi-Fi, et le point d'ou ils partent.

    La page Connexions portait `network-wireless`, que le theme ne rend pas
    toujours : on voyait une petite silhouette grise, qui ne dit rien. Trois
    arcs et un point se reconnaissent partout, et a seize pixels.
    """
    image, u, v = toile(taille)

    # Le point d'emission, en bas au centre.
    source = np.clip((0.075 - np.hypot(u - 0.5, v - 0.78)) / 0.014, 0.0, 1.0)

    rayon = np.hypot(u - 0.5, v - 0.78)
    vers_le_haut = v < 0.74
    # Des arcs epais : a seize pixels, un trait fin disparait purement et
    # simplement. Regarde a taille reelle avant de fixer ces chiffres.
    for i, (distance, epaisseur) in enumerate(((0.22, 0.090), (0.39, 0.100),
                                               (0.56, 0.110))):
        arc = (np.clip((epaisseur / 2 - np.abs(rayon - distance)) / 0.016, 0.0, 1.0)
               * vers_le_haut)
        # Du bleu vers le violet en montant : la meme famille que le reste.
        melange = i / 2.0
        couleur = tuple(ACCENT[c] * (1 - melange) + SECOND[c] * melange for c in range(3))
        poser(image, arc, couleur, 1.0)

    poser(image, source, CLAIR, 1.0)
    png(chemin, octets(image))


def wifi(chemin, taille, barres=3, trait_=CLAIR):
    """Le Wi-Fi, avec sa force : les arcs allumes, et les autres en creux.

    C'est l'icone de Windows, et ce n'est pas un hasard : trois arcs au-dessus
    d'un point se lisent sans legende, et le nombre d'arcs vifs dit la force du
    signal d'un coup d'oeil. Les arcs eteints restent dessines, faiblement —
    sans eux, une icone a une barre ressemble a une icone cassee.

    `barres` va de 0 (vu, mais pas connecte) a 3 (plein signal).
    """
    image, u, v = toile(taille)

    rayon = np.hypot(u - 0.5, v - 0.78)
    vers_le_haut = v < 0.74
    for i, (distance, epaisseur) in enumerate(((0.22, 0.090), (0.39, 0.100),
                                               (0.56, 0.110))):
        arc = (np.clip((epaisseur / 2 - np.abs(rayon - distance)) / 0.016, 0.0, 1.0)
               * vers_le_haut)
        if i < barres:
            melange = i / 2.0
            couleur = tuple(ACCENT[c] * (1 - melange) + SECOND[c] * melange
                            for c in range(3))
            poser(image, arc, couleur, 1.0)
        else:
            # L'arc eteint : la meme forme, presque effacee. On voit qu'il
            # existe et qu'il n'est pas atteint.
            poser(image, arc, trait_, 0.22)

    source = np.clip((0.075 - np.hypot(u - 0.5, v - 0.78)) / 0.014, 0.0, 1.0)
    poser(image, source, trait_ if barres else (0x94, 0xA1, 0xBA), 1.0)
    png(chemin, octets(image))


def cable(chemin, taille, trait_=CLAIR):
    """L'Ethernet : un ecran, comme Windows — et non plus une prise RJ45.

    **Quatrieme dessin, et le premier qui change de metaphore.** Les trois
    precedents cherchaient a dessiner la prise elle-meme : un corps plus haut
    que large s'est lu comme une spatule ; huit contacts fins se sont fondus en
    code-barres ; quatre contacts epais ont donne un clavier. Chaque fois j'ai
    redessine la meme idee au lieu d'en changer.

    La capture de `linux-20260926-1422`, agrandie six fois, a tranche : la
    silhouette large-et-basse a rayures NE PEUT PAS dire « reseau » a vingt
    pixels, quelle que soit la finesse du trait. Ce n'est pas le dessin qui
    etait rate, c'est le sujet.

    Windows, que Grenofar a nomme comme reference, ne montre d'ailleurs pas une
    prise : il montre **un ecran**. Une silhouette d'ecran se reconnait a douze
    pixels, et surtout elle ne ressemble a rien d'autre dans la barre — ni aux
    arcs du Wi-Fi, ni au pavillon du haut-parleur. C'est cela qui compte : une
    icone de barre n'a pas a etre belle, elle doit etre **distincte**.
    """
    image, u, v = toile(taille)

    # CINQUIEME DESSIN (19 novembre) : AU TRAIT, comme ses voisins. Grenofar :
    # « ameliore le logo ethernet ». L'ecran plein a dalle bleue etait le seul
    # aplat colore de la barre, a cote d'un haut-parleur et d'arcs Wi-Fi
    # blancs et fins : il criait plus fort que les autres. Meme metaphore
    # (un ecran, comme Windows), meme epaisseur de trait que le son.
    trait = 0.075
    exterieur = rectangle(u, v, 0.10, 0.20, 0.90, 0.64, rayon=0.07)
    interieur = rectangle(u, v, 0.10 + trait, 0.20 + trait, 0.90 - trait, 0.64 - trait, rayon=0.02)
    poser(image, np.clip(exterieur - interieur, 0.0, 1.0), trait_, 1.0)

    # Le pied : une tige et une base arrondie, du meme trait.
    poser(image, rectangle(u, v, 0.4625, 0.63, 0.5375, 0.73), trait_, 1.0)
    poser(image, rectangle(u, v, 0.30, 0.725, 0.70, 0.725 + trait, rayon=0.035), trait_, 1.0)

    png(chemin, octets(image))


def sans_reseau(chemin, taille, trait_=CLAIR, fond=(0x14, 0x1B, 0x2D)):
    """Aucune connexion : les arcs eteints, barres d'une croix.

    Ne rien dessiner du tout laisserait croire a une icone manquante. Les arcs
    en creux disent « le Wi-Fi existe », la croix dit « il ne passe pas ».
    """
    image, u, v = toile(taille)

    rayon = np.hypot(u - 0.5, v - 0.78)
    vers_le_haut = v < 0.74
    for distance, epaisseur in ((0.22, 0.090), (0.39, 0.100), (0.56, 0.110)):
        arc = (np.clip((epaisseur / 2 - np.abs(rayon - distance)) / 0.016, 0.0, 1.0)
               * vers_le_haut)
        poser(image, arc, trait_, 0.22)

    # La croix, en bas a droite, comme une pastille — pas en travers de tout.
    # Barrer l'icone entiere effacait les arcs : on ne voyait plus qu'une croix,
    # et l'icone ne disait plus de quoi elle parlait. Vu sur la planche.
    pastille = np.clip((0.235 - np.hypot(u - 0.74, v - 0.74)) / 0.02, 0.0, 1.0)
    poser(image, pastille, fond, 1.0)
    pastille = np.clip((0.205 - np.hypot(u - 0.74, v - 0.74)) / 0.02, 0.0, 1.0)
    poser(image, pastille, (0xEF, 0x4D, 0x5E), 1.0)
    for pente in (1.0, -1.0):
        trait = np.clip(
            (0.032 - np.abs((v - 0.74) - pente * (u - 0.74))) / 0.014, 0.0, 1.0)
        trait *= (np.hypot(u - 0.74, v - 0.74) < 0.115).astype(float)
        poser(image, trait, CLAIR, 1.0)

    png(chemin, octets(image))


def taches(chemin, taille):
    """Le gestionnaire de taches : trois barres, comme ce qu'il montre.

    Il portait `utilities-system-monitor`, absent du theme : la liste
    affichait un losange generique, le meme que n'importe quel programme
    inconnu. Des barres de hauteurs differentes disent tout de suite de quoi
    il s'agit.
    """
    image, u, v = toile(taille)

    for x0, hauteur, melange in ((0.20, 0.42, 0.0), (0.42, 0.66, 0.5), (0.64, 0.86, 1.0)):
        barre = rectangle(u, v, x0, 0.88 - hauteur, x0 + 0.16, 0.88, rayon=0.045)
        couleur = tuple(ACCENT[c] * (1 - melange) + SECOND[c] * melange for c in range(3))
        poser(image, barre, couleur, 1.0)

    # Le socle : sans lui, les barres flottent.
    socle = rectangle(u, v, 0.14, 0.885, 0.86, 0.925, rayon=0.02)
    poser(image, socle, CLAIR, 0.85)

    png(chemin, octets(image))


def reglages(chemin, taille):
    """Les Réglages : un engrenage, aux couleurs du système.

    Il portait `preferences-system`, l'icône de Papirus : bien faite, lisible,
    et **vert sarcelle** au milieu d'une barre bleue. Elle se voyait sur chacune
    de nos captures, et c'est précisément ce que Grenofar désignait par « ça se
    voit que l'UI n'est pas la tienne ».

    Un engrenage plutôt que des curseurs : à vingt pixels, trois traits
    horizontaux ressembleraient aux trois barres du gestionnaire de tâches, qui
    est juste à côté dans la barre. La silhouette dentée, elle, ne ressemble à
    rien d'autre.

    Les dents sont une modulation du rayon, pas huit rectangles tournés : le
    contour reste lisse, donc l'antialiasing travaille au lieu d'escalier.
    """
    png(chemin, dessin_reglages(taille))


def dessin_reglages(taille):
    """L'engrenage, rendu en tableau — le fichier n'est écrit qu'au-dessus.

    Séparé pour qu'une planche de contrôle puisse le regarder à 16, 20, 24 et
    32 px sur fond de barre **sans redessiner la même chose ailleurs**. Deux
    dessins d'une même icône finiraient par diverger, et c'est alors la planche
    qu'on croirait : le piège des deux mesures, à l'échelle d'un pixel.
    """
    image, u, v = toile(taille)
    dx, dy = u - 0.5, v - 0.5
    rayon = np.hypot(dx, dy)
    angle = np.arctan2(dy, dx)

    # SIX dents, pas huit, et un moyeu plus petit.
    #
    # La première version en avait huit, avec un moyeu à 0,135. Regardée sur
    # fond de barre : lisible à 32 et 24 px, une fleur à 20, une tache à 16.
    # Deux causes, mesurables : l'anneau entre le moyeu et le bord ne faisait
    # que 0,155 de la largeur — un pixel et demi à 16 px —, et huit dents à ce
    # rayon laissent moins de cinq pixels par dent, donc de la bouillie.
    #
    # Six dents et un anneau de 0,21 : trois pixels et demi de matière à 16 px,
    # ce qui est le minimum pour qu'une forme se lise.
    # Le quart de tour : une dent droit en haut et une droit en bas, au lieu de
    # deux a l'horizontale. La silhouette devient symetrique par rapport a la
    # verticale, et c'est ce qui la fait lire « engrenage » du premier coup.
    dents = 0.5 * (1.0 + np.tanh(np.cos(6.0 * (angle + np.pi / 6.0)) * 5.0))
    limite = 0.315 + 0.095 * dents

    flou = 0.022
    corps = np.clip((limite - rayon) / flou, 0.0, 1.0)
    poser(image, corps, ACCENT, 1.0)

    # Le moyeu, en clair : c'est lui qui fait lire « engrenage » et non
    # « soleil ». Sans trou, la forme est une étoile.
    trou = np.clip((0.105 - rayon) / flou, 0.0, 1.0)
    poser(image, trou, CLAIR, 1.0)

    return octets(image)


def dessin_maj(taille):
    """Mettre à jour : une flèche qui descend sur un socle.

    Elle portait `system-software-update`, de Papirus. Une flèche vers le bas
    est ce qui se lit le plus vite à seize pixels — mieux qu'une flèche
    circulaire, dont la boucle se referme en bouillie dès qu'on descend sous
    vingt pixels. Le socle dit « sur cette machine » et empêche de la
    confondre avec un simple téléchargement.
    """
    image, u, v = toile(taille)

    # La hampe, puis la pointe : deux formes, pas un chevron dessiné à la main.
    hampe = rectangle(u, v, 0.415, 0.13, 0.585, 0.52, rayon=0.05)
    poser(image, hampe, ACCENT, 1.0)

    # La pointe est un triangle : |u - 0.5| plus petit que ce qui reste à
    # descendre. Les bords restent doux parce qu'on divise par un flou.
    #
    # Pas de rabot en bas : la largeur se referme déjà d'elle-même quand `v`
    # approche de 0,70. Le premier jet en ajoutait un, et les deux adoucissements
    # se multipliaient — la pointe s'éteignait avant de se former, ce qui donnait
    # un pentagone. Visible seulement sur la planche : à 256 px, c'était une
    # flèche impeccable.
    largeur = np.clip((0.72 - v) * 0.95, 0.0, 1.0)
    pointe = np.clip((largeur - np.abs(u - 0.5)) / 0.02, 0.0, 1.0)
    pointe = pointe * np.clip((v - 0.42) / 0.02, 0.0, 1.0)
    poser(image, pointe, ACCENT, 1.0)

    socle = rectangle(u, v, 0.18, 0.80, 0.82, 0.91, rayon=0.045)
    poser(image, socle, CLAIR, 0.9)

    return octets(image)


def dessin_installateur(taille):
    """Installer grenOS : un disque, et la flèche qui y entre.

    Elle portait `drive-harddisk`, de Papirus — un boîtier gris, lisible mais
    étranger. Ici le même boîtier, à notre bleu, et une flèche claire qui y
    descend : c'est la différence entre « un disque » et « poser le système
    dessus ».
    """
    image, u, v = toile(taille)

    boitier = rectangle(u, v, 0.14, 0.24, 0.86, 0.78, rayon=0.10)
    poser(image, boitier, ACCENT, 1.0)

    # La flèche, en clair, à l'intérieur du boîtier.
    hampe = rectangle(u, v, 0.455, 0.33, 0.545, 0.55, rayon=0.03)
    poser(image, hampe, CLAIR, 1.0)
    # Même remarque que pour la mise à jour : la largeur suffit à fermer la
    # pointe, un rabot de plus l'aurait tronquée.
    largeur = np.clip((0.70 - v) * 1.05, 0.0, 1.0)
    pointe = np.clip((largeur - np.abs(u - 0.5)) / 0.02, 0.0, 1.0)
    pointe = pointe * np.clip((v - 0.50) / 0.02, 0.0, 1.0)
    poser(image, pointe, CLAIR, 1.0)

    return octets(image)


def dessin_theme(taille):
    """Jour et nuit : un croissant, decoupe dans un disque.

    Elle portait `weather-clear-night`, qui est une icone de METEO — a un clic
    du reglage du theme, ce qui est exactement le genre de detail qui fait dire
    « ca ne se ressemble pas ». Un croissant se lit a douze pixels ; un soleil
    a rayons, non.
    """
    image, u, v = toile(taille)

    plein = np.clip((0.36 - np.hypot(u - 0.5, v - 0.5)) / 0.022, 0.0, 1.0)
    # Le disque qui mord : decale en haut a droite, c'est lui qui fait le
    # croissant. Sans decalage vertical, on obtient un quartier de citron.
    morsure = np.clip((0.31 - np.hypot(u - 0.70, v - 0.34)) / 0.022, 0.0, 1.0)
    poser(image, plein * (1.0 - morsure), ACCENT_CLAIR, 1.0)

    return octets(image)


def maj(chemin, taille):
    png(chemin, dessin_maj(taille))


def installateur(chemin, taille):
    png(chemin, dessin_installateur(taille))


def theme(chemin, taille):
    png(chemin, dessin_theme(taille))


def hub(chemin, taille):
    """grenHub : l'etat de la machine — un trace de pouls.

    Le choix se justifie par l'elimination, pas par le gout : la barre porte
    deja un sac, un dossier, un haut-parleur, une manette, un engrenage, trois
    barres et une fleche. Un cadre d'ecran avec quelque chose dedans ferait
    de la bouillie a seize pixels, et c'est exactement la faute des trois
    prises RJ45 du 26 septembre — on redessine l'idee au lieu d'en changer.

    Un trace de pouls n'est qu'une ligne brisee epaisse : a seize pixels elle
    fait deux pixels de large et reste lisible, et aucune autre icone du
    systeme n'a cette forme.
    """
    image, u, v = toile(taille)

    points = ((0.08, 0.54), (0.30, 0.54), (0.40, 0.27),
              (0.54, 0.77), (0.64, 0.47), (0.92, 0.47))
    for indice in range(len(points) - 1):
        (x0, y0), (x1, y1) = points[indice], points[indice + 1]
        melange = indice / (len(points) - 2)
        couleur = tuple(ACCENT[c] * (1 - melange) + SECOND[c] * melange
                        for c in range(3))
        poser(image, segment(u, v, x0, y0, x1, y1, 0.075), couleur, 1.0)

    png(chemin, octets(image))


def perf(chemin, taille):
    """grenPerf : une jauge — un arc epais, et une aiguille.

    L'arc est coupe par un masque ANGULAIRE, jamais par une droite. La lecon
    date du 26 septembre : couper un cercle par une droite fait arriver l'arc
    au bord en le rasant, l'antialiasing n'a qu'une fraction de pixel sous la
    dent, et les bouts sortent en pointilles. Invisible dans la formule,
    evident sur une planche agrandie.
    """
    image, u, v = toile(taille)

    cx, cy = 0.5, 0.60
    rayon, epaisseur = 0.36, 0.085
    distance = np.hypot(u - cx, v - cy)
    anneau = np.clip((epaisseur / 2 - np.abs(distance - rayon)) / 0.012, 0, 1)

    # L'angle est mesure depuis le BAS, et c'est tout l'enjeu : une jauge
    # s'ouvre en bas, comme un compteur de vitesse. Mesure depuis le haut,
    # elle s'ouvrait en haut et se lisait comme une loupe — vu sur la planche
    # agrandie, invisible dans la formule.
    angle = np.degrees(np.arctan2(u - cx, v - cy))
    ouvert = np.clip((np.abs(angle) - 45.0) / 6.0, 0.0, 1.0)
    poser(image, anneau * ouvert, ACCENT, 1.0)

    # L'aiguille monte vers la droite : c'est elle qui dit « vite ».
    poser(image, segment(u, v, cx, cy, cx + 0.19, cy - 0.19, 0.050),
          ACCENT_CLAIR, 1.0)
    # Le moyeu, sinon l'aiguille flotte. Petit : a seize pixels un gros moyeu
    # mange l'aiguille et l'icone devient une pastille.
    poser(image, np.clip((0.065 - distance) / 0.012, 0, 1), CLAIR, 0.95)

    png(chemin, octets(image))


def grenlaunch(chemin, taille):
    """GrenLaunch : une tuile de jeu, et le triangle « jouer » dedans.

    Le triangle est l'intersection de trois demi-plans, chacun adouci sur un
    pixel et demi : la meme lecon que la jauge de grenPerf — un bord coupe
    net crenele, un bord adouci reste lisse a seize pixels.
    """
    image, u, v = toile(taille)
    poser(image, rectangle(u, v, 0.10, 0.14, 0.90, 0.86, rayon=0.20), ACCENT, 1.0)
    sommets = [(0.40, 0.31), (0.40, 0.69), (0.72, 0.50)]
    cx = sum(x for x, _ in sommets) / 3
    cy = sum(y for _, y in sommets) / 3
    masque = np.ones_like(u)
    for (x0, y0), (x1, y1) in zip(sommets, sommets[1:] + sommets[:1]):
        longueur = np.hypot(x1 - x0, y1 - y0)
        signe = np.sign((x1 - x0) * (cy - y0) - (y1 - y0) * (cx - x0))
        distance = signe * ((x1 - x0) * (v - y0) - (y1 - y0) * (u - x0)) / longueur
        masque = np.minimum(masque, np.clip(distance / 0.012, 0, 1))
    poser(image, masque, CLAIR, 1.0)
    png(chemin, octets(image))


def secours(chemin, taille):
    """Mode sans echec : une bouee de sauvetage.

    POURQUOI UNE BOUEE, et pas un bouclier ni un triangle d alerte. Il y a
    deja un bouclier dans la page Securite, et un triangle dit « danger », pas
    « voici comment s en sortir ». Une bouee dit exactement ce que cette
    fenetre est : ce qu on attrape quand ca va mal.

    Et surtout elle est DISTINCTE a seize pixels : un anneau epais coupe par
    quatre entailles, contre un disque plein (grenPlace), un arc ouvert en bas
    (grenPerf) et un trace de pouls (grenHub). *Une icone de barre n a pas a
    etre belle, elle doit etre distincte* — la lecon de la prise reseau,
    redessinee trois fois avant de changer de sujet.
    """
    image, u, v = toile(taille)

    cx, cy = 0.5, 0.5
    rayon, epaisseur = 0.34, 0.145
    distance = np.hypot(u - cx, v - cy)
    anneau = np.clip((epaisseur / 2 - np.abs(distance - rayon)) / 0.012, 0, 1)
    poser(image, anneau, ACCENT, 1.0)

    # Les quatre entailles claires, aux diagonales. Aux diagonales et pas aux
    # axes : a seize pixels, une entaille verticale tombe entre deux pixels et
    # disparait, alors qu une diagonale en couvre toujours au moins un.
    angle = np.degrees(np.arctan2(u - cx, v - cy))
    for tour in (45.0, 135.0, -45.0, -135.0):
        ecart = np.abs(((angle - tour + 180.0) % 360.0) - 180.0)
        entaille = np.clip((26.0 - ecart) / 7.0, 0, 1)
        poser(image, anneau * entaille, CLAIR, 1.0)

    # PAS DE « centre vide » a peindre : le masque `anneau` ne couvre que la
    # couronne, donc le milieu est deja transparent. J avais ecrit ici un bloc
    # qui peignait une couleur de fond par-dessus — il aurait bouche le trou
    # au lieu de le creuser, et sur un fond sombre personne ne l aurait vu.
    png(chemin, octets(image))


def horloge(chemin, taille):
    """L'Horloge (18 novembre) : un cadran, deux aiguilles à dix heures dix.

    Dix heures dix, comme toutes les montres en vitrine : les aiguilles
    dessinent un sourire et ne se cachent pas l'une derrière l'autre — à
    seize pixels, deux aiguilles superposées ne font plus qu'un trait.
    """
    image, u, v = toile(taille)
    cx, cy = 0.5, 0.5
    distance = np.hypot(u - cx, v - cy)
    poser(image, np.clip((0.40 - distance) / 0.012, 0, 1), ACCENT, 1.0)
    poser(image, np.clip((0.33 - distance) / 0.012, 0, 1), CLAIR, 0.96)
    # Les aiguilles : la petite vers 10 h, la grande vers 2 h (dix heures dix).
    poser(image, segment(u, v, cx, cy, cx - 0.15, cy - 0.09, 0.055), ACCENT, 1.0)
    poser(image, segment(u, v, cx, cy, cx + 0.15, cy - 0.20, 0.045), ACCENT_CLAIR, 1.0)
    poser(image, np.clip((0.045 - distance) / 0.012, 0, 1), ACCENT, 1.0)
    png(chemin, octets(image))


def agenda(chemin, taille):
    """L'Agenda (18 novembre) : une page de calendrier, deux anneaux, un jour
    marqué. Trois éléments seulement : à seize pixels, une grille de trente
    cases ne serait plus qu'une tache grise."""
    image, u, v = toile(taille)
    poser(image, rectangle(u, v, 0.14, 0.20, 0.86, 0.88, rayon=0.10), CLAIR, 0.96)
    poser(image, rectangle(u, v, 0.14, 0.20, 0.86, 0.40, rayon=0.10), ACCENT, 1.0)
    poser(image, rectangle(u, v, 0.14, 0.30, 0.86, 0.40), ACCENT, 1.0)
    for x in (0.32, 0.68):
        poser(image, rectangle(u, v, x - 0.035, 0.12, x + 0.035, 0.28, rayon=0.03), ACCENT_CLAIR, 1.0)
    poser(image, rectangle(u, v, 0.56, 0.56, 0.74, 0.74, rayon=0.04), ACCENT, 1.0)
    png(chemin, octets(image))


def grenai(chemin, taille):
    """GrenAI (18 novembre) : une étincelle à quatre branches et une petite à
    côté — le signe qu'on lit partout pour « assistant », sans visage ni robot."""
    image, u, v = toile(taille)
    poser(image, rectangle(u, v, 0.08, 0.08, 0.92, 0.92, rayon=0.24), ACCENT, 1.0)
    for cx, cy, r in ((0.46, 0.54, 0.30), (0.72, 0.28, 0.12)):
        du, dv = np.abs(u - cx), np.abs(v - cy)
        # Une astroïde : |x|^0.5 + |y|^0.5 <= r^0.5, des branches fines.
        forme = np.sqrt(du) + np.sqrt(dv)
        poser(image, np.clip((np.sqrt(r) - forme) / 0.02, 0, 1), CLAIR, 1.0)
    png(chemin, octets(image))


def grenlink(chemin, taille):
    """GrenLink (16 decembre) : un telephone, et deux fleches qui vont et
    viennent — envoyer, recevoir. Les memes fleches que l'icone de l'app iPhone.
    """
    image, u, v = toile(taille)
    poser(image, rectangle(u, v, 0.27, 0.10, 0.73, 0.90, rayon=0.10), ACCENT, 1.0)
    poser(image, rectangle(u, v, 0.33, 0.18, 0.67, 0.80, rayon=0.04), CLAIR, 0.96)
    # Fleche qui monte, a gauche ; fleche qui descend, a droite.
    poser(image, segment(u, v, 0.43, 0.70, 0.43, 0.29, 0.045), ACCENT, 1.0)
    poser(image, segment(u, v, 0.43, 0.29, 0.37, 0.36, 0.045), ACCENT, 1.0)
    poser(image, segment(u, v, 0.43, 0.29, 0.49, 0.36, 0.045), ACCENT, 1.0)
    poser(image, segment(u, v, 0.57, 0.29, 0.57, 0.70, 0.045), ACCENT_CLAIR, 1.0)
    poser(image, segment(u, v, 0.57, 0.70, 0.51, 0.63, 0.045), ACCENT_CLAIR, 1.0)
    poser(image, segment(u, v, 0.57, 0.70, 0.63, 0.63, 0.045), ACCENT_CLAIR, 1.0)
    poser(image, rectangle(u, v, 0.45, 0.83, 0.55, 0.86, rayon=0.015), CLAIR, 0.9)
    png(chemin, octets(image))


def sbox_editeur(chemin, taille):
    """s&box Editeur (30 decembre) : une boite en volume, et un crayon dessus.
    Notre dessin, pas le logo de s&box, qui appartient a Facepunch.
    """
    image, u, v = toile(taille)
    poser(image, rectangle(u, v, 0.08, 0.08, 0.92, 0.92, rayon=0.24), ACCENT, 1.0)
    # La boite : ses six bords, puis les trois aretes qui se rejoignent.
    bords = [(0.46, 0.22), (0.72, 0.36), (0.72, 0.64), (0.46, 0.78),
             (0.20, 0.64), (0.20, 0.36)]
    for (x0, y0), (x1, y1) in zip(bords, bords[1:] + bords[:1]):
        poser(image, segment(u, v, x0, y0, x1, y1, 0.055), CLAIR, 1.0)
    for x, y in ((0.20, 0.36), (0.72, 0.36), (0.46, 0.78)):
        poser(image, segment(u, v, 0.46, 0.50, x, y, 0.055), CLAIR, 1.0)
    # Le crayon, couche a 45 degres : `l` va de la pointe a la gomme, `t` en
    # travers. Un corps droit, une pointe en triangle, et un lisere de la
    # couleur du fond qui le detache de la boite.
    l = ((u - 0.52) - (v - 0.82)) / np.sqrt(2)
    t = ((u - 0.52) + (v - 0.82)) / np.sqrt(2)

    def crayon(marge):
        demi = np.minimum(0.068, np.clip(l, 0, None) * 0.55) + marge
        travers = np.clip((demi - np.abs(t)) / 0.012, 0, 1)
        long = np.clip((l + marge) / 0.012, 0, 1) * np.clip((0.40 + marge - l) / 0.012, 0, 1)
        return travers * long

    poser(image, crayon(0.045), ACCENT, 1.0)
    poser(image, crayon(0.0), CLAIR, 1.0)
    # La bague, entre le corps et la gomme.
    poser(image, crayon(0.0) * np.clip((0.018 - np.abs(l - 0.315)) / 0.012, 0, 1), ACCENT, 1.0)
    png(chemin, octets(image))


def main():
    dossier = sys.argv[1] if len(sys.argv) > 1 else '.'
    taille = int(sys.argv[2]) if len(sys.argv) > 2 else 256
    os.makedirs(dossier, exist_ok=True)
    marque(os.path.join(dossier, 'grenos.png'), taille)
    grenplace(os.path.join(dossier, 'grenplace.png'), taille)
    fichiers(os.path.join(dossier, 'grenos-fichiers.png'), taille)
    son(os.path.join(dossier, 'grenos-son.png'), taille, niveau=2)
    son(os.path.join(dossier, 'grenos-son-faible.png'), taille, niveau=1)
    son(os.path.join(dossier, 'grenos-son-muet.png'), taille, niveau=0)
    nuage(os.path.join(dossier, 'grenos-nuage.png'), taille)
    manette(os.path.join(dossier, 'grenos-jeux.png'), taille)
    connexions(os.path.join(dossier, 'grenos-connexions.png'), taille)
    # Le reseau de la barre dit ce qui est VRAI : par quel lien, et a quelle
    # force. Une icone fixe ne distingue pas un cable branche d'un Wi-Fi mort.
    for barres in range(4):
        wifi(os.path.join(dossier, f'grenos-reseau-wifi-{barres}.png'), taille,
             barres=barres)
    cable(os.path.join(dossier, 'grenos-reseau-cable.png'), taille)
    sans_reseau(os.path.join(dossier, 'grenos-reseau-aucun.png'), taille)
    # Les memes en sombre, pour la barre claire du mode jour : la barre ajoute
    # « -jour » au nom quand le theme est « jour » (natif::theme::icone_du_moment).
    son(os.path.join(dossier, 'grenos-son-jour.png'), taille, niveau=2, trait_=SOMBRE)
    son(os.path.join(dossier, 'grenos-son-faible-jour.png'), taille, niveau=1, trait_=SOMBRE)
    son(os.path.join(dossier, 'grenos-son-muet-jour.png'), taille, niveau=0, trait_=SOMBRE)
    for barres in range(4):
        wifi(os.path.join(dossier, f'grenos-reseau-wifi-{barres}-jour.png'), taille,
             barres=barres, trait_=SOMBRE)
    cable(os.path.join(dossier, 'grenos-reseau-cable-jour.png'), taille, trait_=SOMBRE)
    sans_reseau(os.path.join(dossier, 'grenos-reseau-aucun-jour.png'), taille,
                trait_=SOMBRE, fond=FOND_JOUR)
    taches(os.path.join(dossier, 'grenos-taches.png'), taille)
    reglages(os.path.join(dossier, 'grenos-parametres.png'), taille)
    maj(os.path.join(dossier, 'grenos-maj.png'), taille)
    installateur(os.path.join(dossier, 'grenos-installer.png'), taille)
    theme(os.path.join(dossier, 'grenos-theme.png'), taille)
    hub(os.path.join(dossier, 'grenos-hub.png'), taille)
    perf(os.path.join(dossier, 'grenos-perf.png'), taille)
    secours(os.path.join(dossier, 'grenos-secours.png'), taille)
    grenlaunch(os.path.join(dossier, 'grenlaunch.png'), taille)
    horloge(os.path.join(dossier, 'grenos-horloge.png'), taille)
    agenda(os.path.join(dossier, 'grenos-agenda.png'), taille)
    grenai(os.path.join(dossier, 'grenos-grenai.png'), taille)
    grenlink(os.path.join(dossier, 'grenos-grenlink.png'), taille)
    sbox_editeur(os.path.join(dossier, 'grenos-sbox-editeur.png'), taille)


if __name__ == '__main__':
    main()
