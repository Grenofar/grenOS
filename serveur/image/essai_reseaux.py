#!/usr/bin/env python3
"""Deux PC de la même maison, mais pas du même réseau : est-ce qu'ils se relient ?

    sudo unshare -mpf --mount-proc python3 serveur/image/essai_reseaux.py <image docker.tar.gz> <grenserveur>

Une maison entière en réseaux virtuels : Internet, la box, et deux mesh qui ont
chacun leur réseau. Les mesh utilisent LA MÊME plage d'adresses, comme deux
appareils de la même marque. Les routeurs sont de vrais routeurs Linux (NAT par
nftables, UPnP par miniupnpd) ; les serveurs, l'image Docker de grenOS Serveur.

    Internet ── box 192.168.1.254 ─┬─ bureau 192.168.1.30, nas 192.168.1.40
                                   ├─ mesh A (192.168.1.50) ── 192.168.68.0/24
                                   └─ mesh B (192.168.1.60) ── 192.168.68.0/24

Demande root, iproute2, nftables, miniupnpd-nftables et le client OpenSSH.
"""
import json
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import time

IMAGE, PROG = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
MINIUPNPD = os.environ.get("MINIUPNPD") or shutil.which("miniupnpd", path=os.environ["PATH"] + ":/usr/sbin:/sbin")
T = tempfile.mkdtemp(prefix="essai-reseaux-", dir=os.environ.get("ESSAI_DOSSIER"))
os.chmod(T, 0o755)
debut, procs = time.time(), []


def sh(c, **k):
    r = subprocess.run(c, shell=True, capture_output=True, text=True, **k)
    if r.returncode:
        sys.exit(f"ÉCHEC : {c}\n{r.stdout}{r.stderr}")
    return r.stdout


def dit(t):
    print(f"[{time.time() - debut:4.0f} s] {t}", flush=True)


def exige(vrai, quoi):
    if not vrai:
        sys.exit(f"ÉCHEC : {quoi}")
    dit("ok : " + quoi)


def pc(nom, adresse, porte, pont):
    """Une machine : son espace réseau, une carte dans le pont de son routeur."""
    routeur, br = pont
    sh(f"ip netns add {nom}; ip link add e{nom} netns {nom} type veth peer name v{nom} netns {routeur}; "
       f"ip -n {routeur} link set v{nom} master {br} up; ip -n {nom} link set lo up; ip -n {nom} link set e{nom} name eth0; ip -n {nom} link set eth0 up; ip -n {nom} addr add {adresse}/24 dev eth0; ip -n {nom} route add default via {porte}")


def routeur(nom, dehors, dedans):
    """NAT de eth0 vers br0, et UPnP du côté de br0."""
    sh(f"ip -n {nom} link add br0 type bridge; ip -n {nom} addr add {dedans}/24 dev br0; ip -n {nom} link set br0 up; ip netns exec {nom} sysctl -qw net.ipv4.ip_forward=1")
    # Les chaînes « miniupnpd » sont celles qu'il remplit.
    regles = """table inet filter {
      chain forward { type filter hook forward priority 0; policy drop;
        iifname "br0" accept
        ct state established,related accept
        jump miniupnpd
      }
      chain miniupnpd { }
      chain prerouting { type nat hook prerouting priority -100;
        jump prerouting_miniupnpd
      }
      chain prerouting_miniupnpd { }
      chain postrouting { type nat hook postrouting priority 100;
        jump postrouting_miniupnpd
        oifname "eth0" masquerade
      }
      chain postrouting_miniupnpd { }
    }"""
    subprocess.run(["ip", "netns", "exec", nom, "nft", "-f", "-"], input=regles, text=True, check=True)
    with open(f"{T}/{nom}.conf", "w") as f:
        # Un mesh a une adresse privée côté box : miniupnpd refuserait, comme il
        # le doit, si on ne lui disait pas que c'est voulu.
        f.write(f"ext_ifname=eth0\nlistening_ip=br0\nenable_natpmp=no\nenable_upnp=yes\nsecure_mode=yes\nuuid=00000000-0000-0000-0000-{abs(hash(nom)) % 10**12:012d}\n"
                f"ext_allow_private_ipv4=yes\nupnp_table_name=filter\nupnp_nat_table_name=filter\nallow 1024-65535 0.0.0.0/0 1024-65535\nallow 1024-65535 0.0.0.0/0 22\ndeny 0-65535 0.0.0.0/0 0-65535\n")
    procs.append(subprocess.Popen(["ip", "netns", "exec", nom, MINIUPNPD, "-d", "-f", f"{T}/{nom}.conf", "-P", f"{T}/{nom}.pid"], stdout=open(f"{T}/{nom}.log", "w"), stderr=subprocess.STDOUT))


