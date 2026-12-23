//! Relier un serveur au PC qui le gère, avec un code, sans mot de passe.
//!
//! Sur le serveur : `grenserveur relier`. Il affiche un code de huit signes et
//! attend dix minutes. Sur le PC qui gère : on tape le code. C'est le PC qui
//! va vers le serveur : aucun port à ouvrir chez lui.
//!
//! CE QUI S'ÉCHANGE n'est pas secret : la clé SSH PUBLIQUE du PC, la clé
//! publique du serveur, leurs noms. Ce qui compte, c'est que personne ne
//! puisse glisser LA SIENNE à la place. Chaque côté prouve donc qu'il connaît
//! le code (HMAC-SHA256 sur tout l'échange, deux hasards neufs compris, clé
//! tirée du code par scrypt). Un curieux qui enregistre tout devrait essayer
//! 2^40 codes à ~50 ms pièce, pour un code mort au bout de dix minutes et
//! après un seul usage.
//!
//! Ensuite, c'est du SSH ordinaire : clé contre clé, et la clé du serveur est
//! épinglée. Jamais de « voulez-vous faire confiance à… ».

use crate::commun::{c, non, ok, t, titre, BLEU, GRIS};
use hmac::{Hmac, Mac};
use serde_json::{json, Value};
use sha2::Sha256;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub const PORT: u16 = 47812;
const SEL: &[u8] = b"grenos-serveur-1";
// Crockford : ni I, ni L, ni O, ni U — rien qui se confonde à la main.
const ALPHABET: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const LONGUEUR: usize = 8;

pub fn hasard<const N: usize>() -> [u8; N] {
    let mut o = [0u8; N];
    getrandom::getrandom(&mut o).expect("hasard du système");
    o
}

pub fn nouveau_code() -> String {
    // 256 est un multiple de 32 : chaque signe a la même chance.
    hasard::<LONGUEUR>().iter().map(|b| ALPHABET[(*b % 32) as usize] as char).collect()
}

pub fn afficher(code: &str) -> String {
    format!("{}-{}", &code[..4], &code[4..])
}

/// « k7q2 m9xo » → « K7Q2M9X0 » ; None si ce n'est pas un code.
pub fn normaliser(code: &str) -> Option<String> {
    let s: String = code.to_uppercase().chars().filter(|x| !"- ".contains(*x)).map(|x| match x {
        'O' => '0',
        'I' | 'L' => '1',
        x => x,
    }).collect();
    (s.len() == LONGUEUR && s.bytes().all(|b| ALPHABET.contains(&b))).then_some(s)
}

fn cle(code: &str) -> [u8; 32] {
    let mut k = [0u8; 32];
    scrypt::scrypt(code.as_bytes(), SEL, &scrypt::Params::new(14, 8, 1, 32).expect("paramètres scrypt"), &mut k).expect("scrypt");
    k
}

pub fn hexa(o: &[u8]) -> String {
    o.iter().map(|b| format!("{b:02x}")).collect()
}

fn de_hexa(s: &str) -> Vec<u8> {
    if s.len() % 2 != 0 || !s.is_ascii() {
        return Vec::new();
    }
    (0..s.len() / 2).filter_map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()).collect()
}

/// La preuve d'un côté (« qui ») sur tout l'échange. Chaque morceau est
/// précédé de sa longueur : deux découpages différents ne donnent jamais la
/// même preuve.
fn mac(k: &[u8; 32], qui: &str, morceaux: &[&str]) -> Hmac<Sha256> {
    let mut m = <Hmac<Sha256> as Mac>::new_from_slice(k).expect("clé HMAC");
    for x in std::iter::once(&qui).chain(morceaux) {
        m.update(&(x.len() as u64).to_be_bytes());
        m.update(x.as_bytes());
    }
    m
}

fn preuve(k: &[u8; 32], qui: &str, morceaux: &[&str]) -> String {
    hexa(&mac(k, qui, morceaux).finalize().into_bytes())
}

fn verifier(k: &[u8; 32], qui: &str, morceaux: &[&str], recue: &str) -> bool {
    // verify_slice compare en temps constant.
    mac(k, qui, morceaux).verify_slice(&de_hexa(recue)).is_ok()
}

