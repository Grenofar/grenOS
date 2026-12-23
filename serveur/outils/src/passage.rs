//! Relier deux PC qui ne sont pas sur le même réseau de la maison.
//!
//! Un mesh ou un routeur derrière la box fait son propre réseau. Ses PC voient
//! la box ; l'inverse, non. Deux gestes suffisent :
//!
//!   - le PC qui GÈRE regarde aussi le réseau au-dessus du sien (celui de la
//!     box) ;
//!   - le SERVEUR demande à son routeur (UPnP) de laisser passer deux ports, le
//!     SSH et, le temps du code, l'appairage. Il devient alors joignable à
//!     l'adresse du routeur, depuis la box et depuis un autre mesh.
//!
//! JAMAIS VERS INTERNET. Le même geste, demandé à la box elle-même, ouvrirait le
//! serveur au monde entier. On ne demande donc rien tant qu'on n'a pas vu que
//! le routeur est lui-même dans un réseau privé (`Interface::derriere`).

use crate::commun::{dossier_serveur, lire};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::time::{Duration, Instant};

/// Les ports qu'on demande au routeur, dans l'ordre : deux serveurs derrière le
/// même mesh ne peuvent pas avoir le même.
const PORTS: std::ops::Range<u16> = 47822..47842;
/// Un passage oublié (PC éteint, application enlevée) se referme tout seul.
const DUREE: u32 = 7200;

pub fn prive(a: Ipv4Addr) -> bool {
    a.is_private()
}

struct Interface {
    #[cfg_attr(windows, allow(dead_code))]
    nom: String,
    adresse: Ipv4Addr,
}

fn interfaces() -> Vec<Interface> {
    #[cfg(windows)]
    {
        // Les cartes de WSL, VirtualBox ou d'un VPN ne mènent à aucun mesh, et
        // chacune prend des secondes à explorer. Sauf si c'est par elle que ce PC
        // sort (un commutateur Hyper-V prend la place de la vraie carte).
        let m = crate::appairage::principale();
        return crate::appairage::interfaces().into_iter()
            .filter(|(n, a, _)| prive(*a) && (Some(*a) == m || !["vethernet", "virtualbox", "vmware", "hyper-v", "tailscale", "wireguard", "zerotier", "vpn", "tap-"].iter().any(|p| n.to_lowercase().contains(p))))
            .map(|(nom, adresse, _)| Interface { nom, adresse }).collect();
    }
    #[cfg(not(windows))]
    crate::appairage::interfaces().into_iter()
        .filter(|(n, a, _)| prive(*a) && !["docker", "br-", "veth", "virbr", "lxc", "tun", "tap", "wg", "tailscale", "podman"].iter().any(|p| n.starts_with(p)))
        .map(|(nom, adresse, _)| Interface { nom, adresse }).collect()
}

// ---- Que voit-on au-dessus de nous ? ---------------------------------------------

