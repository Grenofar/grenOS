"""Les clés d'accès (passkeys) de grenOS : ce qui les garde et les signe.

Demandé le 4 décembre par Grenofar : « ajoute un système de clé d'accès,
direct dans le PC ou un QR code à scanner pour en utiliser une depuis son
mobile, comme Windows ».

COMMENT LE NAVIGATEUR LES TROUVE

Firefox et Chromium savent parler à une clé de sécurité USB (FIDO2). grenOS
leur en présente une, VIRTUELLE : `grenos-cles-acces-relais` (root) crée un
périphérique HID par /dev/uhid, et `grenos-cles-acces` (dans la session) lui
répond. Pour le navigateur, c'est une clé branchée ; pour la personne, c'est
une fenêtre de grenOS qui demande « sur ce PC, ou avec ton téléphone ? »,
comme Windows Hello.

Ce module ne fait ni HID ni fenêtre : le CBOR, le magasin des clés, et les
réponses CTAP2 (getInfo, makeCredential, getAssertion). Il s'essaie seul :
`python3 cles_acces.py --essai`.

OÙ SONT LES CLÉS

~/.local/share/grenos/cles-acces.json, lisible par la personne seule (0600),
comme les clés SSH. Chaque clé est une paire P-256 (ES256) liée à UN site ;
la clé privée ne sort jamais de ce fichier. Elles ne se synchronisent pas
(drapeaux BE/BS à zéro) : ce sont des clés « de cet appareil », comme celles
de Windows Hello.

Le fichier retient aussi les identifiants des clés vues passer par un
TÉLÉPHONE : un navigateur demande d'abord en silence (up=false) si la clé
connaît un identifiant, et une clé qui répond « non » n'est plus jamais
interrogée. Pour les clés du téléphone, on répond donc « oui », et la vraie
demande part ensuite vers le téléphone.
"""
import base64
import hashlib
import json
import os
import struct
import time

from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec

FICHIER = os.path.expanduser("~/.local/share/grenos/cles-acces.json")

# L'identifiant du modèle d'authentificateur (AAGUID), fixe pour grenOS.
AAGUID = bytes.fromhex("6772656e4f53206163636573732d6b31")

# Les codes CTAP2 dont on se sert.
OK = 0x00
ERR_INVALID_COMMAND = 0x01
ERR_INVALID_PARAMETER = 0x02
ERR_INVALID_LENGTH = 0x03
ERR_INVALID_CBOR = 0x12
ERR_MISSING_PARAMETER = 0x14
ERR_CREDENTIAL_EXCLUDED = 0x19
ERR_UNSUPPORTED_ALGORITHM = 0x26
ERR_OPERATION_DENIED = 0x27
ERR_KEEPALIVE_CANCEL = 0x2D
ERR_NO_CREDENTIALS = 0x2E
ERR_NOT_ALLOWED = 0x30
ERR_USER_ACTION_TIMEOUT = 0x2F
ERR_OTHER = 0x7F

CMD_MAKE_CREDENTIAL = 0x01
CMD_GET_ASSERTION = 0x02
CMD_GET_INFO = 0x04
CMD_CLIENT_PIN = 0x06
CMD_RESET = 0x07
CMD_GET_NEXT_ASSERTION = 0x08
CMD_SELECTION = 0x0B


# ----------------------------------------------------------------- CBOR
# Juste ce que CTAP2 emploie : entiers, octets, textes, listes, tables,
# booléens. L'encodage est CANONIQUE (clés triées par longueur puis octets),
# comme CTAP2 l'exige.

class ErreurCbor(ValueError):
    pass


def _tete(majeur, n):
    if n < 24:
        return bytes([majeur << 5 | n])
    if n < 0x100:
        return bytes([majeur << 5 | 24, n])
    if n < 0x10000:
        return bytes([majeur << 5 | 25]) + struct.pack(">H", n)
    if n < 0x100000000:
        return bytes([majeur << 5 | 26]) + struct.pack(">I", n)
    return bytes([majeur << 5 | 27]) + struct.pack(">Q", n)