fn ecrire(flux: &mut TcpStream, v: &Value) -> Result<(), String> {
    flux.write_all(format!("{v}\n").as_bytes()).map_err(|e| e.to_string())
}

fn lire(flux: &mut BufReader<TcpStream>) -> Result<Value, String> {
    let mut l = Vec::new();
    flux.by_ref().take(8192).read_until(b'\n', &mut l).map_err(|e| e.to_string())?;
    serde_json::from_slice(&l).map_err(|_| "réponse illisible".into())
}

fn champ<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

/// Une clé publique ed25519, et rien d'autre : « ssh-ed25519 AAAA… ». Ce texte
/// part dans authorized_keys ; une option ou une deuxième ligne y ferait des
/// dégâts.
pub fn cle_publique(texte: &str) -> Option<String> {
    let mut mots = texte.split_whitespace();
    let (genre, b64) = (mots.next()?, mots.next()?);
    // 51 octets (« ssh-ed25519 » + 32) font toujours 68 signes en base64.
    let bon = genre == "ssh-ed25519" && b64.len() == 68 && b64.starts_with("AAAAC3NzaC1lZDI1NTE5AAAAI")
        && b64.bytes().all(|x| x.is_ascii_alphanumeric() || b"+/".contains(&x));
    bon.then(|| format!("{genre} {b64}"))
}

type Chemins = std::sync::mpsc::Receiver<(crate::passage::Appairage, Value)>;

/// Ce que le serveur dit de lui au PC qui va le gérer.
pub struct Moi {
    /// Les chemins vers ce serveur, prêts un peu après le code : demander un
    /// passage au routeur prend du temps, et le code n'attend pas.
    pub voies: std::sync::Mutex<Option<Chemins>>,
    pub cle_hote: String,
    pub port: u16,
    pub utilisateur: String,
    pub commande: String,
}

impl Moi {
    /// L'exploration des réseaux finit parfois après la réponse : on l'attend
    /// avant de partir, pour refermer dans le routeur le port du code.
    fn finir(&self) {
        if let Some(v) = self.voies.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = v.recv_timeout(Duration::from_secs(20));
        }
    }
}

// ---- Le serveur --------------------------------------------------------------

/// L'autre PC attend au bout du fil. Explorer les réseaux prend plus de huit
/// secondes à un Windows plein de cartes virtuelles, et il croyait le serveur
/// muet. Passé ce délai, on répond avec ce qu'on sait ; le reste lui arrivera
/// avec l'état du serveur. Venu par le passage du routeur, il n'attend pas :
/// ouvrir ce passage était la dernière chose à faire.
const PATIENCE: Duration = Duration::from_millis(2500);

/// Un seul échange. Rend (clé publique, nom) du PC qui a prouvé le code.
fn recevoir(conn: TcpStream, k: &[u8; 32], moi: &Moi) -> Result<(String, String), String> {
    repondre(conn, k, moi, crate::hote::autoriser)
}

