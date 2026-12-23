#!/usr/bin/env python3
"""L'ISO de grenOS Serveur, pour de vrai : installée dans une machine
virtuelle, démarrée, reliée par son code, commandée, éteinte par son bouton.

    python3 serveur/image/essai.py <image.iso> <grenserveur> [--uefi] [--cle] [--rapide] [--application <grenserveurs.deb>]
    python3 serveur/image/essai.py <image.iso> <grenserveur> --commun <grenos-garage.deb> [<grenos-serveur.deb>]

--cle : démarrer (en UEFI) sur une clé USB FAT32 où les fichiers de l'ISO ont été
copiés, ce que fait le créateur de clé (createur/), au lieu de l'ISO elle-même.
--rapide : installer, démarrer, relier ; sans l'installation d'une application.
--application : la machine devient ensuite un PC ordinaire (pare-feu fermé,
compte root verrouillé, comme sur grenOS) qui installe le .deb de GrenPlace et
choisit d'être un serveur.
--commun : trois serveurs sur un même réseau, réunis en un stockage commun ; on
en ajoute un, on le retire, on le débranche pendant qu'il part, il revient. Le deuxième .deb
met d'abord à jour l'OS de l'ISO (pour essayer sans la refaire).
Demande qemu-system-x86 (et ovmf pour --uefi ; xorriso, mtools, dosfstools et
fdisk pour --cle), le client OpenSSH, et KVM.
"""
import codecs
import json
import os
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time

iso, prog = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
CLE, RAPIDE = "--cle" in sys.argv, "--rapide" in sys.argv
UEFI = CLE or "--uefi" in sys.argv
APPLICATION = os.path.abspath(sys.argv[sys.argv.index("--application") + 1]) if "--application" in sys.argv else None
D = tempfile.mkdtemp(prefix="essai-serveur-")
MDP = "essai-grenos"
debut = time.time()


def port_libre():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


SSH, CODE, HOTE = port_libre(), port_libre(), port_libre()
COMMUN = [os.path.abspath(x) for x in sys.argv[sys.argv.index("--commun") + 1:]] if "--commun" in sys.argv else None


