#!/usr/bin/env python3
"""La roue de chargement du démarrage, dessinée comme celle de grenOS.

Grenofar, le 20 décembre : au démarrage, le logo de la carte mère, et
« un petit chargement doit apparaître en dessous […] avec un style comme
chargement menu grenOS ». C'est la roue de l'installateur et du premier
démarrage (`.in-roue`, ui/web/installation.css) : un anneau discret, un arc
bleu qui tourne, environ un tour par seconde.

Plymouth ne sait pas dessiner : il fait défiler des images. On les produit
donc ici, une fois, et elles sont rangées dans le dépôt
(usr/share/grenos/plymouth). `habiller-plymouth` les pose à la place de
celles du thème « spinner » de Debian.

  throbber-0001..0030 : la roue qui tourne (Plymouth en montre 30 par seconde,
                        donc un tour par seconde) ;
  animation-0001..0036 : la fin, jouée une fois à l'extinction : la roue
                        continue de tourner en s'effaçant ;
  filigrane-vide.png  : un pixel transparent (voir habiller-plymouth).

    python3 linux/tools/roue-plymouth.py linux/config/includes.chroot/usr/share/grenos/plymouth
"""
import math
import os
import sys

from PIL import Image, ImageDraw

COTE = 44                # px : la taille d'une image
RAYON = 17.0             # px : le milieu du trait
EPAISSEUR = 3.6          # px
ARC = 120                # degrés : la longueur de l'arc bleu
PISTE = (255, 255, 255, 34)                  # l'anneau, gris sur fond noir
TETE = (0x22, 0xd3, 0xee)                    # --accent-2
QUEUE = (0x3b, 0x82, 0xf6)                   # --accent (bleu)
SUR = 8                  # suréchantillonnage : des bords lisses sans flou


def melange(a, b, t):
    return tuple(round(x + (y - x) * t) for x, y in zip(a, b))


def image(angle, opacite=1.0):
    """Une image de la roue, l'arc commençant à `angle` degrés (0 = en haut)."""
    grand = COTE * SUR
    toile = Image.new("RGBA", (grand, grand), (0, 0, 0, 0))
    d = ImageDraw.Draw(toile)
    c = grand / 2
    r = RAYON * SUR
    e = EPAISSEUR * SUR
    boite = (c - r - e / 2, c - r - e / 2, c + r + e / 2, c + r + e / 2)
    d.ellipse(boite, outline=PISTE, width=round(e))
    # L'arc, en petits pas : la couleur glisse du bleu (queue) au cyan (tête),
    # et chaque pas est un disque, ce qui arrondit les deux bouts.
    pas = ARC * 3
    for i in range(pas + 1):
        t = i / pas
        a = math.radians(angle + ARC * t - 90)
        x, y = c + r * math.cos(a), c + r * math.sin(a)
        rgb = melange(QUEUE, TETE, t)
        alpha = round(255 * (0.55 + 0.45 * t))
        d.ellipse((x - e / 2, y - e / 2, x + e / 2, y + e / 2), fill=rgb + (alpha,))
    petite = toile.resize((COTE, COTE), Image.LANCZOS)
    if opacite < 1.0:
        a = petite.getchannel("A").point(lambda v: round(v * opacite))
        petite.putalpha(a)
    return petite


def main():
    dossier = sys.argv[1] if len(sys.argv) > 1 else "."
    os.makedirs(dossier, exist_ok=True)
    for i in range(30):
        image(i * 12).save(os.path.join(dossier, "throbber-%04d.png" % (i + 1)), optimize=True)
    for i in range(36):
        image(i * 12, 1.0 - i / 35).save(os.path.join(dossier, "animation-%04d.png" % (i + 1)), optimize=True)
    Image.new("RGBA", (1, 1), (0, 0, 0, 0)).save(os.path.join(dossier, "filigrane-vide.png"))


if __name__ == "__main__":
    main()