fn repondre(conn: TcpStream, k: &[u8; 32], moi: &Moi, autoriser: impl Fn(&str, &str) -> Result<(), String>) -> Result<(String, String), String> {
    conn.set_read_timeout(Some(Duration::from_secs(5))).ok();
    conn.set_write_timeout(Some(Duration::from_secs(5))).ok();
    let mut ecrit = conn.try_clone().map_err(|e| e.to_string())?;
    let mut lit = BufReader::new(conn);
    let bonjour = lire(&mut lit)?;
    if bonjour["v"] != 1 {
        return Err("version inconnue".into());
    }
    let (na, nb) = (champ(&bonjour, "hasard").to_string(), hexa(&hasard::<16>()));
    if na.len() != 32 {
        return Err("hasard refusé".into());
    }
    ecrire(&mut ecrit, &json!({"v": 1, "hasard": nb}))?;
    let demande = lire(&mut lit)?;
    let (corps, pa) = (champ(&demande, "corps").to_string(), champ(&demande, "preuve").to_string());
    if !verifier(k, "pc", &[&na, &nb, &corps], &pa) {
        let _ = ecrire(&mut ecrit, &json!({"erreur": "code"}));
        return Err("mauvais code".into());
    }
    let d: Value = serde_json::from_str(&corps).map_err(|e| e.to_string())?;
    let publique = cle_publique(champ(&d, "cle")).ok_or("clé refusée")?;
    // `voies` vit jusqu'à la fin de l'échange : le lâcher referme le passage.
    let voies = {
        let mut m = moi.voies.lock().unwrap_or_else(|e| e.into_inner());
        let v = m.as_ref().and_then(|v| v.recv_timeout(PATIENCE).ok());
        if v.is_some() {
            *m = None;
        }
        v
    };
    let nom = crate::commun::nom_propre(champ(&d, "nom")).unwrap_or_else(|| "pc".into());
    autoriser(&publique, &nom)?;
    let reponse = json!({
        "nom": crate::commun::nom_machine(), "cle_hote": moi.cle_hote, "port": moi.port, "utilisateur": moi.utilisateur,
        "commande": moi.commande, "systeme": if cfg!(windows) { "windows" } else { "linux" }, "version": crate::VERSION,
        "voies": voies.as_ref().map(|v| v.1.clone()).unwrap_or_else(crate::passage::voies),
    }).to_string();
    let p = preuve(k, "serveur", &[&na, &nb, &pa, &reponse]);
    ecrire(&mut ecrit, &json!({"corps": reponse, "preuve": p}))?;
    Ok((publique, nom))
}

/// Attend le PC qui gère. `prevenir` reçoit le code dès que le port est ouvert
/// (la fenêtre l'affiche) ; `continuer` rend faux pour arrêter.
pub fn attendre(moi: &Moi, port: u16, duree: Option<Duration>, prevenir: impl FnOnce(&str), continuer: impl Fn() -> bool) -> Result<Option<String>, String> {
    let prise = TcpListener::bind(("0.0.0.0", port)).map_err(|e| format!("{} {port} : {e}", t("port", "port")))?;
    prise.set_nonblocking(true).map_err(|e| e.to_string())?;
    let code = nouveau_code();
    let k = cle(&code);
    let (tx, rx) = std::sync::mpsc::channel();
    *moi.voies.lock().unwrap_or_else(|e| e.into_inner()) = Some(rx);
    std::thread::spawn(move || {
        let _ = tx.send(crate::passage::Appairage::ouvrir(port));
    });
    prevenir(&code);
    let debut = Instant::now();
    let mut rates = 0;
    while continuer() && duree.is_none_or(|d| debut.elapsed() < d) {
        match prise.accept() {
            Ok((conn, _)) => {
                conn.set_nonblocking(false).ok();
                match recevoir(conn, &k, moi) {
                    Ok((_, nom)) => return Ok(Some(nom)),
                    Err(e) if e == "mauvais code" => {
                        rates += 1;
                        // Cent codes essayés, ce n'est plus une faute de frappe.
                        if rates >= 100 {
                            return Err(t("too many wrong codes, start again", "trop de mauvais codes, recommence").into());
                        }
                    }
                    Err(_) => {}
                }
            }
            Err(_) => std::thread::sleep(Duration::from_millis(200)),
        }
    }
    Ok(None)
}

/// `grenserveur hote relier`, pour la fenêtre GrenServeurs : des lignes
/// JSON au lieu de phrases. La fenêtre se ferme (son bout du tuyau aussi) :
/// l'attente s'arrête, et le port avec.
pub fn relier_pour_la_fenetre() -> i32 {
    let dire = |v: Value| {
        println!("{v}");
        let _ = std::io::stdout().flush();
    };
    let r = crate::hote::activer_en_disant(&|p| dire(json!({"prepare": p}))).and_then(|_| crate::hote::moi()).and_then(|moi| {
        let _pare_feu = crate::hote::PareFeu::ouvrir(PORT);
        let ouverte = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let o = ouverte.clone();
        std::thread::spawn(move || {
            let _ = std::io::copy(&mut std::io::stdin().lock(), &mut std::io::sink());
            o.store(false, std::sync::atomic::Ordering::SeqCst);
        });
        let r = attendre(&moi, PORT, Some(Duration::from_secs(600)), |code| dire(json!({"code": afficher(code)})), || ouverte.load(std::sync::atomic::Ordering::SeqCst));
        if let Ok(Some(nom)) = &r {
            dire(json!({"relie": nom}));
        }
        moi.finir();
        r
    });
    match r {
        Ok(Some(_)) => {}
        Ok(None) => dire(json!({"erreur": "Personne n'est venu : le code n'est plus valable."})),
        Err(e) => {
            dire(json!({"erreur": e}));
            return 1;
        }
    }
    0
}