class Serveur:
    """Un grenOS Serveur (l'image Docker) dans l'un de ces réseaux."""

    def __init__(self, nom):
        self.nom, self.d = nom, f"{T}/{nom}"
        subprocess.run(["cp", "-a", f"{T}/racine", self.d], check=True)
        sh(f"mkdir -p {self.d}/dev {self.d}/proc; mount --rbind /dev {self.d}/dev; mount -t proc proc {self.d}/proc")
        self.p = subprocess.Popen(["ip", "netns", "exec", nom, "unshare", "-u", "sh", "-c", f"hostname {nom}; exec chroot {self.d} /usr/bin/grenserveur conteneur"],
                                  stdout=open(f"{T}/{nom}.log", "w"), stderr=subprocess.STDOUT, env={"PATH": "/usr/sbin:/usr/bin:/sbin:/bin", "LANG": "C.UTF-8", "GRENOS_CONTENEUR": "1"})
        procs.append(self.p)

    def code(self):
        for _ in range(100):
            m = re.search(r"[0-9A-Z]{4}-[0-9A-Z]{4}", open(f"{T}/{self.nom}.log").read())
            if m:
                return m.group(0)
            time.sleep(0.1)
        sys.exit("ÉCHEC : pas de code\n" + open(f"{T}/{self.nom}.log").read())

    def ici(self, *a):
        return subprocess.run(["ip", "netns", "exec", self.nom, "chroot", self.d, "/usr/bin/grenserveur", *a], capture_output=True, text=True, env={"PATH": "/usr/sbin:/usr/bin:/sbin:/bin", "LANG": "fr_FR.UTF-8", "NO_COLOR": "1"}).stdout


def gerer(depuis, *a, bon=True):
    env = dict(os.environ, GRENSERVEURS_DOSSIER=f"{T}/pc-{depuis}", LANG="fr_FR.UTF-8", NO_COLOR="1")
    r = subprocess.run(["ip", "netns", "exec", depuis, PROG, *a], capture_output=True, text=True, env=env, timeout=60)
    if bon and r.returncode:
        logs = "".join(f"--- {x}\n{open(f'{T}/{x}').read()[-900:]}" for x in sorted(os.listdir(T)) if x.endswith(".log"))
        sys.exit(f"ÉCHEC : depuis {depuis}, grenserveur {' '.join(a)}\n{r.stdout}{r.stderr}\n{logs}")
    return r.stdout + r.stderr


