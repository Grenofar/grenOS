#!/usr/bin/env python3
"""Le contrôle des flux voit-il les fautes qu'il promet de voir ?"""
import importlib.util
import os

ICI = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("verif_actions", os.path.join(ICI, "verif-actions.py"))
v = importlib.util.module_from_spec(spec)
spec.loader.exec_module(v)

SHA = "a" * 40
BON = f"""name: x
permissions:
  contents: read
jobs:
  a:
    runs-on: ubuntu-latest
    environment: publication
    steps:
      - uses: actions/checkout@{SHA} # v4.4.0
      - run: echo
        env:
          CLE: ${{{{ secrets.APT_SIGNING_KEY }}}}
"""
CAS = [
    ("un flux sain", BON, 0),
    ("une étiquette", BON.replace(f"@{SHA} # v4.4.0", "@v4"), 1),
    ("une empreinte courte", BON.replace(SHA, "a" * 12), 1),
    ("une empreinte sans sa version", BON.replace(" # v4.4.0", ""), 1),
    ("un secret sans environnement", BON.replace("    environment: publication\n", ""), 1),
    ("un autre environnement", BON.replace("environment: publication", "environment: Preview"), 1),
    ("l'environnement d'un autre travail ne compte pas",
     BON + "  b:\n    runs-on: ubuntu-latest\n    steps:\n      - run: echo ${{ secrets.DISCORD_TOKEN }}\n", 1),
    ("le jeton de GitHub est permis partout",
     BON.replace("    environment: publication\n", "").replace("APT_SIGNING_KEY", "GITHUB_TOKEN"), 0),
    ("secrets['X'] est vu aussi",
     BON.replace("    environment: publication\n", "").replace("secrets.APT_SIGNING_KEY", "secrets['APT_SIGNING_KEY']"), 1),
    ("des droits non dits", BON.replace("permissions:\n  contents: read\n", ""), 1),
    ("un secret en tête de flux", BON.replace("jobs:\n", "env:\n  CLE: ${{ secrets.DISCORD_TOKEN }}\njobs:\n"), 1),
    ("un commentaire n'est pas une lecture", BON.replace("    environment: publication\n", "").replace("          CLE:", "          # CLE:"), 0),
    ("une action du dépôt n'a pas d'empreinte", BON.replace(f"actions/checkout@{SHA} # v4.4.0", "./.github/actions/x"), 0),
]
rate = 0
for nom, texte, attendu in CAS:
    n = len(v.fautes(texte))
    bien = n == attendu
    rate += not bien
    print(("ok    " if bien else "RATE  ") + f"{nom} ({n} faute(s), attendu {attendu})")
print(f"{len(CAS) - rate}/{len(CAS)}")
raise SystemExit(1 if rate else 0)