/// `grenserveur relier`, dans un terminal.
pub fn commande_relier(args: &[String]) -> i32 {
    if !crate::commun::racine() {
        non(t("This needs root: sudo grenserveur link", "Il faut être administrateur : sudo grenserveur relier"));
        return 1;
    }
    let toujours = args.iter().any(|a| a == "--toujours");
    let moi = match crate::hote::moi() {
        Ok(m) => m,
        Err(e) => {
            non(&e);
            return 1;
        }
    };
    let pare_feu = crate::hote::PareFeu::ouvrir(PORT);
    let adresses: Vec<String> = adresses_locales().iter().map(|(a, _)| a.to_string()).collect();
    let r = attendre(&moi, PORT, (!toujours).then_some(Duration::from_secs(600)), |code| {
        titre(t("Link this server to your PC", "Relier ce serveur à ton PC"));
        println!("  {}     {}", c(GRIS, "Code"), c(BLEU, &afficher(code)));
        println!("  {}  {}", c(GRIS, t("Address", "Adresse")), if adresses.is_empty() { "?".into() } else { adresses.join(", ") });
        println!("{}", c(GRIS, t("  In GrenServeurs, on your PC: “Add a server”, then this code.", "  Dans GrenServeurs, sur ton PC : « Ajouter un serveur », puis ce code.")));
        println!("{}", c(GRIS, t("  Or in a terminal: grenserveur add CODE", "  Ou dans un terminal : grenserveur ajouter CODE")));
        if !toujours {
            println!("{}", c(GRIS, t("  Valid for ten minutes, once. Ctrl+C cancels.", "  Valable dix minutes, une seule fois. Ctrl+C annule.")));
        }
        let _ = std::io::stdout().flush();
    }, || true);
    drop(pare_feu);
    let code = match r {
        Ok(Some(nom)) => {
            ok(&format!("{} {nom}.", t("Linked. This server is now managed from", "C'est relié. Ce serveur se gère maintenant depuis")));
            0
        }
        Ok(None) => {
            non(t("Nobody came. Run the command again for a new code.", "Personne n'est venu. Relance la commande pour un nouveau code."));
            1
        }
        Err(e) => {
            non(&e);
            1
        }
    };
    moi.finir();
    code
}

// ---- Le PC qui gère ------------------------------------------------------------

/// Ce que le serveur a répondu, preuve vérifiée.
#[derive(Clone, Debug)]
pub struct Trouve {
    pub adresse: String,
    pub nom: String,
    pub cle_hote: String,
    pub port: u16,
    pub utilisateur: String,
    pub commande: String,
    pub systeme: String,
    /// Tous les chemins vers lui, le nôtre compris.
    pub voies: Vec<(String, u16)>,
}

#[derive(Debug, PartialEq)]
pub enum Rate {
    MauvaisCode,
    Autre(String),
}