class Machine:
    def __init__(self, memoire, cd=False, d=None, ports=None, voisin=None):
        """`d` : son dossier (disque.qcow2). `voisin` : (port, rang) d'un
        réseau partagé avec d'autres machines."""
        d = d or D
        ports = ports or {SSH: 22, CODE: 47812, HOTE: 47822}
        serie, self.qmp = f"{d}/serie", f"{d}/qmp"
        for f in (serie, self.qmp):
            if os.path.exists(f):
                os.unlink(f)
        a = ["qemu-system-x86_64", "-machine", "q35", "-m", str(memoire), "-smp", "2", "-display", "none", "-no-user-config",
             "-drive", f"file={d}/disque.qcow2,if=virtio,format=qcow2,cache=unsafe",
             "-netdev", "user,id=n," + ",".join(f"hostfwd=tcp:127.0.0.1:{ici}-:{la}" for ici, la in ports.items()), "-device", "virtio-net-pci,netdev=n",
             "-chardev", f"socket,id=s,path={serie},server=on,wait=off", "-serial", "chardev:s", "-qmp", f"unix:{self.qmp},server=on,wait=off"]
        if voisin:
            a += ["-netdev", f"socket,id=lan,mcast=230.0.0.1:{voisin[0]},localaddr=127.0.0.1", "-device", f"virtio-net-pci,netdev=lan,mac=52:54:00:aa:bb:{voisin[1]:02x}"]
        if os.access("/dev/kvm", os.W_OK):
            a += ["-accel", "kvm", "-cpu", "host"]
        if UEFI:
            a += ["-drive", "if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd", "-drive", f"if=pflash,format=raw,file={D}/vars.fd"]
        if cd and CLE:
            a += ["-drive", f"if=none,id=cle,format=raw,file={D}/cle.img", "-device", "qemu-xhci", "-device", "usb-storage,drive=cle,removable=on,bootindex=0"]
        elif cd:
            a += ["-cdrom", iso, "-boot", "d"]
        self.p = subprocess.Popen(a)
        for _ in range(100):
            try:
                self.s = socket.socket(socket.AF_UNIX)
                self.s.connect(serie)
                break
            except OSError:
                time.sleep(0.1)
        # Un accent peut arriver en deux morceaux.
        self.lire = codecs.getincrementaldecoder("utf-8")("replace").decode
        self.tout = ""
        self.lu = 0

    def attendre(self, motif, delai=60):
        fin = time.time() + delai
        while True:
            m = re.search(motif, self.tout[self.lu:])
            if m:
                self.lu += m.end()
                return m
            if time.time() > fin or self.p.poll() is not None:
                print(self.tout[-3000:])
                sys.exit(f"\nÉCHEC : « {motif} » n'est pas venu en {delai} s")
            self.s.settimeout(0.5)
            try:
                self.tout += self.lire(self.s.recv(65536))
            except socket.timeout:
                pass

    def taper(self, texte):
        self.s.sendall(texte.encode())

    def commande(self, c, delai=60):
        """La sortie d'une commande tapée dans le terminal de la machine."""
        self.taper(f"{c}; echo FIN''FIN\n")
        i = self.lu
        self.attendre("FINFIN", delai)
        t = self.tout[i:self.lu]
        return re.sub(r"\x1b\[[0-9;?]*[a-zA-Z]", "", t).split("FIN''FIN")[-1].rsplit("FINFIN", 1)[0].replace("\r", "").strip()

    def bouton(self):
        q = socket.socket(socket.AF_UNIX)
        q.connect(self.qmp)
        q.recv(4096)
        for x in ("qmp_capabilities", "system_powerdown"):
            q.sendall(json.dumps({"execute": x}).encode())
            time.sleep(0.2)

    def finie(self, delai):
        """Attend l'arrêt SANS cesser de lire le port série : s'il se remplit,
        la machine attend trente secondes qu'on le vide avant de s'éteindre."""
        t = time.time()
        self.s.settimeout(0.5)
        while self.p.poll() is None:
            if time.time() - t > delai:
                self.p.kill()
                print(self.tout[-2000:])
                sys.exit(f"ÉCHEC : la machine ne s'est pas arrêtée en {delai} s")
            try:
                self.tout += self.lire(self.s.recv(65536))
            except OSError:
                time.sleep(0.1)
        dit(f"ok : éteinte en {time.time() - t:.0f} s")


def faire_la_cle():
    """La clé du créateur : MBR, une partition FAT32 active, les fichiers de
    l'ISO copiés, chacun relu contre sha256sum.txt."""
    img, d = f"{D}/cle.img", f"{D}/iso"
    subprocess.run(["xorriso", "-osirrox", "on", "-indev", iso, "-extract", "/", d], check=True, capture_output=True)
    # xorriso rend les fichiers en lecture seule, comme sur l'ISO.
    subprocess.run(["chmod", "-R", "u+w", d], check=True)
    subprocess.run(["sha256sum", "--quiet", "-c", "sha256sum.txt"], cwd=d, check=True)
    subprocess.run(["truncate", "-s", "1G", img], check=True)
    subprocess.run(["sfdisk", "-q", img], input=b"label: dos\nstart=2048, type=c, bootable\n", check=True)
    subprocess.run(["mkfs.vfat", "-F", "32", "-n", "GRENOS", "--offset", "2048", img, str((1024 - 1) * 1024)], check=True, capture_output=True)
    subprocess.run(["mcopy", "-s", "-i", img + "@@1M", *(os.path.join(d, x) for x in os.listdir(d)), "::"], check=True)
    shutil.rmtree(d)


def dit(texte):
    print(f"[{time.time() - debut:4.0f} s] {texte}", flush=True)