/// Les deux premiers routeurs sur le chemin d'Internet : le nôtre, puis, s'il y
/// en a un, celui au-dessus. Un paquet qui n'a droit qu'à un ou deux pas meurt
/// chez eux, et ils le disent : rien ne sort de la maison.
#[cfg(target_os = "linux")]
fn pas(i: &Interface) -> [Option<Ipv4Addr>; 2] {
    use std::os::fd::AsRawFd;
    let un = |ttl: u32| -> Option<Ipv4Addr> {
        let s = UdpSocket::bind((i.adresse, 0)).ok()?;
        let fd = s.as_raw_fd();
        let oui: libc::c_int = 1;
        // SAFETY: fd vit autant que `s` ; chaque pointeur montre une valeur
        // locale de la taille annoncée.
        unsafe {
            libc::setsockopt(fd, libc::SOL_SOCKET, libc::SO_BINDTODEVICE, i.nom.as_ptr().cast(), i.nom.len() as u32);
            libc::setsockopt(fd, libc::IPPROTO_IP, libc::IP_RECVERR, (&raw const oui).cast(), 4);
        }
        s.set_ttl(ttl).ok()?;
        for _ in 0..2 {
            s.send_to(b"grenOS", (Ipv4Addr::new(1, 1, 1, 1), 33434)).ok()?;
            let fin = Instant::now() + Duration::from_millis(500);
            while Instant::now() < fin {
                if let Some(a) = erreur_recue(fd) {
                    return Some(a);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        None
    };
    std::thread::scope(|t| {
        let (a, b) = (t.spawn(|| un(1)), t.spawn(|| un(2)));
        [a.join().ok().flatten(), b.join().ok().flatten()]
    })
}

/// Qui a jeté notre paquet ? (la file d'erreurs de Linux, celle de `tracepath`)
#[cfg(target_os = "linux")]
fn erreur_recue(fd: i32) -> Option<Ipv4Addr> {
    let mut donnees = [0u8; 64];
    let mut controle = [0u64; 64];
    // SAFETY: msghdr mis à zéro puis rempli avec nos deux tampons et leur taille
    // exacte ; les en-têtes de contrôle sont parcourus par les macros de libc,
    // qui s'arrêtent à msg_controllen. sockaddr_in suit sock_extended_err.
    unsafe {
        let mut iov = libc::iovec { iov_base: donnees.as_mut_ptr().cast(), iov_len: donnees.len() };
        let mut m: libc::msghdr = std::mem::zeroed();
        m.msg_iov = &raw mut iov;
        m.msg_iovlen = 1;
        m.msg_control = controle.as_mut_ptr().cast();
        m.msg_controllen = std::mem::size_of_val(&controle) as _;
        if libc::recvmsg(fd, &raw mut m, libc::MSG_ERRQUEUE | libc::MSG_DONTWAIT) < 0 {
            return None;
        }
        let mut c = libc::CMSG_FIRSTHDR(&raw const m);
        while !c.is_null() {
            let place = std::mem::size_of::<libc::sock_extended_err>() + std::mem::size_of::<libc::sockaddr_in>();
            if (*c).cmsg_level == libc::IPPROTO_IP && (*c).cmsg_type == libc::IP_RECVERR && (*c).cmsg_len as usize >= libc::CMSG_LEN(place as u32) as usize {
                let e = libc::CMSG_DATA(c).cast::<libc::sock_extended_err>();
                let qui = std::ptr::read_unaligned(e.add(1).cast::<libc::sockaddr_in>());
                if std::ptr::read_unaligned(e).ee_origin == libc::SO_EE_ORIGIN_ICMP && qui.sin_family as i32 == libc::AF_INET {
                    return Some(Ipv4Addr::from(u32::from_be(qui.sin_addr.s_addr)));
                }
            }
            c = libc::CMSG_NXTHDR(&raw const m, c);
        }
    }
    None
}

#[cfg(windows)]
fn pas(i: &Interface) -> [Option<Ipv4Addr>; 2] {
    let t = crate::commun::sortie("tracert", &["-d", "-h", "2", "-w", "500", "-S", &i.adresse.to_string(), "-4", "1.1.1.1"]).1;
    lire_tracert(&t)
}

/// « 1  <1 ms  <1 ms  <1 ms  192.168.68.1 », dans toutes les langues de Windows.
#[cfg_attr(not(windows), allow(dead_code))]
fn lire_tracert(t: &str) -> [Option<Ipv4Addr>; 2] {
    let un = |n: &str| t.lines().map(|l| l.split_whitespace().collect::<Vec<_>>()).find(|m| m.first() == Some(&n)).and_then(|m| m.last()?.parse().ok());
    [un("1"), un("2")]
}

/// Un réseau d'adresse privée au-dessus du nôtre : il y a un routeur entre nous
/// et la box.
fn au_dessus(i: &Interface, pas: [Option<Ipv4Addr>; 2]) -> Option<Ipv4Addr> {
    pas[1].filter(|a| prive(*a) && !meme24(*a, i.adresse) && Some(*a) != pas[0])
}

fn meme24(a: Ipv4Addr, b: Ipv4Addr) -> bool {
    a.octets()[..3] == b.octets()[..3]
}

/// Une adresse de chaque réseau de la maison qui n'est pas le nôtre : celui de
/// la box, vu depuis un mesh.
pub fn amonts() -> Vec<Ipv4Addr> {
    let toutes = interfaces();
    let mut v: Vec<Ipv4Addr> = std::thread::scope(|t| {
        let fils: Vec<_> = toutes.iter().map(|i| t.spawn(move || {
            let p = pas(i);
            au_dessus(i, p).or_else(|| routeur(i, p[0]).and_then(|r| r.externe()).filter(|a| prive(*a)))
        })).collect();
        fils.into_iter().filter_map(|f| f.join().ok().flatten()).collect()
    });
    v.retain(|a| !toutes.iter().any(|i| meme24(*a, i.adresse)));
    v.sort();
    v.dedup_by(|a, b| meme24(*a, *b));
    v
}

// ---- Parler au routeur (UPnP IGD) --------------------------------------------------

struct Routeur {
    a: SocketAddr,
    chemin: String,
    service: String,
    nous: Ipv4Addr,
}

/// Une question HTTP à un appareil du réseau. On ne le croit pas sur parole :
/// taille et durée bornées, jamais de redirection.
fn http(a: SocketAddr, tete: &str, corps: &str) -> Option<(u16, String)> {
    let mut f = TcpStream::connect_timeout(&a, Duration::from_millis(1500)).ok()?;
    f.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    f.set_write_timeout(Some(Duration::from_secs(3))).ok()?;
    f.write_all(format!("{tete}Host: {a}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{corps}", corps.len()).as_bytes()).ok()?;
    let mut o = Vec::new();
    // Certains routeurs gardent la ligne ouverte : ce qu'on a lu suffit.
    let _ = f.take(256 * 1024).read_to_end(&mut o);
    let t = String::from_utf8_lossy(&o).into_owned();
    let code = t.split(' ').nth(1)?.parse().ok()?;
    Some((code, t.split_once("\r\n\r\n").map(|x| x.1.to_string()).unwrap_or_default()))
}

fn balise<'a>(t: &'a str, nom: &str) -> Option<&'a str> {
    let r = t.split_once(&format!("<{nom}>"))?.1;
    r.split_once(&format!("</{nom}>")).map(|x| x.0.trim())
}

/// Dans la fiche d'un routeur : le service qui ouvre les ports, et son adresse.
fn service(fiche: &str) -> Option<(String, String)> {
    fiche.split("<service>").skip(1).find_map(|s| {
        let genre = balise(s, "serviceType")?;
        let bon = ["WANIPConnection:", "WANPPPConnection:"].iter().any(|g| genre.contains(g)) && !genre.contains(['"', '<', '\r', '\n']);
        let url = balise(s, "controlURL")?;
        // « http://routeur:port/chemin » ou « /chemin » : on ne garde que le
        // chemin, le routeur reste celui à qui on parlait.
        let url = url.split_once("://").map(|(_, r)| r.split_once('/').map(|x| x.1).unwrap_or("")).unwrap_or(url).trim_start_matches('/');
        (bon && !url.contains([' ', '\r', '\n'])).then(|| (genre.to_string(), format!("/{url}")))
    })
}

/// Le routeur de cette interface, s'il parle UPnP. `porte` : son adresse.
fn routeur(i: &Interface, porte: Option<Ipv4Addr>) -> Option<Routeur> {
    let porte = porte?;
    let s = UdpSocket::bind((i.adresse, 0)).ok()?;
    s.set_read_timeout(Some(Duration::from_millis(300))).ok()?;
    let fin = Instant::now() + Duration::from_millis(2500);
    let mut relance = Instant::now();
    let mut o = [0u8; 2048];
    while Instant::now() < fin {
        if Instant::now() >= relance {
            relance = Instant::now() + Duration::from_millis(900);
            for (genre, vers) in [("WANIPConnection:1", porte), ("InternetGatewayDevice:1", porte), ("InternetGatewayDevice:1", Ipv4Addr::new(239, 255, 255, 250))] {
                let quoi = if genre.starts_with('W') { "service" } else { "device" };
                let _ = s.send_to(format!("M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 1\r\nST: urn:schemas-upnp-org:{quoi}:{genre}\r\n\r\n").as_bytes(), (vers, 1900));
            }
        }
        let Ok((n, de)) = s.recv_from(&mut o) else { continue };
        // Seulement NOTRE routeur, et une fiche qui est bien chez lui.
        if de.ip() != IpAddr::V4(porte) {
            continue;
        }
        let t = String::from_utf8_lossy(&o[..n]).into_owned();
        let Some(url) = t.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.trim().eq_ignore_ascii_case("location")).map(|x| x.1.trim().to_string())) else { continue };
        let Some((hote, chemin)) = url.strip_prefix("http://").map(|r| r.split_once('/').unwrap_or((r, ""))) else { continue };
        let hote = if hote.contains(':') { hote.to_string() } else { format!("{hote}:80") };
        let Ok(a) = hote.parse::<SocketAddr>() else { continue };
        if a.ip() != IpAddr::V4(porte) || chemin.contains([' ', '\r', '\n']) {
            continue;
        }
        if let Some((genre, controle)) = http(a, &format!("GET /{chemin} HTTP/1.1\r\n"), "").and_then(|(_, f)| service(&f)) {
            return Some(Routeur { a, chemin: controle, service: genre, nous: i.adresse });
        }
    }
    None
}