fn echanger(adresse: SocketAddr, affichee: &str, k: &[u8; 32], publique: &str, nom: &str) -> Result<Trouve, Rate> {
    let autre = |e: String| Rate::Autre(e);
    let conn = TcpStream::connect_timeout(&adresse, Duration::from_secs(4)).map_err(|e| autre(e.to_string()))?;
    // Un serveur d'une version d'avant répond parfois en plus de dix secondes.
    conn.set_read_timeout(Some(Duration::from_secs(25))).ok();
    conn.set_write_timeout(Some(Duration::from_secs(5))).ok();
    let mut ecrit = conn.try_clone().map_err(|e| autre(e.to_string()))?;
    let mut lit = BufReader::new(conn);
    let na = hexa(&hasard::<16>());
    ecrire(&mut ecrit, &json!({"v": 1, "hasard": na})).map_err(autre)?;
    let salut = lire(&mut lit).map_err(autre)?;
    let nb = champ(&salut, "hasard").to_string();
    let corps = json!({"cle": publique, "nom": nom}).to_string();
    let pa = preuve(k, "pc", &[&na, &nb, &corps]);
    ecrire(&mut ecrit, &json!({"corps": corps, "preuve": pa})).map_err(autre)?;
    let r = lire(&mut lit).map_err(autre)?;
    if r["erreur"] == "code" {
        return Err(Rate::MauvaisCode);
    }
    let corps = champ(&r, "corps");
    if !verifier(k, "serveur", &[&na, &nb, &pa, corps], champ(&r, "preuve")) {
        return Err(Rate::MauvaisCode);
    }
    let d: Value = serde_json::from_str(corps).map_err(|e| autre(e.to_string()))?;
    let refus = || Rate::Autre("réponse incomplète".into());
    // Une adresse vide est celle d'un routeur qui ne sait pas la sienne : c'est
    // celle qui vient de répondre.
    let mut voies: Vec<(String, u16)> = serde_json::from_value(d["voies"].clone()).unwrap_or_default();
    voies.iter_mut().filter(|v| v.0.is_empty()).for_each(|v| v.0 = affichee.into());
    voies.retain(|v| adresse_valable(&v.0) && v.1 > 0);
    let port = d["port"].as_u64().and_then(|p| u16::try_from(p).ok()).filter(|p| *p > 0).ok_or_else(refus)?;
    // On l'a trouvé à l'adresse d'un routeur : le port est celui du passage.
    let port = voies.iter().find(|v| v.0 == affichee).map_or(port, |v| v.1);
    voies.retain(|v| *v != (affichee.to_string(), port));
    voies.insert(0, (affichee.into(), port));
    Ok(Trouve {
        voies,
        adresse: affichee.into(),
        nom: crate::commun::nom_propre(champ(&d, "nom")).ok_or_else(refus)?,
        cle_hote: cle_publique(champ(&d, "cle_hote")).ok_or_else(refus)?,
        port,
        utilisateur: champ(&d, "utilisateur").into(),
        commande: champ(&d, "commande").into(),
        systeme: champ(&d, "systeme").into(),
    })
}

/// Les adresses IPv4 de ce PC et leur préfixe, sans la boucle locale.
pub fn adresses_locales() -> Vec<(Ipv4Addr, u8)> {
    interfaces().into_iter().map(|(_, a, p)| (a, p)).collect()
}

/// Les cartes allumées. Demandé à Windows lui-même : par PowerShell, c'était une
/// à cinq secondes à chaque fois.
#[cfg(windows)]
fn cartes_windows() -> Vec<(String, Ipv4Addr, u8)> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, IP_ADAPTER_ADDRESSES_LH};
    use windows_sys::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};
    let mut v = Vec::new();
    let mut taille = 32 * 1024u32;
    // SAFETY: le tampon est aligné (u64) et fait `taille` octets ; Windows y
    // écrit une liste chaînée qui ne montre que lui. On s'arrête aux pointeurs
    // nuls, et le tampon vit jusqu'à la fin.
    unsafe {
        for _ in 0..3 {
            let mut o = vec![0u64; taille as usize / 8 + 1];
            let tete = o.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
            match GetAdaptersAddresses(AF_INET as u32, GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER, std::ptr::null(), tete, &mut taille) {
                // ERROR_BUFFER_OVERFLOW : `taille` dit maintenant ce qu'il faut.
                111 => continue,
                0 => {}
                _ => break,
            }
            let mut p = tete.cast_const();
            while let Some(c) = p.as_ref() {
                let mut n = 0;
                while !c.FriendlyName.is_null() && *c.FriendlyName.add(n) != 0 {
                    n += 1;
                }
                let nom = if n == 0 { String::new() } else { String::from_utf16_lossy(std::slice::from_raw_parts(c.FriendlyName, n)) };
                let mut u = c.FirstUnicastAddress.cast_const();
                while let Some(x) = u.as_ref() {
                    // OperStatus 1 : la carte est branchée.
                    if c.OperStatus == 1 && !x.Address.lpSockaddr.is_null() && (*x.Address.lpSockaddr).sa_family == AF_INET {
                        let a = u32::from_be((*x.Address.lpSockaddr.cast::<SOCKADDR_IN>()).sin_addr.S_un.S_addr);
                        v.push((nom.clone(), Ipv4Addr::from(a), x.OnLinkPrefixLength));
                    }
                    u = x.Next.cast_const();
                }
                p = c.Next.cast_const();
            }
            break;
        }
    }
    v
}

