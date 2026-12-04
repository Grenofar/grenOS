"""Une clé d'accès du TÉLÉPHONE, par un QR code : le transport « hybride ».

C'est ce que fait Windows quand on choisit « iPhone, iPad ou appareil
Android » : un QR code s'affiche, le téléphone le lit avec son appareil photo,
prouve qu'il est à côté par le Bluetooth, et la demande du site passe par un
relais chiffré (le serveur de tunnel de Google ou d'Apple). Le téléphone
garde sa clé ; le PC ne voit passer que la réponse signée.

Le protocole est celui de FIDO (CTAP 2.2, « hybrid », alias caBLE v2), écrit
ici d'après le code de Chromium (device/fido/cable/), sans bibliothèque de
plus que `cryptography`, déjà dans grenOS :

  1. QR : « FIDO:/ » + des chiffres qui portent un petit CBOR (notre clé
     publique d'identité, un secret de 16 octets, le genre de demande).
  2. Bluetooth : le téléphone annonce 20 octets chiffrés avec une clé tirée
     du secret. Les déchiffrer donne le serveur de tunnel et la « route ».
  3. Tunnel : wss://<serveur>/cable/connect/<route>/<id de tunnel>, puis une
     poignée de main Noise (KNpsk0, P-256, AES-GCM, SHA-256).
  4. La demande CTAP2 du navigateur part telle quelle ; la réponse revient.

Ce module ne dessine rien : la fenêtre (grenos-cles-acces-fenetre) affiche le
QR et appelle `Session`. Essai sans téléphone : `python3 hybride.py --essai`.
"""
import base64
import hashlib
import hmac
import os
import socket
import ssl
import struct
import time

from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
from cryptography.hazmat.primitives.kdf.hkdf import HKDF

import cles_acces
from cles_acces import cbor, decbor

UUID_FIDO = "0000fff9-0000-1000-8000-00805f9b34fb"
UUID_GOOGLE = "0000fde2-0000-1000-8000-00805f9b34fb"
DOMAINES = ("cable.ua5v.com", "cable.auth.com")

EID_KEY, TUNNEL_ID, PSK = 1, 2, 3


class ErreurHybride(Exception):
    pass


def deriver(secret, sel, but, longueur):
    return HKDF(algorithm=hashes.SHA256(), length=longueur, salt=sel or None,
                info=struct.pack("<I", but)).derive(secret)


# ----------------------------------------------------------------- le QR code

LARGEURS = (0, 3, 5, 8, 10, 13, 15)


def en_chiffres(octets):
    sortie = []
    while len(octets) >= 7:
        sortie.append("%017d" % int.from_bytes(octets[:7], "little"))
        octets = octets[7:]
    if octets:
        sortie.append("%0*d" % (LARGEURS[len(octets)], int.from_bytes(octets, "little")))
    return "".join(sortie)


def depuis_chiffres(texte):
    sortie = b""
    while len(texte) >= 17:
        sortie += int(texte[:17]).to_bytes(7, "little")
        texte = texte[17:]
    if texte:
        n = LARGEURS.index(len(texte))
        sortie += int(texte).to_bytes(n, "little")
    return sortie


def point(cle_publique, compresse=False):
    return cle_publique.public_bytes(
        serialization.Encoding.X962,
        serialization.PublicFormat.CompressedPoint if compresse else serialization.PublicFormat.UncompressedPoint)


# ----------------------------------------------------------------- le Bluetooth

def lire_annonce(cle_eid, annonce):
    """Les 20 octets annoncés : rend (eid en clair, route, domaine) ou None."""
    if len(annonce) != 20:
        return None
    chiffre, etiquette = annonce[:16], annonce[16:]
    attendu = hmac.new(cle_eid[32:], chiffre, hashlib.sha256).digest()[:4]
    if not hmac.compare_digest(attendu, etiquette):
        return None
    dechiffreur = Cipher(algorithms.AES(cle_eid[:32]), modes.ECB()).decryptor()
    clair = dechiffreur.update(chiffre) + dechiffreur.finalize()
    if clair[0] != 0:
        return None
    route = clair[11:14]
    domaine = struct.unpack("<H", clair[14:16])[0]
    hote = nom_du_domaine(domaine)
    if hote is None:
        return None
    return clair, route, hote


def nom_du_domaine(numero):
    if numero < 256:
        return DOMAINES[numero] if numero < len(DOMAINES) else None
    entree = b"caBLEv2 tunnel server domain" + struct.pack("<H", numero) + b"\x00"
    valeur = int.from_bytes(hashlib.sha256(entree).digest()[:8], "little")
    tld = (".com", ".org", ".net", ".info")[valeur & 3]
    valeur >>= 2
    lettres = "abcdefghijklmnopqrstuvwxyz234567"
    nom = ""
    while valeur:
        nom += lettres[valeur & 31]
        valeur >>= 5
    return "cable." + nom + tld