impl Routeur {
    fn demander(&self, action: &str, args: &[(&str, String)]) -> Result<String, String> {
        let args: String = args.iter().map(|(k, v)| format!("<{k}>{v}</{k}>")).collect();
        let s = &self.service;
        let corps = format!("<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body><u:{action} xmlns:u=\"{s}\">{args}</u:{action}></s:Body></s:Envelope>");
        match http(self.a, &format!("POST {} HTTP/1.1\r\nContent-Type: text/xml; charset=\"utf-8\"\r\nSOAPAction: \"{s}#{action}\"\r\n", self.chemin), &corps) {
            Some((200, t)) => Ok(t),
            Some((_, t)) => Err(balise(&t, "errorCode").unwrap_or("refus").into()),
            None => Err("muet".into()),
        }
    }

    fn externe(&self) -> Option<Ipv4Addr> {
        balise(&self.demander("GetExternalIPAddress", &[]).ok()?, "NewExternalIPAddress")?.parse().ok().filter(|a: &Ipv4Addr| !a.is_unspecified())
    }

    fn port(p: u16) -> [(&'static str, String); 3] {
        [("NewRemoteHost", String::new()), ("NewExternalPort", p.to_string()), ("NewProtocol", "TCP".into())]
    }

    /// À qui est ce port ? None : à personne.
    fn a_qui(&self, p: u16) -> Option<(String, String)> {
        let t = self.demander("GetSpecificPortMappingEntry", &Self::port(p)).ok()?;
        Some((balise(&t, "NewInternalClient")?.into(), balise(&t, "NewInternalPort")?.into()))
    }

    fn ouvrir(&self, externe: u16, interne: u16, duree: u32) -> Result<(), String> {
        let mut a = Self::port(externe).to_vec();
        a.extend([("NewInternalPort", interne.to_string()), ("NewInternalClient", self.nous.to_string()), ("NewEnabled", "1".into()),
            ("NewPortMappingDescription", "grenOS Serveur".into()), ("NewLeaseDuration", duree.to_string())]);
        match self.demander("AddPortMapping", &a) {
            // 725 : ce routeur ne connaît que les passages sans fin.
            Err(e) if e == "725" && duree > 0 => self.ouvrir(externe, interne, 0),
            r => r.map(|_| ()),
        }
    }

    fn fermer(&self, externe: u16) {
        let _ = self.demander("DeletePortMapping", &Self::port(externe));
    }

    /// Le premier port libre, ou déjà à nous, ouvert vers `interne`.
    fn trouver(&self, ports: impl Iterator<Item = u16>, interne: u16, duree: u32) -> Option<u16> {
        for p in ports {
            match self.a_qui(p) {
                Some((c, i)) if c != self.nous.to_string() || i != interne.to_string() => continue,
                _ => match self.ouvrir(p, interne, duree) {
                    Ok(()) => return Some(p),
                    // 718 : pris entre-temps, ou par un routeur qui ne le disait pas.
                    Err(e) if e == "718" => continue,
                    Err(_) => return None,
                },
            }
        }
        None
    }
}

/// Les routeurs à qui l'on PEUT demander un passage : ceux qui sont eux-mêmes
/// dans un réseau privé. Une adresse publique vue par le routeur l'emporte sur
/// tout le reste : on ne lui demande rien.
fn routeurs() -> Vec<(Routeur, Option<Ipv4Addr>)> {
    let toutes = interfaces();
    std::thread::scope(|t| {
        let fils: Vec<_> = toutes.iter().map(|i| t.spawn(move || {
            let p = pas(i);
            let r = routeur(i, p[0])?;
            let externe = r.externe();
            derriere(externe, au_dessus(i, p)).then_some((r, externe))
        })).collect();
        fils.into_iter().filter_map(|f| f.join().ok().flatten()).collect()
    })
}

fn derriere(externe: Option<Ipv4Addr>, dessus: Option<Ipv4Addr>) -> bool {
    match externe {
        Some(e) => prive(e),
        // Le routeur ne sait pas dire son adresse (vu sur un mesh TP-Link) :
        // alors c'est le deuxième pas qui le prouve.
        None => dessus.is_some(),
    }
}

// ---- Le serveur --------------------------------------------------------------------

fn fichier() -> std::path::PathBuf {
    dossier_serveur().join("passages.json")
}

/// Les passages ouverts pour le SSH de ce serveur : [[adresse ou "", port], …].
/// Une adresse vide : le routeur n'a pas su la dire ; celle par laquelle on
/// nous a trouvés est la bonne.
pub fn ouverts() -> Vec<(String, u16)> {
    serde_json::from_str(&lire(fichier())).unwrap_or_default()
}

/// Ouvre ou renouvelle les passages, et note où ils mènent. Appelé quand on
/// montre un code, puis de temps en temps par le système : un routeur qui a
/// redémarré les a oubliés.
pub fn renouveler() -> Vec<(String, u16)> {
    noter(&routeurs())
}

fn noter(routeurs: &[(Routeur, Option<Ipv4Addr>)]) -> Vec<(String, u16)> {
    let interne = crate::hote::port_ssh();
    let v: Vec<(String, u16)> = routeurs.iter().filter_map(|(r, e)| {
        let garde = ouverts().into_iter().map(|x| x.1);
        r.trouver(garde.chain(PORTS), interne, DUREE).map(|p| (e.map(|a| a.to_string()).unwrap_or_default(), p))
    }).collect();
    if v != ouverts() {
        let _ = crate::commun::ecrire(fichier(), &json!(v).to_string(), false);
    }
    v
}

/// Plus un serveur : on referme derrière soi.
pub fn refermer() {
    let v = ouverts();
    if v.is_empty() {
        return;
    }
    for (r, _) in routeurs() {
        for (_, p) in &v {
            if r.a_qui(*p).is_some_and(|(c, _)| c == r.nous.to_string()) {
                r.fermer(*p);
            }
        }
    }
    let _ = std::fs::remove_file(fichier());
}

/// Le passage de l'appairage, ouvert seulement tant qu'un code est affiché.
pub struct Appairage(Vec<Routeur>, u16);

impl Appairage {
    /// Ouvre les deux passages, celui du code et celui du SSH. Rend aussi tous
    /// les chemins vers ce serveur.
    pub fn ouvrir(port: u16) -> (Appairage, Value) {
        let r = routeurs();
        noter(&r);
        (Appairage(r.into_iter().map(|x| x.0).filter(|r| r.trouver(std::iter::once(port), port, 900).is_some()).collect(), port), voies())
    }
}

impl Drop for Appairage {
    fn drop(&mut self) {
        self.0.iter().for_each(|r| r.fermer(self.1));
    }
}

/// Tous les chemins vers ce serveur : ses adresses, puis ses passages.
pub fn voies() -> Value {
    let port = crate::hote::port_ssh();
    let mut v: Vec<(String, u16)> = crate::appairage::adresses_locales().iter().map(|(a, _)| (a.to_string(), port)).collect();
    v.extend(ouverts());
    json!(v)
}

/// `grenserveur reseaux` : ce que ce PC voit, en français. Ne change rien.
pub fn decrire() {
    use crate::commun::{c, ligne, t, titre, GRIS};
    for i in interfaces() {
        let p = pas(&i);
        let r = routeur(&i, p[0]);
        let (externe, dessus) = (r.as_ref().and_then(Routeur::externe), au_dessus(&i, p));
        titre(&format!("{} {}", i.adresse, c(GRIS, &i.nom)));
        let dit = |a: Option<Ipv4Addr>| a.map_or("?".to_string(), |a| if prive(a) { a.to_string() } else { t("public (Internet)", "publique (Internet)").into() });
        ligne(t("Router", "Routeur"), &format!("{}{}", dit(p[0]), if r.is_some() { ", UPnP" } else { "" }));
        ligne(t("Above it", "Au-dessus"), &dit(p[1]));
        ligne(t("Its address", "Son adresse"), &dit(externe));
        ligne(t("This PC is", "Ce PC est"), match (externe.is_some() || dessus.is_some(), derriere(externe, dessus), r.is_some()) {
            (_, true, true) => t("behind a mesh or a second router: a passage can be opened", "derrière un mesh ou un deuxième routeur : un passage peut s'ouvrir"),
            (_, true, false) => t("behind a mesh or a second router, which doesn't allow UPnP", "derrière un mesh ou un deuxième routeur, qui n'a pas l'UPnP"),
            (true, ..) => t("directly behind the box: nothing to open", "directement derrière la box : rien à ouvrir"),
            _ => t("probably directly behind the box", "sans doute directement derrière la box"),
        });
    }
    for (a, p) in ouverts() {
        ligne(t("Passage", "Passage"), &format!("{}:{p}", if a.is_empty() { "?" } else { &a }));
    }
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn jamais_vers_internet() {
        let (publique, privee, box_) = ("82.65.1.2".parse().unwrap(), "192.168.1.50".parse().unwrap(), "192.168.1.254".parse().unwrap());
        assert!(!derriere(Some(publique), None));
        assert!(!derriere(Some(publique), Some(box_)), "l'adresse publique l'emporte");
        assert!(!derriere(Some("100.64.3.4".parse().unwrap()), None), "le réseau de l'opérateur n'est pas la maison");
        assert!(derriere(Some(privee), None) && derriere(None, Some(box_)));
        assert!(!derriere(None, None), "dans le doute, rien");
    }

    #[test]
    fn le_reseau_au_dessus() {
        let i = Interface { nom: "eth0".into(), adresse: "192.168.68.20".parse().unwrap() };
        let a = |x: &str| Some(x.parse::<Ipv4Addr>().unwrap());
        assert_eq!(au_dessus(&i, [a("192.168.68.1"), a("192.168.1.254")]), a("192.168.1.254"));
        // Droit derrière la box : le deuxième pas est chez l'opérateur.
        assert_eq!(au_dessus(&i, [a("192.168.68.1"), a("194.149.162.1")]), None);
        assert_eq!(au_dessus(&i, [a("192.168.68.1"), None]), None);
        assert_eq!(lire_tracert("\nDétermination de l'itinéraire vers 1.1.1.1\n\n  1    <1 ms    <1 ms    <1 ms  192.168.68.1 \n  2     3 ms     3 ms     3 ms  192.168.1.254 \n\nItinéraire déterminé.\n"), [a("192.168.68.1"), a("192.168.1.254")]);
    }

    #[test]
    fn la_fiche_du_routeur() {
        let f = "<root><device><serviceList><service><serviceType>urn:schemas-upnp-org:service:Layer3Forwarding:1</serviceType><controlURL>/l3</controlURL></service>\
                 <service><serviceType>urn:schemas-upnp-org:service:WANIPConnection:1</serviceType><controlURL>/ctl/IPConn</controlURL></service></serviceList></device></root>";
        assert_eq!(service(f), Some(("urn:schemas-upnp-org:service:WANIPConnection:1".into(), "/ctl/IPConn".into())));
        assert_eq!(service(&f.replace("/ctl/IPConn", "http://10.0.0.1:80/a/b")).unwrap().1, "/a/b");
        assert_eq!(service("<service><serviceType>x</serviceType></service>"), None);
    }
}