/// Les mêmes, avec le nom de la carte réseau.
pub fn interfaces() -> Vec<(String, Ipv4Addr, u8)> {
    #[cfg(unix)]
    let v: Vec<(String, Ipv4Addr, u8)> = {
        // getifaddrs plutôt que le programme `ip` : un conteneur nu ne l'a pas.
        let mut v = Vec::new();
        // SAFETY: la liste vient de getifaddrs, est lue telle quelle, puis rendue.
        unsafe {
            let mut tete: *mut libc::ifaddrs = std::ptr::null_mut();
            if libc::getifaddrs(&mut tete) == 0 {
                let mut p = tete;
                while !p.is_null() {
                    let i = &*p;
                    if !i.ifa_addr.is_null() && !i.ifa_netmask.is_null() && (*i.ifa_addr).sa_family as i32 == libc::AF_INET {
                        let a = u32::from_be((*(i.ifa_addr as *const libc::sockaddr_in)).sin_addr.s_addr);
                        let m = u32::from_be((*(i.ifa_netmask as *const libc::sockaddr_in)).sin_addr.s_addr);
                        let nom = std::ffi::CStr::from_ptr(i.ifa_name).to_string_lossy().into_owned();
                        v.push((nom, Ipv4Addr::from(a), m.leading_ones() as u8));
                    }
                    p = i.ifa_next;
                }
                libc::freeifaddrs(tete);
            }
        }
        v
    };
    #[cfg(windows)]
    let v = cartes_windows();
    let mut v: Vec<_> = v.into_iter().filter(|(_, a, _)| !a.is_loopback() && !a.is_link_local()).collect();
    // D'abord celle qui mène dehors : les autres sont souvent à des cartes
    // virtuelles (WSL, Docker, VirtualBox), et la première est celle qu'on montre.
    if let Some(m) = principale() {
        v.sort_by_key(|(_, a, _)| *a != m);
    }
    v
}

/// L'adresse par laquelle ce PC sort de chez lui. Rien n'est envoyé : relier une
/// prise UDP ne fait que choisir la route.
pub fn principale() -> Option<Ipv4Addr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    match s.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(a) if !a.is_unspecified() => Some(a),
        _ => None,
    }
}

/// Les voisins que ce PC a déjà vus : les conteneurs Docker y sont, alors que
/// leur réseau (/16, 65 000 adresses) ne se parcourt pas.
fn voisins() -> Vec<Ipv4Addr> {
    let texte = if cfg!(windows) { crate::commun::sortie("arp", &["-a"]).1 } else { crate::commun::lire("/proc/net/arp") };
    texte.lines().filter_map(|l| l.split_whitespace().next()?.parse().ok()).collect()
}

/// Les réseaux au-dessus du nôtre : celui de la box, quand ce PC est dans un
/// mesh. Un serveur y est peut-être, ou le routeur d'un autre mesh qui mène à
/// lui.
pub fn candidats_amont() -> Vec<Ipv4Addr> {
    crate::passage::amonts().into_iter().flat_map(|a| {
        let base = u32::from(a) & 0xffff_ff00;
        (base + 1..base + 255).map(Ipv4Addr::from)
    }).collect()
}

/// Toutes les adresses à essayer sur les réseaux de ce PC.
pub fn candidats() -> Vec<Ipv4Addr> {
    let mut v = vec![Ipv4Addr::LOCALHOST];
    v.extend(voisins());
    for (a, p) in adresses_locales() {
        // Au plus un /22 (1 022 adresses) ; au-delà, le début du réseau
        // (Docker donne 172.17.0.2, 172.17.0.3…) et le /24 autour de nous.
        let bloc = |p: u8, v: &mut Vec<Ipv4Addr>| {
            let m = u32::MAX << (32 - p as u32);
            let base = u32::from(a) & m;
            v.extend((base + 1..base + !m).map(Ipv4Addr::from));
        };
        if (22..=30).contains(&p) {
            bloc(p, &mut v);
        } else if (8..22).contains(&p) {
            let base = u32::from(a) & (u32::MAX << (32 - p as u32));
            v.extend((base + 1..base + 255).map(Ipv4Addr::from));
            bloc(24, &mut v);
        }
    }
    let mut vues = std::collections::HashSet::new();
    v.retain(|a| vues.insert(*a));
    v
}

