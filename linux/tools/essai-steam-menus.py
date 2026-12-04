#!/usr/bin/env python3
"""grenos-steam-menus, sans Steam (4 décembre).

    python3 linux/tools/essai-steam-menus.py

« Properties… » ne s'ouvrait pas depuis les menus de Steam (défaut connu de
Steam sous Linux). Son remède, le mode de compatibilité des menus, vit dans le
localStorage de son interface : une base LevelDB. Le veilleur y ajoute la clé,
Steam fermé. Ici : le format de LevelDB (CRC32C sur les valeurs de référence,
découpage en blocs de 32 Kio comme log_writer.cc), la relecture de ce qu'on
écrit, le choix de la personne respecté, et une passe complète — rien tant
que Steam tourne ou que la base est verrouillée, une fois seulement, rien sur
une base illisible.

Vérifié aussi sur la vraie base de Grenofar (4 décembre) : ce programme
récrit son journal de 42 902 octets à l'octet près, et Steam relancé affiche
le mode activé après l'ajout.
"""
import fcntl
import importlib.machinery
import importlib.util
import os
import struct
import sys
import tempfile

ICI = os.path.dirname(os.path.abspath(__file__))
CHEMIN = os.path.join(ICI, "../config/includes.chroot/usr/lib/grenos/grenos-steam-menus")
chargeur = importlib.machinery.SourceFileLoader("grenos_steam_menus", CHEMIN)
spec = importlib.util.spec_from_loader("grenos_steam_menus", chargeur)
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


def refuse(fonction, *arguments):
    try:
        fonction(*arguments)
        return False
    except ValueError:
        return True


# Un MANIFEST tel que LevelDB l'écrit à la création : comparateur, journal 0,
# fichier suivant 2, séquence 0.
EDITION = (m.varint(1) + m.varint(26) + b"leveldb.BytewiseComparator"
           + m.varint(2) + m.varint(0) + m.varint(3) + m.varint(2) + m.varint(4) + m.varint(0))
MANIFESTE = m.ajouter(b"", EDITION)
META = b"META:https://steamloopback.host"


def base(*lots, journal="000003.log"):
    contenu = b""
    for sequence, operations in lots:
        contenu = m.ajouter(contenu, m.lot(sequence, operations))
    return {"CURRENT": b"MANIFEST-000001\n", "MANIFEST-000001": MANIFESTE, journal: contenu}


def dernier_lot(contenu):
    return m.contenu_lot(m.enregistrements(contenu)[-1])


print("steam menus :")
# CRC32C : valeurs de référence (RFC 3720, et crc32c_test.cc de LevelDB).
verifier(m.crc32c(b"123456789") == 0xE3069283, "CRC32C de « 123456789 » = e3069283")
verifier(m.crc32c(bytes(32)) == 0x8A9136AA and m.crc32c(b"\xff" * 32) == 0x62A8AB43,
         "CRC32C de 32 zéros et de 32 × ff, comme crc32c_test.cc")
verifier(m.masquer(0) == 0xA282EAD8, "le masque de LevelDB")
verifier(m.lire_varint(m.varint(300), 0) == (300, 2) and m.varint(127) == b"\x7f", "varint aller-retour")

petit = base((1, [(b"VERSION", b"1")]), (2, [(META, b"\x08\x01")]))
nom, nouveau = m.regler(petit)
seq, nombre, operations = dernier_lot(nouveau)
verifier(nom == "000003.log" and seq == 3 and nombre == 1, "le lot suit la dernière séquence (2 → 3)")
verifier(operations == [(1, m.CLE, m.VALEUR)], "il porte la clé de Steam et « true », rien d'autre")
verifier(nouveau.startswith(petit["000003.log"]), "le journal est seulement allongé")
verifier(len(m.enregistrements(nouveau)) == 3, "tout se relit, CRC justes")
verifier(m.regler(dict(petit, **{"000003.log": nouveau})) == (None, None), "une seconde fois : rien à changer")

for valeur in (b"\x01true", b"\x01false"):
    deja = base((1, [(b"VERSION", b"1")]), (7, [(META, b"x"), (m.CLE, valeur)]))
    verifier(m.regler(deja) == (None, None), f"clé déjà là ({valeur[1:].decode()}) : le choix de la personne, gardé")
compacte = dict(petit, **{"000005.ldb": b"\x00\x10EnableContextMenuBlurDelay3\x05\x01true"})
verifier(m.regler(compacte) == (None, None), "clé passée dans une table compactée : gardée aussi")

# Un journal qui s'arrête à 6 octets de la fin du premier bloc : moins qu'un
# en-tête, LevelDB bourre de zéros et écrit au bloc suivant.
long = base((1, [(b"k", b"v" * 32737)]))
verifier(m.BLOC - len(long["000003.log"]) == 6, "journal préparé à 6 octets de la fin du bloc")
nom, plein = m.regler(long)
verifier(plein[len(long["000003.log"]):m.BLOC] == bytes(6) and len(m.enregistrements(plein)) == 2
         and dernier_lot(plein)[2][0][1] == m.CLE,
         "près d'une fin de bloc : 6 zéros, puis le lot au bloc suivant, relu")