def chiffrer_annonce(cle_eid, clair):
    """Ce que fait le téléphone : sert à l'essai."""
    chiffreur = Cipher(algorithms.AES(cle_eid[:32]), modes.ECB()).encryptor()
    chiffre = chiffreur.update(clair) + chiffreur.finalize()
    return chiffre + hmac.new(cle_eid[32:], chiffre, hashlib.sha256).digest()[:4]


# ----------------------------------------------------------------- Noise

def _hkdf(ck, ikm, n):
    return HKDF(algorithm=hashes.SHA256(), length=32 * n, salt=ck, info=b"").derive(ikm)


class Noise:
    def __init__(self, nom):
        nom = nom.encode("ascii")
        self.ck = nom.ljust(32, b"\x00") if len(nom) <= 32 else hashlib.sha256(nom).digest()
        self.h = self.ck
        self.k = None
        self.n = 0

    def mix_hash(self, donnees):
        self.h = hashlib.sha256(self.h + donnees).digest()

    def mix_key(self, ikm):
        sortie = _hkdf(self.ck, ikm, 2)
        self.ck, self.k, self.n = sortie[:32], sortie[32:], 0

    def mix_key_and_hash(self, ikm):
        sortie = _hkdf(self.ck, ikm, 3)
        self.ck = sortie[:32]
        self.mix_hash(sortie[32:64])
        self.k, self.n = sortie[64:], 0

    def _nonce(self):
        nonce = struct.pack(">I", self.n) + b"\x00" * 8
        self.n += 1
        return nonce

    def chiffrer_et_hacher(self, clair):
        chiffre = AESGCM(self.k).encrypt(self._nonce(), clair, self.h)
        self.mix_hash(chiffre)
        return chiffre

    def dechiffrer_et_hacher(self, chiffre):
        clair = AESGCM(self.k).decrypt(self._nonce(), chiffre, self.h)
        self.mix_hash(chiffre)
        return clair

    def cles_de_trafic(self):
        sortie = _hkdf(self.ck, b"", 2)
        return sortie[:32], sortie[32:]


def ecdh(privee, publique_brute):
    publique = ec.EllipticCurvePublicKey.from_encoded_point(ec.SECP256R1(), publique_brute)
    return privee.exchange(ec.ECDH(), publique)


class Initiateur:
    """La poignée de main côté PC, cas du QR code (KNpsk0)."""

    def __init__(self, psk, identite):
        self.psk, self.identite = psk, identite

    def premier_message(self):
        self.noise = Noise("Noise_KNpsk0_P256_AESGCM_SHA256")
        self.noise.mix_hash(b"\x01")
        self.noise.mix_hash(point(self.identite.public_key()))
        self.noise.mix_key_and_hash(self.psk)
        self.ephemere = ec.generate_private_key(ec.SECP256R1())
        e = point(self.ephemere.public_key())
        self.noise.mix_hash(e)
        self.noise.mix_key(e)
        return e + self.noise.chiffrer_et_hacher(b"")

    def reponse(self, message):
        if len(message) != 65 + 16:
            raise ErreurHybride("réponse de poignée de main de taille %d" % len(message))
        pair = message[:65]
        self.noise.mix_hash(pair)
        self.noise.mix_key(pair)
        self.noise.mix_key(ecdh(self.ephemere, pair))
        self.noise.mix_key(ecdh(self.identite, pair))
        if self.noise.dechiffrer_et_hacher(message[65:]) != b"":
            raise ErreurHybride("poignée de main non vide")
        ecriture, lecture = self.noise.cles_de_trafic()
        return Chiffreur(lecture, ecriture)


class Chiffreur:
    def __init__(self, lecture, ecriture):
        self.lecture, self.ecriture = AESGCM(lecture), AESGCM(ecriture)
        self.n_lecture = self.n_ecriture = 0

    @staticmethod
    def _nonce(n):
        return b"\x00" * 8 + struct.pack(">I", n)

    def chiffrer(self, clair):
        taille = (len(clair) + 1 + 31) & ~31
        bourrage = taille - len(clair) - 1
        message = clair + b"\x00" * bourrage + bytes([bourrage])
        sortie = self.ecriture.encrypt(self._nonce(self.n_ecriture), message, None)
        self.n_ecriture += 1
        return sortie

    def dechiffrer(self, chiffre):
        clair = self.lecture.decrypt(self._nonce(self.n_lecture), chiffre, None)
        self.n_lecture += 1
        if not clair or clair[-1] + 1 > len(clair):
            raise ErreurHybride("bourrage invalide")
        return clair[:len(clair) - clair[-1] - 1]