/// Lesquelles de ces adresses ont ce port ouvert ? 128 essais à la fois, un
/// demi-seconde chacun : un réseau de maison en une seconde ou deux.
pub fn ports_ouverts(adresses: Vec<Ipv4Addr>, port: u16) -> Vec<Ipv4Addr> {
    let file = std::sync::Arc::new(std::sync::Mutex::new(adresses));
    let (tx, rx) = mpsc::channel();
    let fils: Vec<_> = (0..128).map(|_| {
        let (file, tx) = (file.clone(), tx.clone());
        std::thread::Builder::new().stack_size(64 * 1024).spawn(move || loop {
            let Some(a) = file.lock().ok().and_then(|mut f| f.pop()) else { break };
            if TcpStream::connect_timeout(&SocketAddr::new(IpAddr::V4(a), port), Duration::from_millis(500)).is_ok() {
                let _ = tx.send(a);
            }
        })
    }).collect();
    drop(tx);
    let v = rx.iter().collect();
    for f in fils.into_iter().flatten() {
        let _ = f.join();
    }
    v
}

/// « 192.168.1.20 », « nas.local », « 192.168.1.20:47900 ».
fn resoudre(adresse: &str) -> Result<(SocketAddr, String), String> {
    use std::net::ToSocketAddrs;
    let (hote, port) = match adresse.rsplit_once(':') {
        Some((h, p)) if !h.contains(':') => (h, p.parse().map_err(|_| "port illisible".to_string())?),
        _ => (adresse, PORT),
    };
    if !adresse_valable(hote) {
        return Err(t("this address isn't valid", "cette adresse n'est pas valable").into());
    }
    let a = (hote, port).to_socket_addrs().map_err(|_| t("this address isn't found", "cette adresse est introuvable").to_string())?
        .next().ok_or(t("this address isn't found", "cette adresse est introuvable"))?;
    Ok((a, hote.into()))
}

/// Un nom d'hôte ou une adresse, jamais une option de ssh (« -oProxy… »).
pub fn adresse_valable(a: &str) -> bool {
    !a.is_empty() && a.len() < 254 && !a.starts_with('-') && a.chars().all(|x| x.is_ascii_alphanumeric() || ".-_:".contains(x))
}

/// Trouver le serveur qui affiche ce code, et s'y présenter.
pub fn rejoindre(code: &str, adresse: Option<&str>, publique: &str, nom: &str) -> Result<Trouve, String> {
    let code = normaliser(code).ok_or(t("A code is 8 letters or digits, like K7Q2-M9XA.", "Un code fait 8 lettres ou chiffres, comme K7Q2-M9XA."))?;
    let k = cle(&code);
    let mut derniere = None;
    let scruter = |v: Vec<Ipv4Addr>| ports_ouverts(v, PORT).into_iter().map(|a| (SocketAddr::new(IpAddr::V4(a), PORT), a.to_string())).collect::<Vec<_>>();
    // D'abord notre réseau. Puis celui au-dessus : ce PC est peut-être dans un
    // mesh, et le serveur derrière la box ou dans un autre mesh.
    for tour in 0..2 {
        let cibles: Vec<(SocketAddr, String)> = match (adresse.map(str::trim).filter(|a| !a.is_empty()), tour) {
            (Some(a), 0) => vec![resoudre(a)?],
            (Some(_), _) => break,
            (None, 0) => scruter(candidats()),
            (None, _) => scruter(candidats_amont()),
        };
        // 127.0.0.1 en dernier : un conteneur publié sur ce PC répond aussi par sa
        // vraie adresse, qui reste valable depuis ailleurs.
        let (boucle, mut ordre): (Vec<_>, Vec<_>) = cibles.into_iter().partition(|(a, _)| a.ip().is_loopback());
        ordre.extend(boucle);
        for (a, affichee) in ordre {
            match echanger(a, &affichee, &k, publique, nom) {
                Ok(tr) => return Ok(tr),
                // Un autre serveur, avec un autre code, peut attendre aussi.
                Err(e) => if derniere != Some(Rate::MauvaisCode) { derniere = Some(e) },
            }
        }
    }
    Err(match derniere {
        Some(Rate::MauvaisCode) => t("That's not the code shown on the server.", "Ce n'est pas le code affiché sur le serveur.").into(),
        Some(Rate::Autre(e)) => format!("{} ({e})", t("The server doesn't answer. Is it still showing its code?", "Le serveur ne répond pas. Affiche-t-il encore son code ?")),
        None => t("No server is waiting, neither on your network nor behind your box. On the server, type: grenserveur link. If it is behind a mesh, that mesh must allow UPnP.",
            "Aucun serveur n'attend, ni sur ton réseau ni derrière ta box. Sur le serveur, tape : grenserveur relier. S'il est derrière un mesh, l'UPnP doit y être allumé.").into(),
    })
}