gros = base((1, [(b"k", b"v" * 70000)]))
verifier(len(m.enregistrements(gros["000003.log"])) == 1, "un lot de 70 000 octets, sur trois blocs, se relit entier")
types = []
i = 0
donnees = gros["000003.log"]
while i < len(donnees):
    if m.BLOC - i % m.BLOC < m.ENTETE:
        i += m.BLOC - i % m.BLOC
        continue
    _, longueur, genre = struct.unpack_from("<IHB", donnees, i)
    types.append(genre)
    i += m.ENTETE + longueur
verifier(types == [m.PREMIER, m.MILIEU, m.DERNIER], "découpé en premier, milieu, dernier, comme log_writer.cc")

deux = base((1, [(b"VERSION", b"1")]))
deux["000004.log"] = m.ajouter(b"", m.lot(9, [(META, b"y")]))
nom, nouveau = m.regler(deux)
verifier(nom == "000004.log" and dernier_lot(nouveau)[0] == 10, "deux journaux : le plus récent, après sa séquence")

abime = dict(petit, **{"000003.log": petit["000003.log"][:-1] + b"\x00"})
for mauvais, quoi in ((abime, "un octet changé (CRC faux)"),
                      (dict(petit, **{"000003.log": petit["000003.log"][:-3]}), "coupé"),
                      (dict(petit, **{"000003.log": petit["000003.log"] + bytes(20)}), "bourré de zéros préalloués"),
                      ({k: v for k, v in petit.items() if k != "CURRENT"}, "sans CURRENT"),
                      ({k: v for k, v in petit.items() if not k.endswith(".log")}, "sans journal")):
    verifier(refuse(m.regler, mauvais), f"base illisible ({quoi}) : refusée")

with tempfile.TemporaryDirectory() as d:
    steam, etat, avant = f"{d}/Steam", f"{d}/etat/steam-menus", f"{d}/etat/avant"
    dossier = os.path.join(steam, m.BASE)
    appels = []

    def passe(tourne=False):
        def regarde():
            appels.append(1)
            return tourne
        return m.passe(steam=steam, etat=etat, avant=avant, tourne=regarde)

    verifier(passe() is None and not os.path.exists(etat), "Steam jamais ouvert (pas de base) : on attend")
    os.makedirs(dossier)
    for nom, contenu in petit.items():
        open(os.path.join(dossier, nom), "wb").write(contenu)
    open(os.path.join(dossier, "LOCK"), "wb").close()
    journal = os.path.join(dossier, "000003.log")
    verifier(passe(tourne=True) is None and open(journal, "rb").read() == petit["000003.log"],
             "Steam ouvert : rien n'est écrit")
    with open(os.path.join(dossier, "LOCK"), "a+b") as verrou:
        # Un autre processus tient le verrou (Chromium) : lockf est par processus.
        pid = os.fork()
        if pid == 0:
            fcntl.lockf(verrou, fcntl.LOCK_EX)
            os.write(1, b"")
            import time
            time.sleep(3)
            os._exit(0)
        import time
        time.sleep(0.5)
        verifier(passe() is None and open(journal, "rb").read() == petit["000003.log"],
                 "base verrouillée par un autre : rien n'est écrit")
        os.waitpid(pid, 0)
    verifier(passe() == "écrit" and dernier_lot(open(journal, "rb").read())[2][0][1] == m.CLE,
             "Steam fermé, base libre : écrit")
    verifier(open(os.path.join(avant, "000003.log"), "rb").read() == petit["000003.log"],
             "l'ancien journal gardé à côté")
    verifier(os.path.exists(etat), "noté comme fait")

    # La personne éteint le mode : Steam écrit "false" ; on n'y revient pas.
    eteint = m.ajouter(open(journal, "rb").read(), m.lot(9, [(m.CLE, b"\x01false")]))
    open(journal, "wb").write(eteint)
    appels.clear()
    verifier(passe() == "fait" and open(journal, "rb").read() == eteint and not appels,
             "éteint par la personne : jamais rallumé")

    os.remove(etat)
    verifier(passe() == "déjà" and open(journal, "rb").read() == eteint and os.path.exists(etat),
             "état perdu, clé déjà là : noté, rien d'écrit")

    os.remove(etat)
    open(journal, "wb").write(b"\x01\x02\x03")
    verifier(refuse(passe) and open(journal, "rb").read() == b"\x01\x02\x03" and not os.path.exists(etat),
             "base illisible : rien n'est écrit ni noté")

if FAUTES:
    print(f"steam menus : {FAUTES} faute(s) sur {CAS} cas")
    sys.exit(1)
print(f"steam menus : {CAS} cas, 0 faute")