# ----------------------------------------------------------------- WebSocket

class Tunnel:
    """Un client WebSocket minimal (RFC 6455), messages binaires seulement."""

    def __init__(self, hote, chemin, delai=20):
        brut = socket.create_connection((hote, 443), timeout=delai)
        self.s = ssl.create_default_context().wrap_socket(brut, server_hostname=hote)
        cle = base64.b64encode(os.urandom(16)).decode()
        demande = ("GET %s HTTP/1.1\r\nHost: %s\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
                   "Sec-WebSocket-Key: %s\r\nSec-WebSocket-Version: 13\r\n"
                   "Sec-WebSocket-Protocol: fido.cable\r\n\r\n") % (chemin, hote, cle)
        self.s.sendall(demande.encode())
        tete = b""
        while b"\r\n\r\n" not in tete:
            morceau = self.s.recv(4096)
            if not morceau:
                raise ErreurHybride("le serveur de tunnel a fermé")
            tete += morceau
        tete, self.tampon = tete.split(b"\r\n\r\n", 1)
        lignes = tete.decode("latin-1").split("\r\n")
        if " 101 " not in lignes[0] + " ":
            raise ErreurHybride("serveur de tunnel : " + lignes[0])
        champs = {l.split(":", 1)[0].strip().lower(): l.split(":", 1)[1].strip() for l in lignes[1:] if ":" in l}
        attendu = base64.b64encode(hashlib.sha1((cle + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode()).digest()).decode()
        if champs.get("sec-websocket-accept") != attendu or champs.get("sec-websocket-protocol") != "fido.cable":
            raise ErreurHybride("le serveur de tunnel n'a pas accepté le protocole")

    def _lire(self, n):
        while len(self.tampon) < n:
            morceau = self.s.recv(65536)
            if not morceau:
                raise ErreurHybride("tunnel fermé")
            self.tampon += morceau
        sortie, self.tampon = self.tampon[:n], self.tampon[n:]
        return sortie

    def envoyer(self, donnees, code=2):
        masque = os.urandom(4)
        n = len(donnees)
        if n < 126:
            tete = struct.pack("!BB", 0x80 | code, 0x80 | n)
        elif n < 65536:
            tete = struct.pack("!BBH", 0x80 | code, 0x80 | 126, n)
        else:
            tete = struct.pack("!BBQ", 0x80 | code, 0x80 | 127, n)
        self.s.sendall(tete + masque + bytes(b ^ masque[i % 4] for i, b in enumerate(donnees)))

    def recevoir(self):
        message = b""
        while True:
            a, b = self._lire(2)
            n = b & 0x7f
            if n == 126:
                n = struct.unpack("!H", self._lire(2))[0]
            elif n == 127:
                n = struct.unpack("!Q", self._lire(8))[0]
            masque = self._lire(4) if b & 0x80 else None
            donnees = self._lire(n)
            if masque:
                donnees = bytes(x ^ masque[i % 4] for i, x in enumerate(donnees))
            code = a & 0x0f
            if code == 8:
                raise ErreurHybride("le téléphone a fermé le tunnel")
            if code == 9:
                self.envoyer(donnees, code=10)
                continue
            if code == 10:
                continue
            message += donnees
            if a & 0x80:
                return message

    def fermer(self):
        try:
            self.envoyer(b"\x03\xe8", code=8)
            self.s.close()
        except OSError:
            pass


# ----------------------------------------------------------------- la session

class Session:
    """Un QR code, et ce qui suit quand un téléphone le lit."""

    def __init__(self, genre="ga"):
        self.identite = ec.generate_private_key(ec.SECP256R1())
        self.secret = os.urandom(16)
        self.cle_eid = deriver(self.secret, b"", EID_KEY, 64)
        self.id_tunnel = deriver(self.secret, b"", TUNNEL_ID, 16)
        self.genre = genre
        self.annonce = None

    def texte_qr(self):
        return "FIDO:/" + en_chiffres(cbor({
            0: point(self.identite.public_key(), compresse=True),
            1: self.secret,
            2: len(DOMAINES),
            3: int(time.time()),
            4: False,
            5: self.genre,
        }))

    def essayer_annonce(self, donnees):
        """Appelée pour chaque annonce Bluetooth vue ; True si c'est la nôtre."""
        lue = lire_annonce(self.cle_eid, bytes(donnees))
        if lue:
            self.annonce = lue
        return lue is not None

    def transmettre(self, requete, annule=lambda: False):
        """Envoie la demande CTAP2 (octet de commande + CBOR) ; rend la réponse."""
        if not self.annonce:
            raise ErreurHybride("aucun téléphone n'a encore répondu")
        clair, route, hote = self.annonce
        psk = deriver(self.secret, clair, PSK, 32)
        tunnel = Tunnel(hote, "/cable/connect/%s/%s" % (route.hex().upper(), self.id_tunnel.hex().upper()))
        try:
            main = Initiateur(psk, self.identite)
            tunnel.envoyer(main.premier_message())
            message = tunnel.recevoir()
            if message == b"\x00":  # le signal « le téléphone est là » du serveur
                message = tunnel.recevoir()
            chiffreur = main.reponse(message)
            # Le premier message du téléphone : son getInfo (révision 1 : CBOR nu).
            premier = chiffreur.dechiffrer(tunnel.recevoir())
            try:
                table, _ = decbor(premier)
                if isinstance(table, dict) and 3 in table and "ctap" not in (table.get(3) or []):
                    raise ErreurHybride("ce téléphone ne propose pas de clé d'accès")
            except cles_acces.ErreurCbor:
                pass
            if annule():
                raise ErreurHybride("annulé")
            tunnel.envoyer(chiffreur.chiffrer(b"\x01" + bytes(requete)))
            while True:
                recu = chiffreur.dechiffrer(tunnel.recevoir())
                if not recu:
                    continue
                if recu[0] == 1:
                    reponse = recu[1:]
                    break
                if recu[0] == 0:
                    raise ErreurHybride("le téléphone a arrêté")
                # 2 = mise à jour (liaison), 3 = JSON : rien à en faire ici.
            try:
                tunnel.envoyer(chiffreur.chiffrer(b"\x00"))
            except OSError:
                pass
            return reponse
        finally:
            tunnel.fermer()


# ----------------------------------------------------------------- l'essai

def _essai():
    for n in range(0, 40):
        octets = os.urandom(n)
        assert depuis_chiffres(en_chiffres(octets)) == octets, n
    assert len(en_chiffres(b"\xff" * 7)) == 17

    session = Session("mc")
    texte = session.texte_qr()
    assert texte.startswith("FIDO:/") and texte[6:].isdigit()
    table, _ = decbor(depuis_chiffres(texte[6:]))
    assert len(table[0]) == 33 and table[1] == session.secret and table[5] == "mc"

    # Le téléphone, simulé : il lit le QR, annonce, et répond à la poignée de main.
    clair = b"\x00" + os.urandom(10) + b"\xab\xcd\xef" + struct.pack("<H", 0)
    annonce = chiffrer_annonce(session.cle_eid, clair)
    assert not session.essayer_annonce(b"\x01" + annonce[1:])
    assert session.essayer_annonce(annonce)
    _, route, hote = session.annonce
    assert route == b"\xab\xcd\xef" and hote == "cable.ua5v.com"
    assert nom_du_domaine(1) == "cable.auth.com" and nom_du_domaine(7) is None
    assert nom_du_domaine(300).startswith("cable.")

    psk = deriver(session.secret, clair, PSK, 32)
    main = Initiateur(psk, session.identite)
    premier = main.premier_message()
    # Côté téléphone (le répondeur), écrit à part pour croiser les calculs.
    pub_identite = ec.EllipticCurvePublicKey.from_encoded_point(ec.SECP256R1(), table[0])
    r = Noise("Noise_KNpsk0_P256_AESGCM_SHA256")
    r.mix_hash(b"\x01")
    r.mix_hash(point(pub_identite))
    r.mix_key_and_hash(psk)
    e_pc = premier[:65]
    r.mix_hash(e_pc)
    r.mix_key(e_pc)
    assert r.dechiffrer_et_hacher(premier[65:]) == b""
    e_tel = ec.generate_private_key(ec.SECP256R1())
    r.mix_hash(point(e_tel.public_key()))
    r.mix_key(point(e_tel.public_key()))
    r.mix_key(ecdh(e_tel, e_pc))
    r.mix_key(e_tel.exchange(ec.ECDH(), pub_identite))
    reponse = point(e_tel.public_key()) + r.chiffrer_et_hacher(b"")
    pc = main.reponse(reponse)
    lecture_tel, ecriture_tel = r.cles_de_trafic()
    tel = Chiffreur(lecture_tel, ecriture_tel)
    for message in (b"", b"\x01" + b"x" * 31, os.urandom(100)):
        assert tel.dechiffrer(pc.chiffrer(message)) == message
        assert pc.dechiffrer(tel.chiffrer(message)) == message
    print("hybride : essai réussi")


if __name__ == "__main__":
    import sys
    if "--essai" in sys.argv:
        _essai()
