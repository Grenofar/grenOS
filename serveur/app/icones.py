#!/usr/bin/env python3
"""L'icône de l'application, calculée. À relancer si on la change :
    python3 serveur/app/icones.py
Le même procédé que linux/tools/icones.py (numpy, aucune image de départ)."""
import os
import struct
import sys

import numpy as np

ici = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(ici, "../../linux/tools"))
from icones import ACCENT, CLAIR, SECOND, octets, png, poser, rectangle, toile  # noqa: E402

VERT = (0x34, 0xD3, 0x99)


def baie(image, u, v, x0, y0, x1, y1):
    """Un serveur : un bloc couché en dégradé, un voyant, une fente."""
    corps = rectangle(u, v, x0, y0, x1, y1, rayon=0.055)[..., None]
    m = np.clip((u - x0) / (x1 - x0), 0, 1)[..., None]
    image[..., :3] = image[..., :3] * (1 - corps) + (np.array(ACCENT, float) * (1 - m) + np.array(SECOND, float) * m) * corps
    image[..., 3:] = image[..., 3:] * (1 - corps) + 255.0 * corps
    y = (y0 + y1) / 2
    poser(image, np.clip((0.034 - np.hypot(u - x0 - 0.10, v - y)) / 0.01, 0, 1), VERT)
    poser(image, rectangle(u, v, x0 + 0.20, y - 0.018, x1 - 0.09, y + 0.018, rayon=0.017), CLAIR, 0.85)


image, u, v = toile(256)
for y in (0.14, 0.40, 0.66):
    baie(image, u, v, 0.12, y, 0.88, y + 0.20)
png(os.path.join(ici, "icons/icon.png"), octets(image))
# Le .ico de Windows contient simplement le PNG.
d = open(os.path.join(ici, "icons/icon.png"), "rb").read()
with open(os.path.join(ici, "icons/icon.ico"), "wb") as f:
    f.write(struct.pack("<HHH", 0, 1, 1) + struct.pack("<BBBBHHII", 0, 0, 0, 0, 1, 32, len(d), 22) + d)