#[cfg(test)]
mod essais {
    use super::*;

    const CLE: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

    #[test]
    fn les_codes() {
        let n = nouveau_code();
        assert_eq!(normaliser(&afficher(&n)).as_deref(), Some(n.as_str()));
        assert_eq!(normaliser("k7q2 m9xo").as_deref(), Some("K7Q2M9X0"));
        assert!(normaliser("K7Q2-M9X").is_none() && normaliser("K7Q2-M9X!").is_none());
    }

    #[test]
    fn les_cles_publiques() {
        assert_eq!(cle_publique(&format!("{CLE} lea@pc")).as_deref(), Some(CLE));
        assert!(cle_publique(&format!("command=\"x\" {CLE}")).is_none());
        assert!(cle_publique("ssh-ed25519 AAAA").is_none());
        assert_eq!(cle_publique(&format!("{CLE}\nssh-rsa autre")).as_deref(), Some(CLE));
    }

    #[test]
    fn un_serveur_lent_a_explorer_repond_quand_meme() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let ou = l.local_addr().unwrap();
        let k = cle("K7Q2M9XA");
        // L'exploration ne finit jamais, comme sur un Windows plein de cartes.
        let (tx, rx) = std::sync::mpsc::channel();
        let moi = Moi { voies: std::sync::Mutex::new(Some(rx)), cle_hote: CLE.into(), port: 22, utilisateur: "lea".into(), commande: "grenserveur".into() };
        let debut = Instant::now();
        let f = std::thread::spawn(move || repondre(l.accept().unwrap().0, &k, &moi, |_, _| Ok(())).map(|x| x.1));
        let r = echanger(ou, "127.0.0.1", &k, CLE, "pc-de-lea").unwrap();
        assert_eq!((r.port, r.utilisateur.as_str(), f.join().unwrap().as_deref()), (22, "lea", Ok("pc-de-lea")));
        assert!(debut.elapsed() < Duration::from_secs(6));
        drop(tx);
    }

    #[test]
    fn les_preuves() {
        let (k, autre) = (cle("K7Q2M9XA"), cle("K7Q2M9XB"));
        let p = preuve(&k, "pc", &["a", "bc"]);
        assert!(verifier(&k, "pc", &["a", "bc"], &p));
        assert!(!verifier(&k, "pc", &["ab", "c"], &p), "deux découpages");
        assert!(!verifier(&k, "serveur", &["a", "bc"], &p), "renvoyée à l'envoyeur");
        assert!(!verifier(&autre, "pc", &["a", "bc"], &p));
        assert!(!verifier(&k, "pc", &["a", "bc"], ""));
    }

    #[test]
    fn les_adresses() {
        assert!(adresse_valable("192.168.1.20") && adresse_valable("nas.local"));
        assert!(!adresse_valable("-oProxyCommand=x") && !adresse_valable("a b") && !adresse_valable("a;b"));
        assert_eq!(resoudre("127.0.0.1:47900").unwrap().0.port(), 47900);
    }
}