class IA:
    """Une IA qui parle MCP à `grenserveur mcp`, comme Claude."""

    def __init__(self, depuis):
        env = dict(os.environ, GRENSERVEURS_DOSSIER=f"{T}/pc-{depuis}", HOME=f"{T}/pc-{depuis}")
        self.p = subprocess.Popen(["ip", "netns", "exec", depuis, PROG, "mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, env=env)
        self.n, self.avance = 0, 0
        r = self.demander("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "essai", "version": "1"}})
        exige(r["serverInfo"]["name"] == "grenserveurs", "l'IA se connecte à GrenServeurs")
        self.p.stdin.write('{"jsonrpc":"2.0","method":"notifications/initialized"}\n')

    def demander(self, methode, params):
        self.n += 1
        self.p.stdin.write(json.dumps({"jsonrpc": "2.0", "id": self.n, "method": methode, "params": params}) + "\n")
        self.p.stdin.flush()
        while True:
            r = json.loads(self.p.stdout.readline())
            if r.get("id") == self.n:
                return r["result"]
            self.avance += r.get("method") == "notifications/progress"

    def outil(self, nom, bon=True, **args):
        r = self.demander("tools/call", {"name": nom, "arguments": args, "_meta": {"progressToken": "p"}})
        t = r["content"][0]["text"]
        if bon == r["isError"]:
            sys.exit(f"ÉCHEC : l'IA, {nom} {args} : {t}")
        return t


def adresse(depuis, nom):
    return next((s["adresse"], s["port"]) for s in json.load(open(f"{T}/pc-{depuis}/serveurs.json")) if s["nom"] == nom)


def passages(routeur_):
    return re.findall(r"dport (\d+).*?dnat[^\n]*?to ([\d.]+):(\d+)", sh(f"ip netns exec {routeur_} nft list ruleset"))


try:
    sh("mount -t tmpfs tmpfs /run; mkdir -p /run/netns")
    # La racine de l'image Docker, avec le programme qu'on essaie.
    os.makedirs(f"{T}/racine")
    with tarfile.open(IMAGE) as t:
        couche = json.load(t.extractfile("manifest.json"))[0]["Layers"][0]
        with tarfile.open(fileobj=t.extractfile(couche), mode="r|") as c:
            c.extractall(f"{T}/racine", filter="fully_trusted")
    shutil.copy(PROG, f"{T}/racine/usr/bin/grenserveur")
    sh(f"chown -R 0:0 {T}/racine/usr/bin/grenserveur; chmod 755 {T}/racine")

    # Internet : un routeur d'opérateur, public, qui est aussi 1.1.1.1.
    sh("ip netns add fai; ip -n fai link add br0 type bridge; ip -n fai addr add 203.0.113.1/24 dev br0; ip -n fai link set br0 up; ip -n fai link set lo up; ip -n fai addr add 1.1.1.1/32 dev lo; ip netns exec fai sysctl -qw net.ipv4.ip_forward=1")
    sh("ip -n fai link add loin type dummy; ip -n fai link set loin up; ip -n fai addr add 198.51.100.1/24 dev loin; ip -n fai addr del 1.1.1.1/32 dev lo; ip -n fai route add 1.1.1.0/24 dev loin")
    pc("box", "203.0.113.9", "203.0.113.1", ("fai", "br0"))
    routeur("box", "203.0.113.9", "192.168.1.254")
    for m, a in (("mesha", 50), ("meshb", 60)):
        pc(m, f"192.168.1.{a}", "192.168.1.254", ("box", "br0"))
        routeur(m, f"192.168.1.{a}", "192.168.68.1")
    pc("bureau", "192.168.1.30", "192.168.1.254", ("box", "br0"))
    pc("nas", "192.168.1.40", "192.168.1.254", ("box", "br0"))
    pc("studio", "192.168.68.20", "192.168.68.1", ("mesha", "br0"))
    pc("cave", "192.168.68.21", "192.168.68.1", ("mesha", "br0"))
    pc("portable", "192.168.68.30", "192.168.68.1", ("mesha", "br0"))
    pc("salon", "192.168.68.20", "192.168.68.1", ("meshb", "br0"))
    time.sleep(2)
    dit("la maison est prête : une box, deux mesh, et des PC dans chacun")
    vu = gerer("salon", "reseaux")
    exige("Au-dessus     192.168.1.254" in vu and "un passage peut s'ouvrir" in vu, "un PC dans un mesh se sait derrière la box")
    exige("directement derrière la box" in gerer("bureau", "reseaux"), "un PC de la box se sait directement derrière elle")

    nas = Serveur("nas")
    print(gerer("salon", "ajouter", nas.code()))
    exige(adresse("salon", "nas") == ("192.168.1.40", 22), "mesh → box : trouvé sans donner d'adresse, et relié")
    exige(not passages("box"), "le serveur de la box n'a RIEN ouvert vers Internet")

    studio = Serveur("studio")
    code = studio.code()
    time.sleep(3)
    exige({p[1] for p in passages("mesha")} == {"192.168.68.20"} and len(passages("mesha")) == 2, "le serveur du mesh a demandé ses deux passages au mesh")
    print(gerer("bureau", "ajouter", code))
    exige(adresse("bureau", "studio") == ("192.168.1.50", 47822), "box → mesh : relié par le passage du mesh")
    time.sleep(1)
    exige([p[0] for p in passages("mesha")] == ["47822"], "le passage du code s'est refermé, celui du serveur reste")
    exige("root" in gerer("bureau", "lancer", "studio", "--", "whoami"), "une commande par ce passage")

    # Un autre serveur dans le même mesh, relié depuis l'AUTRE mesh, où une
    # machine a la même adresse que « studio ».
    cave = Serveur("cave")
    code = cave.code()
    time.sleep(3)
    print(gerer("salon", "ajouter", code))
    exige(adresse("salon", "cave") == ("192.168.1.50", 47823), "mesh → autre mesh : relié, avec son propre port")
    exige("root" in gerer("salon", "lancer", "cave", "--", "whoami"), "une commande d'un mesh à l'autre")

    # Une IA commande les serveurs, depuis le PC du bureau.
    ia = IA("bureau")
    outils = ia.demander("tools/list", {})["tools"]
    exige(len(outils) >= 15 and "studio" in ia.outil("serveurs") and '"en_ligne": true' in ia.outil("serveurs"), f"elle voit les serveurs, avec {len(outils)} outils")
    r = ia.outil("commande", serveur="studio", commande="cd /etc; for i in 1 2 3; do echo ligne $i; sleep 0.7; done; false")
    exige("ligne 3" in r and "[code 1, dans /etc]" in r and ia.avance > 0, "elle lance une commande, suit son avancée, et sait qu'elle a échoué")
    exige("arrêtée après 1 s" in ia.outil("commande", serveur="tous", commande="sleep 30", delai=1), "une commande sans fin s'arrête au délai")
    with open(f"{T}/note.txt", "w") as f:
        f.write("écrit par l'IA")
    ia.outil("envoyer", serveur="studio", fichier=f"{T}/note.txt", chemin="note été.txt")
    exige("note été.txt" in ia.outil("fichiers", serveur="studio"), "elle range un fichier")
    copie = ia.outil("prendre", serveur="studio", chemin="note été.txt", dossier=f"{T}/retour").split(" : ", 1)[1]
    exige(open(copie).read() == "écrit par l'IA", "et le reprend")
    gerer("bureau", "mcp", "lecture")
    exige("que de regarder" in ia.outil("commande", bon=False, serveur="studio", commande="id") and "studio" in ia.outil("serveurs"), "« regarder seulement » : elle voit, mais n'agit plus")
    gerer("bureau", "mcp", "rien")
    exige("coupé" in ia.outil("serveurs", bon=False), "« couper » : elle ne voit plus rien, sans la relancer")
    gerer("bureau", "mcp", "tout")
    carnet = [json.loads(x) for x in open(f"{T}/pc-bureau/ia.journal")]
    exige(any(x["outil"] == "commande" and "sleep 30" in x["quoi"] for x in carnet), "tout ce qu'elle a fait est noté")
    ia.p.stdin.close()
    exige(ia.p.wait(10) == 0, "l'IA partie, plus rien ne tourne")

    # Le PC portable passe d'un réseau à l'autre : même liste, autre chemin.
    shutil.copytree(f"{T}/pc-bureau", f"{T}/pc-portable")
    gerer("bureau", "etat")
    shutil.copy(f"{T}/pc-bureau/serveurs.json", f"{T}/pc-portable/serveurs.json")
    print(gerer("portable", "etat"))
    exige(adresse("portable", "studio") == ("192.168.68.20", 22), "rentré dans le mesh, le PC prend le chemin direct tout seul")

    # Le mesh redémarre et oublie ses passages.
    sh("; ".join(f"ip netns exec mesha nft flush chain inet filter {c}miniupnpd" for c in ("", "prerouting_", "postrouting_")))
    exige("Éteint" in gerer("bureau", "etat", "studio", bon=False), "le mesh a oublié : plus de chemin")
    studio.ici("passages")
    exige("root" in gerer("bureau", "lancer", "studio", "--", "whoami"), "après une coupure du mesh, le passage est rouvert")
    exige(not passages("box"), "toujours rien d'ouvert vers Internet")
    print(f"\nTOUT EST BON en {time.time() - debut:.0f} s")
finally:
    for p in procs:
        p.kill()
    if not os.environ.get("ESSAI_GARDER"):
        subprocess.run(f"umount -l {T}/*/dev {T}/*/proc 2>/dev/null; rm -rf --one-file-system {T}", shell=True)
