#!/usr/bin/env python3
"""Le contrôle du dépôt voit-il chaque façon d'être cassé ? De vraies signatures."""
import hashlib
import importlib.util
import os
import subprocess
import tempfile

ICI = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("depot_vivant", os.path.join(ICI, "depot-vivant.py"))
v = importlib.util.module_from_spec(spec)
spec.loader.exec_module(v)

fautes = 0
with tempfile.TemporaryDirectory() as d:
    def cle(nom):
        h = os.path.join(d, nom)
        os.mkdir(h, 0o700)
        subprocess.run(["gpg", "--homedir", h, "--batch", "--quiet", "--passphrase", "", "--quick-gen-key", f"{nom} <{nom}@grenos.invalid>", "ed25519", "sign", "1d"], check=True, capture_output=True)
        with open(h + ".gpg", "wb") as f:
            f.write(subprocess.run(["gpg", "--homedir", h, "--batch", "--export"], check=True, capture_output=True).stdout)
        return h

    def signer(h, texte):
        return subprocess.run(["gpg", "--homedir", h, "--batch", "--quiet", "--clearsign"], input=texte, check=True, capture_output=True).stdout

    bonne, voleur = cle("bonne"), cle("voleur")
    paquets = b"Package: grenos-desktop\nFilename: ./grenos-desktop_1_all.deb\n\nPackage: grenos-systeme\nFilename: grenos-systeme_1_all.deb\n"

    def depot(h=bonne, p=paquets):
        somme = hashlib.sha256(p).hexdigest()
        r = f"Suite: stable\nMD5Sum:\n {'0' * 32} 1 Packages\nSHA256:\n {somme} {len(p)} Packages\n".encode()
        return {"InRelease": signer(h, r), "Packages": p, "grenos-desktop_1_all.deb": b"x", "grenos-systeme_1_all.deb": b"x"}

    def juger(fichiers):
        return v.juger("depot-apt", lambda a, tete=False: fichiers.get(a.rsplit("/", 1)[1]), bonne + ".gpg")

    sain = depot()
    sans = lambda n: {k: c for k, c in sain.items() if k != n}
    for nom, fichiers, attendu in [
        ("un dépôt sain", sain, None),
        ("la panne du 1er janvier : plus d'InRelease", sans("InRelease"), "InRelease est introuvable"),
        ("signé par quelqu'un d'autre", depot(voleur), "pas signé"),
        ("un InRelease vide", {**sain, "InRelease": b""}, "pas signé"),
        ("l'index d'une version, le Packages d'une autre", {**sain, "Packages": paquets + b"\n"}, "ne correspond pas"),
        ("Packages absent", sans("Packages"), "Packages est introuvable"),
        ("un paquet annoncé, absent", sans("grenos-systeme_1_all.deb"), "grenos-systeme_1_all.deb est annoncé"),
        ("un index sans paquet", depot(p=b"rien\n"), "aucun paquet"),
    ]:
        mal = juger(fichiers)
        bien = not mal if attendu is None else len(mal) == 1 and attendu in mal[0]
        fautes += not bien
        print(("  [ok] " if bien else "  [FAUTE] ") + nom + ("" if bien else f" : {mal}"))
print(f"8 cas, {fautes} faute(s)")
raise SystemExit(1 if fautes else 0)