def cbor(valeur):
    if valeur is True:
        return b"\xf5"
    if valeur is False:
        return b"\xf4"
    if valeur is None:
        return b"\xf6"
    if isinstance(valeur, int):
        return _tete(0, valeur) if valeur >= 0 else _tete(1, -1 - valeur)
    if isinstance(valeur, (bytes, bytearray)):
        return _tete(2, len(valeur)) + bytes(valeur)
    if isinstance(valeur, str):
        b = valeur.encode("utf-8")
        return _tete(3, len(b)) + b
    if isinstance(valeur, (list, tuple)):
        return _tete(4, len(valeur)) + b"".join(cbor(v) for v in valeur)
    if isinstance(valeur, dict):
        paires = sorted(((cbor(k), cbor(v)) for k, v in valeur.items()),
                        key=lambda p: (len(p[0]), p[0]))
        return _tete(5, len(paires)) + b"".join(k + v for k, v in paires)
    raise ErreurCbor("type non pris en charge : %r" % type(valeur))


def decbor(donnees):
    """Lit UNE valeur ; rend (valeur, reste)."""
    def lire(i, profondeur=0):
        if profondeur > 16:
            raise ErreurCbor("trop imbriqué")
        if i >= len(donnees):
            raise ErreurCbor("tronqué")
        premier = donnees[i]
        majeur, info = premier >> 5, premier & 31
        i += 1
        if info < 24:
            n = info
        elif info in (24, 25, 26, 27):
            taille = 1 << (info - 24)
            if i + taille > len(donnees):
                raise ErreurCbor("tronqué")
            n = int.from_bytes(donnees[i:i + taille], "big")
            i += taille
        else:
            raise ErreurCbor("longueur indéfinie refusée")
        if majeur == 0:
            return n, i
        if majeur == 1:
            return -1 - n, i
        if majeur in (2, 3):
            if i + n > len(donnees):
                raise ErreurCbor("tronqué")
            brut = bytes(donnees[i:i + n])
            return (brut if majeur == 2 else brut.decode("utf-8")), i + n
        if majeur == 4:
            liste = []
            for _ in range(n):
                v, i = lire(i, profondeur + 1)
                liste.append(v)
            return liste, i
        if majeur == 5:
            table = {}
            for _ in range(n):
                k, i = lire(i, profondeur + 1)
                v, i = lire(i, profondeur + 1)
                table[k] = v
            return table, i
        if majeur == 6:  # étiquette : ignorée, la valeur suit
            return lire(i, profondeur + 1)
        if majeur == 7:
            if info == 20:
                return False, i
            if info == 21:
                return True, i
            if info in (22, 23):
                return None, i
        raise ErreurCbor("valeur inconnue")
    valeur, fin = lire(0)
    return valeur, bytes(donnees[fin:])


def b64(octets):
    return base64.urlsafe_b64encode(octets).rstrip(b"=").decode("ascii")


def deb64(texte):
    return base64.urlsafe_b64decode(texte + "=" * (-len(texte) % 4))


# ----------------------------------------------------------------- le magasin

def lire_magasin(chemin=None):
    chemin = chemin or FICHIER
    try:
        with open(chemin, encoding="utf-8") as f:
            magasin = json.load(f)
    except (OSError, ValueError):
        magasin = {}
    magasin.setdefault("cles", [])
    magasin.setdefault("telephone", [])
    return magasin