def pc(*a, bon=True, delai=120):
    r = subprocess.run([prog, *a], capture_output=True, text=True, timeout=delai, env=dict(os.environ, GRENSERVEURS_DOSSIER=f"{D}/pc", LANG="fr_FR.UTF-8", HOME=D))
    if bon and r.returncode:
        sys.exit(f"ÉCHEC : grenserveur {' '.join(a)} : code {r.returncode}\n{r.stdout}{r.stderr}")
    return r.stdout + r.stderr


def exige(vrai, quoi):
    if not vrai:
        sys.exit(f"ÉCHEC : {quoi}")
    dit("ok : " + quoi)


def salue(port):
    """Un serveur SSH répond-il à ce port ?"""
    try:
        with socket.create_connection(("127.0.0.1", port), 3) as s:
            s.settimeout(3)
            return s.recv(4) == b"SSH-"
    except OSError:
        return False


def stockage_commun():
    """Trois serveurs, un seul stockage."""
    noms, lan, serveurs = ["site", "fichiers", "sauvegardes"], port_libre(), {}
    s3 = {}

    def allumer(nom, ssh, code):
        return Machine(320, d=f"{D}/{nom}", ports={ssh: 22, code: 47812, s3[nom]: 3900}, voisin=(lan, noms.index(nom) + 1)), ssh, code

    def entrer(nom):
        """Se connecte, et lui donne son adresse sur le réseau des trois."""
        i, v = noms.index(nom), serveurs[nom][0]
        v.attendre("login: ", 90)
        v.taper("root\n"); v.attendre("(?i)password: "); v.taper(MDP + "\n"); v.attendre("# ", 20)
        v.commande(f"stty cols 200; export TERM=dumb NO_COLOR=1; hostname {nom}; echo {nom} > /etc/hostname; c=$(ip -o link | grep -i aa:bb:0{i + 1} | cut -d: -f2); ip link set $c up; ip addr add 192.168.77.2{i}/24 dev $c; until ip -4 addr | grep -q 10.0.2.; do sleep 0.3; done")

    try:
        for i, nom in enumerate(noms):
            os.makedirs(f"{D}/{nom}")
            subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-b", f"{D}/disque.qcow2", "-F", "qcow2", f"{D}/{nom}/disque.qcow2"], check=True)
            ssh, code, s3[nom] = port_libre(), port_libre(), port_libre()
            serveurs[nom] = allumer(nom, ssh, code)
        for nom in noms:
            v, ssh, code = serveurs[nom]
            entrer(nom)
            v.taper("gren relier\n")
            k = v.attendre(r"Code\S*\s+\S*?([0-9A-Z]{4}-[0-9A-Z]{4})", 20).group(1)
            pc("ajouter", k, f"127.0.0.1:{code}", "--port", str(ssh))
            v.attendre("C'est relié", 10)
            for f in reversed(COMMUN):
                pc("envoyer", nom, f)
                v.commande(f"dpkg -i '/srv/stockage/{os.path.basename(f)}'; rm '/srv/stockage/{os.path.basename(f)}'", 90)
        dit("trois serveurs reliés, sur le même réseau")
        ou = lambda nom: f"{nom}=192.168.77.2{noms.index(nom)}:2"
        print(pc("commun", "creer", ou("site"), ou("fichiers"), "--copies", "2"))
        e = json.loads(pc("commun", "etat"))
        exige(e["sante"]["etat"] == "healthy" and len(e["serveurs"]) == 2 and e["copies"] == 2, "deux serveurs réunis, deux copies de tout")
        exige(serveurs["site"][0].commande("ps -o user= -C garage").strip() not in ("", "root"), "Garage tourne sans droits")
        print("mémoire de Garage :", serveurs["site"][0].commande("ps -o rss= -C garage"), "Ko")
        with open(f"{D}/film été.bin", "wb") as f:
            f.write(os.urandom(24_000_000))
        pc("commun", "envoyer", f"{D}/film été.bin")
        exige("film été.bin" in pc("commun", "liste"), "un fichier rangé")
        print(pc("commun", "ajouter", ou("sauvegardes")))
        e = json.loads(pc("commun", "etat"))
        exige(e["sante"]["etat"] == "healthy" and len(e["serveurs"]) == 3, "un troisième serveur entre")
        def repartis():
            """Garage attend une minute avant de déplacer quoi que ce soit."""
            avant = []
            for _ in range(80):
                m = [int(x) for x in re.findall(r"(\d+) / 23", pc("commun", "ou", "film été.bin"))]
                if len(m) == 3 and min(m) > 0 and m == avant:
                    return m
                avant = m
                time.sleep(3)
            sys.exit(f"ÉCHEC : les morceaux ne se répartissent pas : {m}")

        morceaux = repartis()
        exige(len(morceaux) == 3 and min(morceaux) > 0 and sum(morceaux) >= 46, f"ses 23 morceaux vont aussi chez le nouveau : {morceaux}")

        def reprendre(quoi):
            d = tempfile.mkdtemp(dir=D)
            r = subprocess.run([prog, "commun", "prendre", "film été.bin"], cwd=d, env=dict(os.environ, GRENSERVEURS_DOSSIER=f"{D}/pc", LANG="fr_FR.UTF-8"), capture_output=True, text=True)
            exige(r.returncode == 0 and open(f"{d}/film été.bin", "rb").read() == open(f"{D}/film été.bin", "rb").read(), quoi)

        reprendre("il revient identique, en entier")
        # Un programme à toi, avec sa clé, par N'IMPORTE lequel des serveurs.
        k = json.loads(pc("commun", "cle", "monappli"))
        curl = lambda nom, *a: subprocess.run(["curl", "-s", "-m", "20", "--aws-sigv4", "aws:amz:garage:s3", "--user", f"{k['acces']}:{k['secret']}", "-w", "%{http_code}", *a[:-1], f"http://127.0.0.1:{s3[nom]}/commun/{a[-1]}"], capture_output=True, text=True).stdout
        exige(curl("site", "-X", "PUT", "-d", "coucou", "note.txt") == "200", "un programme écrit, par le serveur « site »")
        exige([curl(n, "note.txt") for n in noms] == ["coucou200"] * 3, "et relit la même chose par les trois serveurs")
        l = json.loads(pc("commun", "cle", "lecteur", "--lecture"))
        k = l
        exige(curl("site", "note.txt") == "coucou200" and curl("site", "-X", "PUT", "-d", "x", "note.txt").endswith("403"), "une clé « lecture » ne peut pas écrire")

        # La même chose par une IA : dossiers, renommer, effacer.
        def ia(*appels):
            t = "".join(json.dumps({"jsonrpc": "2.0", "id": i, "method": "tools/call", "params": {"name": n, "arguments": a}}) + "\n" for i, (n, a) in enumerate(appels))
            r = subprocess.run([prog, "mcp"], input=t, capture_output=True, text=True, env=dict(os.environ, GRENSERVEURS_DOSSIER=f"{D}/pc"))
            return [x["result"] for x in sorted((json.loads(x) for x in r.stdout.splitlines()), key=lambda x: x["id"])]
        for a in (("ranger", {"serveur": "commun", "action": "creer", "chemin": "notes"}), ("ranger", {"serveur": "commun", "action": "renommer", "chemin": "note.txt", "vers": "notes/à lire & garder.txt"}),
                  ("ranger", {"serveur": "commun", "action": "renommer", "chemin": "notes", "vers": "archives 2026"})):
            r = ia(a)[0]
            exige(not r["isError"], f"l'IA : {a[1]['action']} ({r['content'][0]['text']})")
        exige([x["nom"] for x in json.loads(ia(("fichiers", {"serveur": "commun", "chemin": "archives 2026"}))[0]["content"][0]["text"])] == ["à lire & garder.txt"], "le dossier renommé a gardé son fichier")
        exige(not ia(("ranger", {"serveur": "commun", "action": "effacer", "chemin": "archives 2026"}))[0]["isError"] and pc("commun", "liste").count("\n") == 1, "effacer un dossier efface ce qu'il contient, et rien d'autre")

        print(pc("commun", "retirer", "sauvegardes", delai=900))
        e = json.loads(pc("commun", "etat"))
        exige(len(e["serveurs"]) == 2 and e["sante"]["etat"] == "healthy", "le troisième est reparti, après avoir rendu ses morceaux")
        exige(serveurs["sauvegardes"][0].commande("ls /etc/grenos-serveur/garage.toml /var/lib/garage 2>/dev/null | wc -l; systemctl is-active grenos-garage").split() == ["0", "inactive"], "chez lui, tout est nettoyé")
        reprendre("le fichier est toujours entier")
        exige("ajoute d'abord un autre serveur" in pc("commun", "retirer", "fichiers", bon=False), "on ne peut pas descendre sous le nombre de copies")

        pc("commun", "ajouter", ou("sauvegardes"))
        repartis()

        def sortir_un_mort(attendu, avant=None):
            """Le retire pendant qu'il meurt : Garage le croit encore vivant près
            d'une minute, et ne finit jamais seul d'attendre sa réponse."""
            v, ssh, code = serveurs["sauvegardes"]
            if not avant:
                v.p.kill(); v.p.wait()
            r = subprocess.Popen([prog, "commun", "retirer", "sauvegardes"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, env=dict(os.environ, GRENSERVEURS_DOSSIER=f"{D}/pc", LANG="fr_FR.UTF-8", HOME=D))
            garde = threading.Timer(300, r.kill); garde.start()
            lu = ""
            while avant and avant not in lu:
                ligne = r.stdout.readline()
                if not ligne:
                    sys.exit(f"ÉCHEC : le retrait s'est arrêté avant la panne\n{lu}")
                lu += ligne
            if avant:
                v.p.kill(); v.p.wait()
            dit("--- « sauvegardes » est débranché d'un coup")
            reprendre("un serveur mort : le fichier est toujours là, en entier")
            lu += r.stdout.read()
            garde.cancel()
            print(lu)
            exige(r.wait() == 0 and attendu in lu, "il est retiré, sans attendre sa réponse")
            for _ in range(60):
                if (m := re.findall(r"(\d+) / 23", pc("commun", "ou", "film été.bin"))) == ["23", "23"]:
                    break
                time.sleep(3)
            exige(m == ["23", "23"], "les copies manquantes sont refaites, sans lui")

        sortir_un_mort("il ne répond pas : les autres refont ses copies")
        serveurs["sauvegardes"] = allumer("sauvegardes", *serveurs["sauvegardes"][1:])
        entrer("sauvegardes")
        for _ in range(30):
            if not (r := pc("commun", "ajouter", ou("sauvegardes"), bon=False)).count("en fait déjà partie"):
                break
            time.sleep(3)
        e = json.loads(pc("commun", "etat"))
        exige(e["sante"]["etat"] == "healthy" and len(e["serveurs"]) == 3, "il se rallume, et peut revenir")
        repartis()
        sortir_un_mort("il s'est éteint : les autres refont ses copies", avant="il rend ses fichiers aux autres")
        reprendre("après tout ça, le fichier est toujours entier")
        pc("commun", "envoyer", COMMUN[0])
        exige(os.path.basename(COMMUN[0]) in pc("commun", "liste"), "et on peut de nouveau écrire")
        pc("commun", "defaire", "--oui")
        exige("Pas encore" in pc("commun", "etat"), "défait : plus de stockage commun")
        print(f"\nTOUT EST BON en {time.time() - debut:.0f} s")
    except SystemExit as e:
        print(e, flush=True)
        for nom, (v, *_) in serveurs.items():
            if v.p.poll() is None:
                print(f"--- {nom}\n", v.commande("journalctl -b --no-pager -u grenos-garage -o cat | tail -12; free -m | sed -n 2p", 20))
        raise
    finally:
        for v, *_ in serveurs.values():
            v.p.kill()


def mots_de_passe():
    """sudo, et un mot de passe demandé dans un vrai terminal, comme la page
    « Commandes » le fait."""
    exige("root\n" in pc("lancer", "essai", "--", "sudo id -un; useradd -m lea; usermod -aG sudo lea; echo 'lea:le-bon-mot' | chpasswd"), "« sudo » existe, et ne demande rien à l'administrateur")
    p = subprocess.Popen(["ssh", "-T", "-F", "/dev/null", "-i", f"{D}/pc/cle", "-p", str(SSH), "-o", "IdentitiesOnly=yes", "-o", "StrictHostKeyChecking=no", "-o", "UserKnownHostsFile=/dev/null", "-o", "LogLevel=ERROR", "root@127.0.0.1", "grenserveur api"], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    garde = threading.Timer(60, p.kill); garde.start()
    dire = lambda **v: (p.stdin.write(json.dumps(v).encode() + b"\n"), p.stdin.flush())
    tout = ""

    def lire(fini):
        nonlocal tout
        while True:
            l = p.stdout.readline()
            if not l:
                sys.exit(f"ÉCHEC : le serveur a raccroché après {tout!r}")
            v = json.loads(l)
            tout += v.get("sortie", "")
            if fini(v):
                return v
            if "fin" in v:
                sys.exit(f"ÉCHEC : la commande s'est arrêtée trop tôt : {tout!r}")

    # Pas « su -c » : il ouvre une autre session, sans terminal.
    dire(id=1, op="commande", terminal=True, colonnes=120, texte="setpriv --reuid=lea --regid=lea --init-groups sudo id -un")
    lire(lambda v: v.get("secret") is True)
    dire(op="entree", cible=1, texte="un-mauvais-mot\n")
    lire(lambda v: "[sudo]" in tout.split("ry again", 1)[-1] and "ry again" in tout)
    time.sleep(0.5)
    dire(op="entree", cible=1, texte="le-bon-mot\n")
    fin = lire(lambda v: "fin" in v)
    garde.cancel(); p.stdin.close(); p.wait()
    print(tout)
    exige(fin["fin"] == 0 and tout.rstrip().endswith("root"), "un mot de passe demandé par sudo se tape depuis le PC")
    exige("mot\n" not in tout and "le-bon-mot" not in tout, "et il ne s'affiche jamais")


def devenir_serveur():
    pc("envoyer", "essai", APPLICATION)
    m.commande(f"mv '/srv/stockage/{os.path.basename(APPLICATION)}' /root/app.deb; apt-get update -qq; DEBIAN_FRONTEND=noninteractive apt-get install -y -qq ufw >/dev/null 2>&1; dpkg -P grenos-serveur >/dev/null 2>&1; rm -rf /srv/stockage; ufw --force enable; passwd -l root", 180)
    # Sans WebKit : ici on n'essaie pas la fenêtre, mais ce qu'elle lance.
    m.commande("dpkg -i --force-depends /root/app.deb", 60)
    exige("disabled" in m.commande("systemctl is-enabled grenos-ssh.socket") and not salue(HOTE), "installer l'application n'ouvre rien")
    # Par la fenêtre : pkexec garde le « umask » du bureau (essai du 23 décembre,
    # le serveur refusait toutes les clés).
    m.taper("(umask 002; grenserveur hote relier)\n")
    code = m.attendre(r'"code":"([0-9A-Z]{4}-[0-9A-Z]{4})"', 30).group(1)
    print(pc("ajouter", code, f"127.0.0.1:{CODE}", "--port", str(HOTE)))
    m.attendre('"relie":', 10)
    # Il finit d'explorer les réseaux avant de rendre la main.
    m.attendre("# ", 30)
    exige("root\n" in pc("lancer", "essai-2", "--", "whoami"), "un PC ordinaire est devenu un serveur, root verrouillé et pare-feu allumé")
    exige(m.commande("stat -c %a /etc/grenos-serveur") == "755", "le dossier des clés n'est ouvert à personne d'autre")
    m.commande("chmod 775 /etc/grenos-serveur; dpkg -i --force-depends /root/app.deb", 60)
    exige("root\n" in pc("lancer", "essai-2", "--", "whoami"), "la mise à jour répare un PC relié par une version d'avant")
    regles = m.commande("ufw status")
    exige("47822" in regles and "192.168.0.0/16" in regles and "47812" not in regles and "Anywhere" not in regles, "le pare-feu ne laisse entrer que le réseau local")
    m.commande("grenserveur hote desactiver")
    exige(not salue(HOTE) and "47822" not in m.commande("ufw status"), "il ne l'est plus : tout est refermé")


m = None
try:
    subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", f"{D}/disque.qcow2", "8G"], check=True)
    if UEFI:
        shutil.copy("/usr/share/OVMF/OVMF_VARS_4M.fd", f"{D}/vars.fd")

    if CLE:
        faire_la_cle()
    m = Machine(1024, cd=True)
    m.attendre("serial port", 60)
    m.taper("s")
    m.attendre(r"Langue / Language", 90)
    dit("l'installateur est là" + (" (clé USB)" if CLE else " (UEFI)" if UEFI else " (BIOS)"))
    m.attendre(r"\[1\] "); m.taper("1\n")
    m.attendre(r"\[serveur\] "); m.taper("Mauvais Nom\n")
    m.attendre(r"\[serveur\] "); m.taper("essai\n")
    m.attendre("Mot de passe : "); m.taper(MDP + "\n")
    m.attendre("Encore une fois : "); m.taper(MDP + "\n")
    m.attendre(r"\[1\] "); m.taper("1\n")
    m.attendre("EFFACER : "); m.taper("EFFACER\n")
    m.attendre("est installé", 180)
    dit("installé")
    exige("/dev/sda" not in m.tout, "la clé d'installation n'est pas proposée comme disque à effacer")
    m.p.terminate(); m.p.wait()
    if os.environ.get("ESSAI_DISQUE"):
        shutil.copy(f"{D}/disque.qcow2", os.environ["ESSAI_DISQUE"])

    if COMMUN:
        stockage_commun()
        sys.exit(0)

    # 256 Mo : le plus petit serveur qu'on loue.
    m = Machine(256)
    m.attendre("essai login: ", 60)
    dit("démarré, avec 256 Mo de mémoire")
    m.taper("root\n"); m.attendre("(?i)password: "); m.taper(MDP + "\n")
    m.attendre(r"# ", 20)
    m.commande("stty cols 200; export TERM=dumb NO_COLOR=1")
    exige("grenOS Serveur" in m.commande("gren info"), "gren info")
    exige(m.commande("stat -c '%U %a' / /etc /root") == "root 755\nroot 755\nroot 700", "les dossiers du système sont à root")
    for _ in range(40):
        if m.commande("systemctl show -P ActiveState -P ExecMainExitTimestampMonotonic grenos-heure.service | tr '\\n' ' '").startswith("inactive") and "0" != m.commande("systemctl show -P ExecMainExitTimestampMonotonic grenos-heure.service"):
            break
        time.sleep(1)
    time.sleep(3)
    print(m.commande("date; journalctl -b --no-pager -o cat -u grenos-heure.service | tail -4"))
    memoire = m.commande("free -k")
    utilise = int(re.search(r"Mem:\s+\d+\s+(\d+)", memoire).group(1)) // 1024
    print(memoire, m.commande("for p in /proc/[0-9]*; do awk -v n=\"$(tr '\\\\0' ' ' < $p/cmdline)\" '/^Pss:/{if (n) print $2, n}' $p/smaps_rollup; done 2>/dev/null | sort -rn; grep -E 'AnonPages|Slab|SUnreclaim|KernelStack|PageTables|Percpu|Shmem:|Mapped' /proc/meminfo"), m.commande("df -h / | tail -1; systemctl --failed --no-legend; systemd-analyze | head -1"), sep="\n")
    exige(utilise < 95, f"{utilise} Mo de mémoire au repos (moins de 95)")
    exige("dropbear" not in m.commande("ps -eo comm"), "aucun serveur SSH ne tourne quand personne n'est là")
    exige(m.commande("systemctl --failed --no-legend").strip() == "", "aucun service en panne")

    m.taper("gren relier\n")
    code = m.attendre(r"Code\S*\s+\S*?([0-9A-Z]{4}-[0-9A-Z]{4})", 20).group(1)
    exige("Ce n'est pas le code" in pc("ajouter", "0000-0000", f"127.0.0.1:{CODE}", bon=False), "un mauvais code est refusé")
    print(pc("ajouter", code, f"127.0.0.1:{CODE}", "--port", str(SSH)))
    m.attendre("C'est relié", 10)
    dit("relié par son code")

    exige("root\n" in pc("lancer", "essai", "--", "whoami"), "une commande lancée depuis le PC")
    with open(f"{D}/photo é.bin", "wb") as f:
        f.write(os.urandom(3_000_000))
    pc("envoyer", "essai", f"{D}/photo é.bin")
    os.makedirs(f"{D}/retour")
    r = subprocess.run([prog, "prendre", "essai", "photo é.bin"], cwd=f"{D}/retour", env=dict(os.environ, GRENSERVEURS_DOSSIER=f"{D}/pc"), capture_output=True, text=True)
    exige(r.returncode == 0 and open(f"{D}/retour/photo é.bin", "rb").read() == open(f"{D}/photo é.bin", "rb").read(), "un fichier stocké revient identique")
    a = json.loads(pc("activite", "json"))
    s = next(iter(a["serveurs"].values()))
    exige([x["op"] for x in a["recentes"]] == ["prendre", "envoyer", "commande", "etat"] and a["requetes"] == a["aujourdhui"] == 4 and a["ratees"] == 0, "l'aperçu compte chaque requête, une seule fois")
    exige(s["requetes"] == 4 and s["allume"] > 0 and 0 < s["disque"][0] < s["disque"][1], "il connaît la place du serveur et son temps allumé")
    ssh = ["ssh", "-F", "/dev/null", "-p", str(SSH), "-o", "StrictHostKeyChecking=no", "-o", "UserKnownHostsFile=/dev/null", "-o", "LogLevel=ERROR", "-o", "IdentityFile=/dev/null", "-o", "NumberOfPasswordPrompts=0", "root@127.0.0.1", "true"]
    r = subprocess.run(ssh, capture_output=True, text=True, timeout=30)
    exige(r.returncode != 0 and "publickey" in r.stderr and "password" not in r.stderr, "sans clé : refusé, et aucun mot de passe proposé")
    if not RAPIDE:
        mots_de_passe()
        print(pc("lancer", "essai", "--", "grenget installer ncdu && grenget liste && grenget enlever ncdu", delai=240)[-700:])
        dit("ok : grenget installe et enlève")
    time.sleep(3)
    exige("dropbear" not in m.commande("ps -eo comm"), "le PC parti, plus aucun serveur SSH")
    m.commande("grenserveur oublier")
    exige("ne reconnaît plus" in pc("etat", bon=False), "oublié par le serveur : le PC n'entre plus")
    if APPLICATION:
        m.taper("gren relier\n")
        code = m.attendre(r"Code\S*\s+\S*?([0-9A-Z]{4}-[0-9A-Z]{4})", 20).group(1)
        pc("ajouter", code, f"127.0.0.1:{CODE}", "--port", str(SSH))
        m.attendre("C'est relié", 10)
        devenir_serveur()

    if APPLICATION:
        # Plus de grenos-bouton : c'était devenu un PC ordinaire.
        m.taper("systemctl poweroff\n")
        m.finie(20)
    else:
        m.bouton()
        m.finie(20)
        dit("ok : par son bouton d'arrêt")
    print(f"\nTOUT EST BON en {time.time() - debut:.0f} s ({utilise} Mo au repos)")
finally:
    if m and m.p.poll() is None:
        m.p.kill()
    shutil.rmtree(D, ignore_errors=True)
