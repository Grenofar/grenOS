#!/usr/bin/env python3
"""L'ISO de grenOS Serveur, pour de vrai : installée dans une machine
virtuelle, démarrée, reliée par son code, commandée, éteinte par son bouton.

    python3 serveur/image/essai.py <image.iso> <grenserveur> [--uefi] [--cle] [--rapide] [--application <grenserveurs.deb>]

--cle : démarrer (en UEFI) sur une clé USB FAT32 où les fichiers de l'ISO ont été
copiés, ce que fait le créateur de clé (createur/), au lieu de l'ISO elle-même.
--rapide : installer, démarrer, relier ; sans l'installation d'une application.
--application : la machine devient ensuite un PC ordinaire (pare-feu fermé,
compte root verrouillé, comme sur grenOS) qui installe le .deb de GrenPlace et
choisit d'être un serveur.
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


class Machine:
    def __init__(self, memoire, cd=False):
        serie, self.qmp = f"{D}/serie", f"{D}/qmp"
        for f in (serie, self.qmp):
            if os.path.exists(f):
                os.unlink(f)
        a = ["qemu-system-x86_64", "-machine", "q35", "-m", str(memoire), "-smp", "2", "-display", "none", "-no-user-config",
             "-drive", f"file={D}/disque.qcow2,if=virtio,format=qcow2,cache=unsafe",
             "-netdev", f"user,id=n,hostfwd=tcp:127.0.0.1:{SSH}-:22,hostfwd=tcp:127.0.0.1:{CODE}-:47812,hostfwd=tcp:127.0.0.1:{HOTE}-:47822", "-device", "virtio-net-pci,netdev=n",
             "-chardev", f"socket,id=s,path={serie},server=on,wait=off", "-serial", "chardev:s", "-qmp", f"unix:{self.qmp},server=on,wait=off"]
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
    ssh = ["ssh", "-F", "/dev/null", "-p", str(SSH), "-o", "StrictHostKeyChecking=no", "-o", "UserKnownHostsFile=/dev/null", "-o", "LogLevel=ERROR", "-o", "IdentityFile=/dev/null", "-o", "NumberOfPasswordPrompts=0", "root@127.0.0.1", "true"]
    r = subprocess.run(ssh, capture_output=True, text=True, timeout=30)
    exige(r.returncode != 0 and "publickey" in r.stderr and "password" not in r.stderr, "sans clé : refusé, et aucun mot de passe proposé")
    if not RAPIDE:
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