def ecrire_magasin(magasin, chemin=None):
    chemin = chemin or FICHIER
    os.makedirs(os.path.dirname(chemin), exist_ok=True)
    provisoire = chemin + ".neuf"
    fd = os.open(provisoire, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(fd, "w", encoding="utf-8") as f:
        json.dump(magasin, f, ensure_ascii=False, indent=1)
    os.chmod(provisoire, 0o600)
    os.replace(provisoire, chemin)


def liste_publique(chemin=None):
    """Ce que montre Réglages : jamais la clé privée."""
    return [{"id": c["id"], "site": c["site"], "nom": c["utilisateur"].get("nom", ""),
             "affiche": c["utilisateur"].get("affiche", ""), "cree": c.get("cree", ""),
             "utilise": c.get("utilise", "")}
            for c in lire_magasin(chemin)["cles"]]


def oublier(identifiant, chemin=None):
    magasin = lire_magasin(chemin)
    avant = len(magasin["cles"])
    magasin["cles"] = [c for c in magasin["cles"] if c["id"] != identifiant]
    ecrire_magasin(magasin, chemin)
    return avant != len(magasin["cles"])


def retenir_telephone(identifiant, site, chemin=None):
    magasin = lire_magasin(chemin)
    cle = b64(identifiant)
    if not any(t["id"] == cle and t["site"] == site for t in magasin["telephone"]):
        magasin["telephone"].append({"id": cle, "site": site})
        magasin["telephone"] = magasin["telephone"][-500:]
        ecrire_magasin(magasin, chemin)


# ----------------------------------------------------------------- CTAP2

def maintenant():
    return time.strftime("%Y-%m-%d %H:%M")


def cle_cose(publique):
    nombres = publique.public_numbers()
    return {1: 2, 3: -7, -1: 1,
            -2: nombres.x.to_bytes(32, "big"), -3: nombres.y.to_bytes(32, "big")}


def donnees_auth(site, drapeaux, attestee=b""):
    return hashlib.sha256(site.encode("utf-8")).digest() + bytes([drapeaux]) \
        + struct.pack(">I", 0) + attestee


UP, UV, AT = 0x01, 0x04, 0x40


def info():
    return OK, cbor({
        1: ["FIDO_2_0"],
        3: AAGUID,
        4: {"rk": True, "up": True, "uv": True, "plat": False},
        5: 4096,
        9: ["usb"],
        10: [{"alg": -7, "type": "public-key"}],
    })


class Demande:
    """Une demande lue et vérifiée, ce que la fenêtre doit montrer."""

    def __init__(self, commande, table):
        self.commande = commande
        self.table = table
        if commande == CMD_MAKE_CREDENTIAL:
            self.genre = "mc"
            rp = table.get(2) or {}
            self.site = rp.get("id", "")
            self.nom_site = rp.get("name", "") or self.site
            self.hachage = table.get(1)
            self.utilisateur = table.get(3) or {}
            options = table.get(7) or {}
            self.up = True
            self.uv = bool(options.get("uv", False))
            self.liste = table.get(5) or []
            if not isinstance(self.hachage, bytes) or not self.site or not isinstance(self.utilisateur.get("id"), bytes):
                raise ValueError(ERR_MISSING_PARAMETER)
            if not any(p.get("alg") == -7 and p.get("type") == "public-key" for p in (table.get(4) or [])):
                raise ValueError(ERR_UNSUPPORTED_ALGORITHM)
        else:
            self.genre = "ga"
            self.site = table.get(1, "")
            self.nom_site = self.site
            self.hachage = table.get(2)
            options = table.get(5) or {}
            self.up = bool(options.get("up", True))
            self.uv = bool(options.get("uv", False))
            self.liste = table.get(3) or []
            if not isinstance(self.hachage, bytes) or not isinstance(self.site, str) or not self.site:
                raise ValueError(ERR_MISSING_PARAMETER)
        self.ids = [d.get("id") for d in self.liste if isinstance(d, dict) and isinstance(d.get("id"), bytes)]


def lire_demande(message):
    """`message` = l'octet de commande + le CBOR. Rend une Demande ou un code."""
    if not message:
        return ERR_INVALID_LENGTH
    try:
        table, reste = decbor(message[1:])
    except (ErreurCbor, UnicodeDecodeError):
        return ERR_INVALID_CBOR
    if not isinstance(table, dict):
        return ERR_INVALID_CBOR
    try:
        return Demande(message[0], table)
    except ValueError as e:
        return e.args[0] if e.args and isinstance(e.args[0], int) else ERR_INVALID_PARAMETER
    except (AttributeError, TypeError):
        return ERR_INVALID_PARAMETER


def cles_du_site(demande, chemin=None):
    """Les clés de ce PC qui conviennent à la demande."""
    magasin = lire_magasin(chemin)
    du_site = [c for c in magasin["cles"] if c["site"] == demande.site]
    if demande.ids:
        voulus = {b64(i) for i in demande.ids}
        return [c for c in du_site if c["id"] in voulus]
    return du_site


def ids_du_telephone(demande, chemin=None):
    magasin = lire_magasin(chemin)
    voulus = {b64(i) for i in demande.ids}
    return [deb64(t["id"]) for t in magasin["telephone"]
            if t["site"] == demande.site and t["id"] in voulus]


def creer(demande, uv, chemin=None):
    """makeCredential sur ce PC, une fois la personne d'accord."""
    privee = ec.generate_private_key(ec.SECP256R1())
    identifiant = os.urandom(32)
    attestee = AAGUID + struct.pack(">H", len(identifiant)) + identifiant \
        + cbor(cle_cose(privee.public_key()))
    auth = donnees_auth(demande.site, UP | (UV if uv else 0) | AT, attestee)
    u = demande.utilisateur
    magasin = lire_magasin(chemin)
    # Une seule clé par compte et par site, comme partout : la nouvelle remplace.
    magasin["cles"] = [c for c in magasin["cles"]
                       if not (c["site"] == demande.site and c["utilisateur"]["id"] == b64(u["id"]))]
    magasin["cles"].append({
        "id": b64(identifiant),
        "site": demande.site,
        "nom_site": demande.nom_site,
        "utilisateur": {"id": b64(u["id"]), "nom": u.get("name", ""), "affiche": u.get("displayName", "")},
        "privee": privee.private_bytes(serialization.Encoding.DER, serialization.PrivateFormat.PKCS8,
                                       serialization.NoEncryption()).hex(),
        "cree": maintenant(),
        "utilise": "",
    })
    ecrire_magasin(magasin, chemin)
    return OK, cbor({1: "none", 2: auth, 3: {}})


def signer(demande, cle, up, uv, chemin=None):
    """getAssertion avec une clé de ce PC."""
    privee = serialization.load_der_private_key(bytes.fromhex(cle["privee"]), None)
    auth = donnees_auth(demande.site, (UP if up else 0) | (UV if uv else 0))
    signature = privee.sign(auth + demande.hachage, ec.ECDSA(hashes.SHA256()))
    reponse = {1: {"type": "public-key", "id": deb64(cle["id"])}, 2: auth, 3: signature}
    if not demande.ids:
        u = {"id": deb64(cle["utilisateur"]["id"])}
        if uv:
            if cle["utilisateur"].get("nom"):
                u["name"] = cle["utilisateur"]["nom"]
            if cle["utilisateur"].get("affiche"):
                u["displayName"] = cle["utilisateur"]["affiche"]
        reponse[4] = u
    if up:
        magasin = lire_magasin(chemin)
        for c in magasin["cles"]:
            if c["id"] == cle["id"]:
                c["utilise"] = maintenant()
        ecrire_magasin(magasin, chemin)
    return OK, cbor(reponse)


def sonder(demande, chemin=None):
    """getAssertion SILENCIEUX (up=false) : « connais-tu cet identifiant ? ».

    Une clé de ce PC : vraie réponse signée, sans présence. Une clé vue sur le
    téléphone : « oui », avec une signature factice — le navigateur ne la
    transmet jamais au site, il ne garde que l'identifiant, puis renvoie la
    vraie demande, qui partira vers le téléphone.
    """
    locales = cles_du_site(demande, chemin) if demande.ids else []
    if locales:
        return signer(demande, locales[0], up=False, uv=False, chemin=chemin)
    distants = ids_du_telephone(demande, chemin)
    if distants:
        return OK, cbor({1: {"type": "public-key", "id": distants[0]},
                         2: donnees_auth(demande.site, 0),
                         3: bytes.fromhex("3006020101020101")})
    return ERR_NO_CREDENTIALS, b""


def retenir_reponse_du_telephone(demande, statut_et_cbor, chemin=None):
    """Après un passage par le téléphone : noter l'identifiant de la clé."""
    if not statut_et_cbor or statut_et_cbor[0] != OK:
        return
    try:
        table, _ = decbor(statut_et_cbor[1:])
        if demande.genre == "mc":
            auth = table[2]
            longueur = struct.unpack(">H", auth[53:55])[0]
            identifiant = auth[55:55 + longueur]
        else:
            identifiant = (table.get(1) or {}).get("id")
        if isinstance(identifiant, bytes) and identifiant:
            retenir_telephone(identifiant, demande.site, chemin)
    except (ErreurCbor, KeyError, TypeError, struct.error, AttributeError):
        pass


# ----------------------------------------------------------------- l'essai

def _essai():
    import tempfile
    from cryptography.hazmat.primitives.asymmetric.utils import decode_dss_signature  # noqa: F401
    d = tempfile.mkdtemp()
    chemin = os.path.join(d, "cles.json")
    assert decbor(cbor({1: b"a", -2: [True, "é"], "rk": False}))[0] == {1: b"a", -2: [True, "é"], "rk": False}
    assert cbor({3: 1, 1: 2, -1: 3}) == bytes([0xa3, 0x01, 0x02, 0x03, 0x01, 0x20, 0x03])

    hachage = hashlib.sha256(b"client").digest()
    mc = bytes([CMD_MAKE_CREDENTIAL]) + cbor({
        1: hachage, 2: {"id": "exemple.org", "name": "Exemple"},
        3: {"id": b"\x01\x02", "name": "lea", "displayName": "Léa"},
        4: [{"alg": -7, "type": "public-key"}], 7: {"rk": True}})
    demande = lire_demande(mc)
    assert isinstance(demande, Demande) and demande.genre == "mc"
    statut, corps = creer(demande, uv=True, chemin=chemin)
    assert statut == OK
    table, _ = decbor(corps)
    auth = table[2]
    assert auth[:32] == hashlib.sha256(b"exemple.org").digest() and auth[32] == UP | UV | AT
    longueur = struct.unpack(">H", auth[53:55])[0]
    identifiant = auth[55:55 + longueur]
    cose, _ = decbor(auth[55 + longueur:])
    publique = ec.EllipticCurvePublicNumbers(int.from_bytes(cose[-2], "big"), int.from_bytes(cose[-3], "big"),
                                             ec.SECP256R1()).public_key()
    assert os.stat(chemin).st_mode & 0o777 == 0o600

    # Connexion sans liste (clé « découvrable »).
    ga = lire_demande(bytes([CMD_GET_ASSERTION]) + cbor({1: "exemple.org", 2: hachage}))
    cles = cles_du_site(ga, chemin)
    assert len(cles) == 1
    statut, corps = signer(ga, cles[0], up=True, uv=True, chemin=chemin)
    table, _ = decbor(corps)
    publique.verify(table[3], table[2] + hachage, ec.ECDSA(hashes.SHA256()))
    assert table[4]["name"] == "lea" and table[1]["id"] == identifiant

    # Le sondage silencieux : la clé du PC, une clé du téléphone, une inconnue.
    sonde = lire_demande(bytes([CMD_GET_ASSERTION]) + cbor({
        1: "exemple.org", 2: hachage, 3: [{"type": "public-key", "id": identifiant}], 5: {"up": False}}))
    assert sonde.up is False and sonder(sonde, chemin)[0] == OK
    inconnue = lire_demande(bytes([CMD_GET_ASSERTION]) + cbor({
        1: "exemple.org", 2: hachage, 3: [{"type": "public-key", "id": b"tel"}], 5: {"up": False}}))
    assert sonder(inconnue, chemin)[0] == ERR_NO_CREDENTIALS
    retenir_telephone(b"tel", "exemple.org", chemin)
    assert sonder(inconnue, chemin)[0] == OK
    autre_site = lire_demande(bytes([CMD_GET_ASSERTION]) + cbor({
        1: "autre.org", 2: hachage, 3: [{"type": "public-key", "id": b"tel"}], 5: {"up": False}}))
    assert sonder(autre_site, chemin)[0] == ERR_NO_CREDENTIALS

    # Réglages : la liste ne montre jamais la clé privée, et on peut oublier.
    publiques = liste_publique(chemin)
    assert publiques and "privee" not in publiques[0]
    assert oublier(publiques[0]["id"], chemin) and not liste_publique(chemin)

    assert lire_demande(bytes([CMD_MAKE_CREDENTIAL]) + cbor({1: hachage})) == ERR_MISSING_PARAMETER
    assert lire_demande(b"\x02\xff") == ERR_INVALID_CBOR
    print("cles_acces : essai réussi")


if __name__ == "__main__":
    import sys
    if "--essai" in sys.argv:
        _essai()
    elif "--liste" in sys.argv:
        print(json.dumps(liste_publique(), ensure_ascii=False))
