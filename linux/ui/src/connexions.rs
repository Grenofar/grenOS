//! Connexions : le Wi-Fi et le Bluetooth, dans une seule fenêtre.
//!
//! Repris de `grenos-connexions` et `reseau.py` le 18 novembre. Tout passe
//! par `nmcli` et `bluetoothctl`, avec un délai pour chacun (`timeout`), et
//! dans des commandes `async` : la fenêtre s'affiche d'abord, l'état arrive
//! ensuite. La leçon du 26 septembre tient toujours — cette fenêtre mettait
//! DEUX MINUTES à s'ouvrir parce que `bluetoothctl` attendait son délai
//! entier sur une machine sans Bluetooth, PENDANT la construction.
//!
//! Les erreurs sont rendues telles quelles, traduites quand on les reconnaît :
//! « mot de passe refusé » est une information utile.
//!
//! LE 27 NOVEMBRE, chez Grenofar (câble ET Wi-Fi « Maison ») :
//! - « savoir dans quel réseau je suis » : l'en-tête disait « Connecté en
//!   câble à Wired connection 1 », le Wi-Fi n'apparaissait nulle part. Le
//!   réseau Wi-Fi utilisé est maintenant dit à part (`wifi_nom`) ;
//! - « se connecter si le mot de passe est déjà mis, et si erreur il
//!   redemande quand même » : un profil enregistré est ouvert tel quel ; s'il
//!   échoue, la page redemande le mot de passe, et un mot de passe donné
//!   REMPLACE l'ancien profil (supprimé d'abord : nmcli réutiliserait le faux) ;
//! - « oublier un réseau » : `connexions_wifi_oublier`, profils retrouvés par
//!   leur SSID (le nom d'un profil n'est pas toujours celui du réseau) ;
//! - Bluetooth : les noms (un appareil sans nom — l'adresse en guise de nom —
//!   n'est plus montré), le genre (enceinte, casque, clavier…), une enceinte
//!   associée PENDANT une recherche (BlueZ oublie un appareil découvert 30 s
//!   après la fin de la recherche), et qui devient la sortie du son ;
//!   « Oublier » un appareil associé.

use crate::premier::decouper;
use serde::Serialize;
use std::process::{Command, Output, Stdio};
use std::time::Duration;

#[cfg(test)]
thread_local! {
    /// Les essais remplacent nmcli, bluetoothctl et pactl par des faux.
    static CHEMIN: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

fn commande(programme: &str) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(programme);
    #[cfg(test)]
    CHEMIN.with(|p| {
        if let Some(p) = &*p.borrow() {
            c.env("PATH", p);
        }
    });
    c
}

/// Un programme, avec une limite de temps : `timeout` le tue au-delà.
fn avec_delai(secondes: u32, programme: &str, arguments: &[&str]) -> Option<Output> {
    commande("timeout")
        .arg(secondes.to_string())
        .arg(programme)
        .args(arguments)
        .stdin(Stdio::null())
        .output()
        .ok()
}

fn texte(o: &Option<Output>) -> String {
    o.as_ref().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}

fn reussi(o: &Option<Output>) -> bool {
    o.as_ref().map(|o| o.status.success()).unwrap_or(false)
}

fn nmcli(secondes: u32, arguments: &[&str]) -> Option<Output> {
    avec_delai(secondes, "nmcli", arguments)
}

/// Se connecter à un réseau protégé. Le mot de passe passe par l'ENTRÉE de
/// nmcli (`--ask`), jamais par sa ligne de commande : tous les comptes et tous
/// les programmes du PC la lisent dans /proc, et elle y restait le temps de la
/// connexion (25 décembre).
///
/// On lit ce que nmcli demande, au lieu de répondre à l'aveugle : refusé, il
/// repose sa question et attendrait une minute, même son entrée fermée (vu
/// avec le vrai nmcli et des radios simulées, mac80211_hwsim) ; et un réseau
/// d'entreprise demande d'abord un identifiant, qui n'est pas ce mot de passe.
fn connecter_protege(nom: &str, mot_de_passe: &str) -> Result<(), String> {
    use std::io::{Read, Write};
    use std::sync::mpsc::RecvTimeoutError;
    let muet = || "Le gestionnaire de réseau n'a pas répondu.".to_string();
    let mut enfant = commande("nmcli")
        .args(["--ask", "device", "wifi", "connect", nom])
        .env("LC_ALL", "C.UTF-8")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| muet())?;
    let (Some(mut entree), Some(mut sortie), Some(mut erreurs)) = (enfant.stdin.take(), enfant.stdout.take(), enfant.stderr.take()) else {
        return Err(muet());
    };
    let (envoi, reception) = std::sync::mpsc::channel::<Vec<u8>>();
    std::thread::spawn(move || {
        let mut tampon = [0u8; 1024];
        while let Ok(n @ 1..) = sortie.read(&mut tampon) {
            if envoi.send(tampon[..n].to_vec()).is_err() {
                return;
            }
        }
    });
    let erreurs = std::thread::spawn(move || {
        let mut t = Vec::new();
        let _ = erreurs.read_to_end(&mut t);
        String::from_utf8_lossy(&t).into_owned()
    });
    let fin = std::time::Instant::now() + Duration::from_secs(60);
    let mut lu = Vec::new();
    let mut donne = false;
    let arret = loop {
        match reception.recv_timeout(fin.saturating_duration_since(std::time::Instant::now())) {
            Ok(octets) => lu.extend(octets),
            Err(RecvTimeoutError::Disconnected) => break None,
            Err(RecvTimeoutError::Timeout) => break Some("Le réseau n'a pas répondu à temps."),
        }
        // « Password (802-11-wireless-security.psk): », ou « Username (802-1x.identity): ».
        let t = String::from_utf8_lossy(&lu);
        if t.contains("(802-1x.") {
            break Some("Ce réseau demande aussi un identifiant (école, entreprise) : ajoute-le dans Paramètres › Réseau › Réglages avancés.");
        }
        match t.matches("(802-11-wireless-security.").count() {
            0 => {}
            1 if donne => {}
            1 => {
                donne = true;
                let _ = writeln!(entree, "{mot_de_passe}");
            }
            _ => break Some(REFUSE),
        }
    };
    let bien = match arret {
        Some(_) => {
            let _ = enfant.kill();
            let _ = enfant.wait();
            false
        }
        None => enfant.wait().is_ok_and(|s| s.success()),
    };
    if bien {
        return Ok(());
    }
    let souci = arret.map(str::to_string).unwrap_or_else(|| {
        let e = refus(&erreurs.join().unwrap_or_default());
        match e.as_str() {
            // « Il faut un mot de passe », alors qu'on vient d'en donner un.
            DEMANDE => REFUSE.into(),
            // En WPA3, une box ne dit pas que le mot de passe est faux : elle
            // se tait, et NetworkManager la croit partie.
            PARTI => DOUTE.into(),
            _ => e,
        }
    });
    if souci == REFUSE || souci == DOUTE {
        // Le profil qui vient de naître porte un mauvais mot de passe : il se
        // montrerait « enregistré », et réessaierait sans fin.
        for p in profils_de(nom) {
            nmcli(20, &["connection", "delete", "id", &p]);
        }
    }
    Err(souci)
}

fn bluetoothctl(secondes: u32, arguments: &[&str]) -> Option<Output> {
    avec_delai(secondes, "bluetoothctl", arguments)
}

fn pactl(arguments: &[&str]) -> String {
    texte(&avec_delai(8, "pactl", arguments))
}

#[derive(Serialize, Default)]
pub struct Lien {
    connecte: bool,
    par: String,
    nom: String,
}

pub(crate) fn lien_de(appareils: &str) -> Lien {
    for ligne in appareils.lines() {
        let c = decouper(ligne);
        if c.len() >= 3 && c[1] == "connected" && (c[0] == "wifi" || c[0] == "ethernet") {
            return Lien { connecte: true, par: if c[0] == "wifi" { "Wi-Fi" } else { "câble" }.into(), nom: c[2].clone() };
        }
    }
    Lien::default()
}

/// Le réseau Wi-Fi utilisé, d'après `nmcli -t -f ACTIVE,SSID device wifi`.
pub(crate) fn wifi_actif_de(sortie: &str) -> String {
    sortie
        .lines()
        .map(decouper)
        .find(|c| c.len() >= 2 && c[0] == "yes" && !c[1].is_empty())
        .map(|c| c[1].clone())
        .unwrap_or_default()
}

#[derive(Serialize)]
pub struct Etat {
    lien: Lien,
    /// Le réseau Wi-Fi utilisé, même quand le câble passe avant lui.
    wifi_nom: String,
    wifi_la: bool,
    wifi_on: bool,
    bt_la: bool,
    bt_on: bool,
}

#[tauri::command]
pub async fn connexions_etat() -> Etat {
    let appareils = texte(&nmcli(20, &["-t", "-f", "TYPE,STATE,CONNECTION", "device"]));
    let types = texte(&nmcli(20, &["-t", "-f", "TYPE", "device"]));
    let wifi_la = types.lines().any(|l| l.trim() == "wifi");
    let wifi_nom = if wifi_la {
        wifi_actif_de(&texte(&nmcli(20, &["-t", "-f", "ACTIVE,SSID", "device", "wifi", "list", "--rescan", "no"])))
    } else {
        String::new()
    };
    let liste_bt = bluetoothctl(8, &["list"]);
    let bt_la = reussi(&liste_bt) && !texte(&liste_bt).trim().is_empty();
    Etat {
        lien: lien_de(&appareils),
        wifi_nom,
        wifi_la,
        wifi_on: texte(&nmcli(20, &["radio", "wifi"])).contains("enabled"),
        bt_la,
        // Sans matériel, on ne demande même pas : `show` attendrait son délai.
        bt_on: bt_la && texte(&bluetoothctl(8, &["show"])).contains("Powered: yes"),
    }
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Reseau {
    nom: String,
    force: u32,
    protege: bool,
    connecte: bool,
    /// Un mot de passe est enregistré : on peut l'oublier.
    connu: bool,
}

pub(crate) fn reseaux_de(sortie: &str, connus: &[String]) -> Vec<Reseau> {
    let mut vus = std::collections::HashSet::new();
    let mut trouves = Vec::new();
    for ligne in sortie.lines() {
        let c = decouper(ligne);
        if c.len() < 4 || c[1].is_empty() || !vus.insert(c[1].clone()) {
            continue;
        }
        let securite = c[3].trim();
        trouves.push(Reseau {
            nom: c[1].clone(),
            force: c[2].parse().unwrap_or(0),
            protege: !securite.is_empty() && securite != "--",
            connecte: c[0].trim() == "*",
            connu: connus.contains(&c[1]),
        });
    }
    trouves.sort_by(|a, b| b.connecte.cmp(&a.connecte).then(b.connu.cmp(&a.connu)).then(b.force.cmp(&a.force)));
    trouves
}

/// Les profils Wi-Fi d'une liste `nmcli -t -f NAME,TYPE connection show`.
pub(crate) fn noms_wifi_de(liste: &str) -> Vec<String> {
    liste
        .lines()
        .map(decouper)
        .filter(|c| c.len() >= 2 && c[1] == "802-11-wireless" && !c[0].is_empty())
        .map(|c| c[0].clone())
        .collect()
}

/// Les profils Wi-Fi enregistrés : (nom du profil, SSID du réseau).
fn profils_wifi() -> Vec<(String, String)> {
    let liste = texte(&nmcli(20, &["-t", "-f", "NAME,TYPE", "connection", "show"]));
    noms_wifi_de(&liste)
        .into_iter()
        .map(|nom| {
            // `-g` échappe « : » comme `-t` : on recolle les morceaux.
            let ssid = texte(&nmcli(10, &["-g", "802-11-wireless.ssid", "connection", "show", "id", &nom]));
            let ssid = ssid.lines().next().map(|l| decouper(l).join(":")).unwrap_or_default();
            let ssid = if ssid.trim().is_empty() { nom.clone() } else { ssid };
            (nom, ssid)
        })
        .collect()
}

fn profils_de(ssid: &str) -> Vec<String> {
    profils_wifi().into_iter().filter(|(_, s)| s == ssid).map(|(p, _)| p).collect()
}

#[tauri::command]
pub async fn connexions_wifi_liste() -> Vec<Reseau> {
    let o = nmcli(25, &["-t", "-f", "IN-USE,SSID,SIGNAL,SECURITY", "device", "wifi", "list"]);
    if !reussi(&o) {
        return Vec::new();
    }
    let connus: Vec<String> = profils_wifi().into_iter().map(|(_, s)| s).collect();
    reseaux_de(&texte(&o), &connus)
}

/// Les réseaux enregistrés qui ne sont pas à portée : pour pouvoir les oublier.
#[tauri::command]
pub async fn connexions_wifi_enregistres() -> Vec<String> {
    let mut ssids: Vec<String> = profils_wifi().into_iter().map(|(_, s)| s).collect();
    ssids.sort_by_key(|s| s.to_lowercase());
    ssids.dedup();
    ssids
}

#[tauri::command]
pub async fn connexions_wifi_radio(actif: bool) {
    nmcli(20, &["radio", "wifi", if actif { "on" } else { "off" }]);
}

/// Faut-il demander un mot de passe ? Seulement si le réseau est protégé ET
/// qu'aucun n'est déjà enregistré pour lui.
#[tauri::command]
pub async fn connexions_wifi_connu(nom: String) -> bool {
    !profils_de(&nom).is_empty()
}

const DEMANDE: &str = "Ce réseau demande un mot de passe.";
const REFUSE: &str = "Mot de passe refusé.";
const PARTI: &str = "Ce réseau n'est plus à portée.";
const DOUTE: &str = "Le réseau ne répond pas : vérifie le mot de passe, ou rapproche-toi de la box.";

pub(crate) fn refus(message: &str) -> String {
    if message.contains("Secrets were required") || message.contains("no secrets") {
        DEMANDE.into()
    } else if message.to_lowercase().contains("invalid") || message.contains("802-11-wireless-security") {
        REFUSE.into()
    } else if message.contains("No network with SSID") || message.contains("network could not be found") {
        PARTI.into()
    } else if message.trim().is_empty() {
        "La connexion a échoué.".into()
    } else {
        message.trim().to_string()
    }
}

/// Se connecter. Sans mot de passe : le profil enregistré, s'il y en a un.
/// Avec : l'ancien profil part d'abord — s'il est faux, nmcli le
/// réutiliserait —, puis un profil neuf. En cas d'échec, la page redemande
/// le mot de passe d'un réseau protégé, qu'il ait été enregistré ou non.
#[tauri::command]
pub async fn connexions_wifi_connecter(nom: String, mot_de_passe: String) -> Result<String, String> {
    // Une ligne de plus répondrait à la question suivante de nmcli.
    if mot_de_passe.contains(['\n', '\r']) {
        return Err("Un mot de passe tient sur une ligne.".into());
    }
    let profils = profils_de(&nom);
    if !mot_de_passe.is_empty() {
        for p in &profils {
            nmcli(20, &["connection", "delete", "id", p]);
        }
        return connecter_protege(&nom, &mot_de_passe).map(|_| format!("Connecté à {nom}."));
    }
    let o = if let Some(p) = profils.first() {
        nmcli(60, &["--wait", "45", "connection", "up", "id", p])
    } else {
        nmcli(60, &["device", "wifi", "connect", &nom])
    };
    match o {
        None => Err("Le gestionnaire de réseau n'a pas répondu.".into()),
        // 124 : `timeout` a coupé.
        Some(o) if o.status.code() == Some(124) => Err("Le réseau n'a pas répondu à temps.".into()),
        Some(o) if !o.status.success() => Err(refus(&String::from_utf8_lossy(&o.stderr))),
        Some(_) => Ok(format!("Connecté à {nom}.")),
    }
}

#[tauri::command]
pub async fn connexions_wifi_deconnecter(nom: String) -> Result<String, String> {
    let profil = profils_de(&nom).into_iter().next().unwrap_or_else(|| nom.clone());
    if reussi(&nmcli(30, &["connection", "down", "id", &profil])) {
        Ok(format!("Déconnecté de {nom}."))
    } else {
        Err("La déconnexion a échoué.".into())
    }
}

/// Oublier un réseau : chacun de ses profils, et donc son mot de passe.
#[tauri::command]
pub async fn connexions_wifi_oublier(nom: String) -> Result<String, String> {
    let profils = profils_de(&nom);
    if profils.is_empty() {
        return Err("Ce réseau n'est pas enregistré.".into());
    }
    let tous = profils.iter().fold(true, |ok, p| reussi(&nmcli(20, &["connection", "delete", "id", p])) && ok);
    if tous {
        Ok(format!("{nom} est oublié : son mot de passe est effacé."))
    } else {
        Err("Ce réseau n'a pas pu être oublié.".into())
    }
}

// ---- Bluetooth ------------------------------------------------------------------

#[derive(Serialize, Debug, PartialEq, Default, Clone)]
pub struct Appareil {
    adresse: String,
    nom: String,
    connecte: bool,
    apparie: bool,
    /// « audio », « clavier », « souris », « manette », « telephone »… ou vide.
    genre: String,
    /// Pour le son : « casque », « enceinte » ou « micro » — l'image de la ligne.
    forme: String,
    /// Connecté et audio : « ici » (le son sort par lui), « dispo », ou vide.
    son: String,
    /// Son micro : « ici » (utilisé), « dispo », ou vide.
    micro: String,
}

/// Une adresse Bluetooth : six paires hexadécimales. On ne passe rien d'autre
/// à bluetoothctl.
pub(crate) fn adresse_valide(a: &str) -> bool {
    let p: Vec<&str> = a.split(':').collect();
    p.len() == 6 && p.iter().all(|x| x.len() == 2 && x.chars().all(|c| c.is_ascii_hexdigit()))
}

/// BlueZ nomme un appareil sans nom par son adresse (« AA-BB-CC-DD-EE-FF ») :
/// pas un nom à montrer.
pub(crate) fn sans_nom(nom: &str, adresse: &str) -> bool {
    let n = nom.trim();
    n.is_empty() || n.replace('-', ":").eq_ignore_ascii_case(adresse)
}

pub(crate) fn genre_de(icone: &str) -> &'static str {
    match icone.trim() {
        i if i.starts_with("audio") => "audio",
        "input-keyboard" => "clavier",
        "input-mouse" | "input-tablet" => "souris",
        "input-gaming" => "manette",
        "phone" => "telephone",
        "computer" => "ordinateur",
        _ => "",
    }
}

/// L'image d'un appareil audio : casque, micro, ou enceinte.
pub(crate) fn forme_de(icone: &str) -> &'static str {
    match icone.trim() {
        "audio-headset" | "audio-headphones" => "casque",
        "audio-input-microphone" => "micro",
        i if i.starts_with("audio") => "enceinte",
        _ => "",
    }
}

/// Les adresses et noms de `bluetoothctl devices`.
pub(crate) fn adresses_de(sortie: &str) -> Vec<(String, String)> {
    sortie
        .lines()
        .filter_map(|l| {
            let mut c = l.trim().splitn(3, char::is_whitespace);
            if c.next()? != "Device" {
                return None;
            }
            let adresse = c.next()?.to_string();
            adresse_valide(&adresse).then(|| (adresse, c.next().unwrap_or("").trim().to_string()))
        })
        .collect()
}

/// Un appareil d'après `bluetoothctl info <adresse>`.
pub(crate) fn appareil_de(adresse: &str, nom_liste: &str, info: &str) -> Appareil {
    let mut a = Appareil { adresse: adresse.to_string(), nom: nom_liste.to_string(), ..Default::default() };
    let mut alias = String::new();
    let mut audio = false;
    for ligne in info.lines().map(str::trim) {
        if let Some(v) = ligne.strip_prefix("Name:") {
            a.nom = v.trim().to_string();
        } else if let Some(v) = ligne.strip_prefix("Alias:") {
            alias = v.trim().to_string();
        } else if let Some(v) = ligne.strip_prefix("Icon:") {
            a.genre = genre_de(v).to_string();
            a.forme = forme_de(v).to_string();
        } else if let Some(v) = ligne.strip_prefix("Paired:") {
            a.apparie = v.trim() == "yes";
        } else if let Some(v) = ligne.strip_prefix("Connected:") {
            a.connecte = v.trim() == "yes";
        } else if ligne.starts_with("UUID: Audio Sink") || ligne.starts_with("UUID: Headset") || ligne.starts_with("UUID: Handsfree") {
            audio = true;
        }
    }
    // Le nom que la personne a donné (Alias) passe avant celui de l'appareil.
    if !sans_nom(&alias, adresse) {
        a.nom = alias;
    }
    if a.genre.is_empty() && audio {
        a.genre = "audio".into();
    }
    a
}

/// Ce que la page montre : les appareils qui ont un nom, ou déjà associés ;
/// connectés, puis associés, puis le son, puis l'ordre alphabétique.
pub(crate) fn a_montrer(mut appareils: Vec<Appareil>) -> Vec<Appareil> {
    appareils.retain(|a| a.connecte || a.apparie || !sans_nom(&a.nom, &a.adresse));
    for a in &mut appareils {
        if sans_nom(&a.nom, &a.adresse) {
            a.nom = "Appareil sans nom".into();
        }
    }
    appareils.sort_by(|a, b| {
        b.connecte
            .cmp(&a.connecte)
            .then(b.apparie.cmp(&a.apparie))
            .then((b.genre == "audio").cmp(&(a.genre == "audio")))
            .then(a.nom.to_lowercase().cmp(&b.nom.to_lowercase()))
    });
    appareils
}

fn info(adresse: &str, nom: &str) -> Appareil {
    appareil_de(adresse, nom, &texte(&bluetoothctl(5, &["info", adresse])))
}

#[tauri::command]
pub async fn connexions_bt_liste() -> Vec<Appareil> {
    let tous = bluetoothctl(20, &["devices"]);
    if !reussi(&tous) {
        return Vec::new();
    }
    let appareils = adresses_de(&texte(&tous)).into_iter().take(40).map(|(adresse, nom)| info(&adresse, &nom)).collect();
    let mut montres = a_montrer(appareils);
    // Le son des appareils audio connectés : par où il sort, et le micro.
    if montres.iter().any(|a| a.connecte && a.genre == "audio") {
        let (c, sinks, sources) = (cartes(), pactl(&["list", "short", "sinks"]), pactl(&["list", "short", "sources"]));
        let (sortie, entree) = (pactl(&["get-default-sink"]), pactl(&["get-default-source"]));
        for a in montres.iter_mut().filter(|a| a.connecte && a.genre == "audio") {
            etat_son(a, &c, &sinks, &sources, sortie.trim(), entree.trim());
        }
    }
    montres
}

#[tauri::command]
pub async fn connexions_bt_radio(actif: bool) {
    bluetoothctl(20, &["power", if actif { "on" } else { "off" }]);
}

/// Dix secondes de recherche : six ne suffisaient pas pour que les noms
/// arrivent (un appareil se montre d'abord par son adresse).
#[tauri::command]
pub async fn connexions_bt_chercher() {
    avec_delai(20, "bluetoothctl", &["--timeout", "10", "scan", "on"]);
}

/// La sortie du son d'un appareil Bluetooth : `bluez_output.AA_BB_….N`.
pub(crate) fn sortie_bt_de(sorties: &str, adresse: &str) -> Option<String> {
    let cle = format!("bluez_output.{}", adresse.replace(':', "_")).to_lowercase();
    sorties
        .lines()
        .filter_map(|l| l.split('\t').nth(1).or_else(|| l.split_whitespace().nth(1)))
        .find(|nom| nom.to_lowercase().replace(':', "_").starts_with(&cle))
        .map(str::to_string)
}

/// Le son sort par là, et ce qui joue déjà y passe.
fn choisir_sortie(sortie: &str) {
    pactl(&["set-default-sink", sortie]);
    for ligne in pactl(&["list", "short", "sink-inputs"]).lines() {
        if let Some(index) = ligne.split_whitespace().next() {
            pactl(&["move-sink-input", index, sortie]);
        }
    }
}

#[tauri::command]
pub async fn connexions_bt_lier(adresse: String, nom: String) -> Result<String, String> {
    if !adresse_valide(&adresse) {
        return Err("Adresse Bluetooth invalide.".into());
    }
    let avant = info(&adresse, &nom);
    if !avant.apparie {
        // BlueZ oublie un appareil découvert 30 s après la fin de la recherche
        // (TemporaryTimeout) : on cherche PENDANT l'association.
        let mut recherche = commande("bluetoothctl")
            .args(["--timeout", "40", "scan", "on"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok();
        std::thread::sleep(Duration::from_secs(3));
        bluetoothctl(20, &["trust", &adresse]);
        let appairage = bluetoothctl(40, &["pair", &adresse]);
        if let Some(r) = recherche.as_mut() {
            let _ = r.kill();
            let _ = r.wait();
        }
        if !texte(&appairage).contains("Pairing successful") && !info(&adresse, &nom).apparie {
            return Err("L'association a échoué. Mets l'appareil en mode association (souvent : maintenir son bouton Bluetooth), puis réessaie.".into());
        }
    } else {
        bluetoothctl(20, &["trust", &adresse]);
    }
    let connexion = bluetoothctl(40, &["connect", &adresse]);
    let apres = info(&adresse, &nom);
    if !texte(&connexion).contains("Connection successful") && !apres.connecte {
        return Err("La connexion a échoué. Vérifie que l'appareil est allumé et proche.".into());
    }
    let nom_lisible = if sans_nom(&apres.nom, &adresse) { nom } else { apres.nom.clone() };
    if apres.genre == "audio" || avant.genre == "audio" {
        // PipeWire crée la sortie quelques secondes après la connexion.
        for _ in 0..10 {
            if let Some(sortie) = sortie_bt_de(&pactl(&["list", "short", "sinks"]), &adresse) {
                choisir_sortie(&sortie);
                return Ok(format!("Connecté à {nom_lisible} : le son sort maintenant par là."));
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }
    Ok(format!("Connecté à {nom_lisible}."))
}

#[tauri::command]
pub async fn connexions_bt_delier(adresse: String, nom: String) -> Result<String, String> {
    if !adresse_valide(&adresse) {
        return Err("Adresse Bluetooth invalide.".into());
    }
    match bluetoothctl(30, &["disconnect", &adresse]) {
        None => Err("Le Bluetooth n'a pas répondu.".into()),
        Some(_) => Ok(format!("Déconnecté de {nom}.")),
    }
}

/// Oublier un appareil : il faudra l'associer de nouveau.
#[tauri::command]
pub async fn connexions_bt_oublier(adresse: String, nom: String) -> Result<String, String> {
    if !adresse_valide(&adresse) {
        return Err("Adresse Bluetooth invalide.".into());
    }
    let o = bluetoothctl(20, &["remove", &adresse]);
    if reussi(&o) || texte(&o).contains("Device has been removed") {
        Ok(format!("{nom} est oublié."))
    } else {
        Err("Cet appareil n'a pas pu être oublié.".into())
    }
}

// ---- L'adaptateur Bluetooth ------------------------------------------------------
//
// 5 décembre, Grenofar : « dans Bluetooth, il dit s'il y a un adaptateur ou
// pas, il donne un pilote ». La page disait seulement « aucun matériel » ou
// rien. Elle dit maintenant LE matériel (« Realtek Bluetooth Radio »), son
// pilote du noyau (btusb) et sa version, et pourquoi il ne marche pas quand
// il ne marche pas : coupé par la touche avion, bloqué, service arrêté, ou
// pilote/micrologiciel manquant. Ces trois derniers se réparent d'un clic
// (`grenos-bluetooth-pilote`, en administrateur).

/// Ce que la machine dit d'elle-même, lu dans /sys et auprès de BlueZ.
#[derive(Default)]
pub(crate) struct LuBt {
    /// Les interfaces USB Bluetooth (classe e0/01/01) : (vendeur, fabricant, produit, pilote).
    pub usb: Vec<(String, String, String, String)>,
    /// Les pilotes des contrôleurs hciN que le noyau a créés.
    pub hci: Vec<String>,
    /// rfkill bluetooth : (bloqué par logiciel, coupé par le matériel).
    pub rfkill: Vec<(bool, bool)>,
    pub service: bool,
    /// `bluetoothctl list` voit un contrôleur.
    pub bluez: bool,
    /// `bluetoothctl show`.
    pub show: String,
}

#[derive(Serialize, Debug, PartialEq, Default)]
pub struct Adaptateur {
    /// « marche », « coupe », « bloque », « service », « pilote » ou « absent ».
    etat: String,
    /// Le matériel, tel qu'il se nomme : « Realtek Bluetooth Radio ».
    nom: String,
    /// Le pilote du noyau : « btusb ».
    pilote: String,
    /// La version du Bluetooth : « 5.3 ».
    version: String,
}

/// Le fabricant d'après l'identifiant USB, quand l'appareil ne le dit pas.
pub(crate) fn fabricant_de(vendeur: &str) -> &'static str {
    match vendeur.to_lowercase().as_str() {
        "0bda" => "Realtek",
        "8087" => "Intel",
        "0cf3" => "Qualcomm Atheros",
        "0e8d" => "MediaTek",
        "0a5c" => "Broadcom",
        "0a12" => "CSR",
        "0b05" => "ASUS",
        "2357" => "TP-Link",
        _ => "",
    }
}

/// « Version: 0x0c (12) » → « 5.3 » (numéros HCI de la norme).
pub(crate) fn version_bt_de(show: &str) -> String {
    let code = show
        .lines()
        .find_map(|l| l.trim().strip_prefix("Version:"))
        .and_then(|v| v.split_whitespace().next())
        .and_then(|v| u32::from_str_radix(v.trim_start_matches("0x"), 16).ok());
    match code {
        Some(0) => "1.0", Some(1) => "1.1", Some(2) => "1.2", Some(3) => "2.0", Some(4) => "2.1",
        Some(5) => "3.0", Some(6) => "4.0", Some(7) => "4.1", Some(8) => "4.2", Some(9) => "5.0",
        Some(10) => "5.1", Some(11) => "5.2", Some(12) => "5.3", Some(13) => "5.4", Some(14) => "6.0",
        Some(15) => "6.1",
        _ => "",
    }
    .to_string()
}

pub(crate) fn adaptateur_de(lu: &LuBt) -> Adaptateur {
    let etat = if lu.rfkill.iter().any(|r| r.1) {
        "coupe"
    } else if lu.rfkill.iter().any(|r| r.0) {
        "bloque"
    } else if lu.bluez {
        "marche"
    } else if lu.hci.is_empty() && lu.usb.is_empty() {
        "absent"
    } else if !lu.service {
        "service"
    } else {
        "pilote"
    };
    let (nom, pilote_usb) = match lu.usb.first() {
        Some((vendeur, fabricant, produit, pilote)) => {
            let fabricant = if fabricant.trim().is_empty() { fabricant_de(vendeur).to_string() } else { fabricant.trim().to_string() };
            let produit = produit.trim();
            let nom = if produit.is_empty() {
                format!("{fabricant} Bluetooth").trim().to_string()
            } else if fabricant.is_empty() || produit.to_lowercase().starts_with(&fabricant.split_whitespace().next().unwrap_or("").to_lowercase()) {
                produit.to_string()
            } else {
                format!("{fabricant} {produit}")
            };
            (nom, pilote.clone())
        }
        None if !lu.hci.is_empty() => ("Adaptateur Bluetooth intégré".to_string(), String::new()),
        None => (String::new(), String::new()),
    };
    let pilote = lu.hci.iter().find(|p| !p.is_empty()).cloned().unwrap_or(pilote_usb);
    Adaptateur { etat: etat.into(), nom, pilote, version: if lu.bluez { version_bt_de(&lu.show) } else { String::new() } }
}

fn lire_sys(chemin: &std::path::Path) -> String {
    std::fs::read_to_string(chemin).map(|t| t.trim().to_string()).unwrap_or_default()
}

fn nom_du_lien(chemin: &std::path::Path) -> String {
    std::fs::read_link(chemin)
        .ok()
        .and_then(|l| l.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_default()
}

fn lire_bt() -> LuBt {
    use std::path::Path;
    let mut lu = LuBt::default();
    if let Ok(d) = std::fs::read_dir("/sys/bus/usb/devices") {
        for e in d.flatten() {
            let nom = e.file_name().to_string_lossy().into_owned();
            let i = e.path();
            if !nom.contains(':') || lire_sys(&i.join("bInterfaceClass")) != "e0" || lire_sys(&i.join("bInterfaceSubClass")) != "01" || lire_sys(&i.join("bInterfaceProtocol")) != "01" {
                continue;
            }
            let parent = Path::new("/sys/bus/usb/devices").join(nom.split(':').next().unwrap_or(""));
            lu.usb.push((lire_sys(&parent.join("idVendor")), lire_sys(&parent.join("manufacturer")), lire_sys(&parent.join("product")), nom_du_lien(&i.join("driver"))));
        }
    }
    lu.usb.sort();
    if let Ok(d) = std::fs::read_dir("/sys/class/bluetooth") {
        for e in d.flatten() {
            // hci0:256 est une connexion, pas un contrôleur.
            if !e.file_name().to_string_lossy().contains(':') {
                lu.hci.push(nom_du_lien(&e.path().join("device/driver")));
            }
        }
    }
    if let Ok(d) = std::fs::read_dir("/sys/class/rfkill") {
        for e in d.flatten() {
            if lire_sys(&e.path().join("type")) == "bluetooth" {
                lu.rfkill.push((lire_sys(&e.path().join("soft")) == "1", lire_sys(&e.path().join("hard")) == "1"));
            }
        }
    }
    lu.service = texte(&avec_delai(5, "systemctl", &["is-active", "bluetooth"])).trim() == "active";
    // Sans contrôleur dans le noyau, BlueZ n'en verra pas : on ne lui demande
    // rien (il attendrait son délai — la leçon du 26 septembre).
    if !lu.hci.is_empty() && lu.service {
        let liste = bluetoothctl(8, &["list"]);
        lu.bluez = reussi(&liste) && !texte(&liste).trim().is_empty();
        if lu.bluez {
            lu.show = texte(&bluetoothctl(8, &["show"]));
        }
    }
    lu
}

#[tauri::command]
pub async fn connexions_bt_adaptateur() -> Adaptateur {
    adaptateur_de(&lire_bt())
}

/// Débloquer, installer le micrologiciel qui manque, recharger le pilote,
/// relancer le service : `grenos-bluetooth-pilote`, en administrateur.
/// `tous` : installer les micrologiciels de TOUS les fabricants (aucun
/// adaptateur reconnu, mais une clé est peut-être branchée).
#[tauri::command]
pub async fn connexions_bt_reparer(tous: bool) -> Result<String, String> {
    let mut c: Vec<String> = vec!["600".into()];
    c.extend(crate::systeme::privilegie());
    c.push("/usr/lib/grenos/grenos-bluetooth-pilote".into());
    if tous {
        c.push("tous".into());
    }
    let o = commande("timeout").args(&c).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    let derniere = |b: &[u8]| String::from_utf8_lossy(b).trim().lines().last().unwrap_or("").to_string();
    crate::systeme::dire(&format!("connexions : bluetooth pilote -> {}", if o.status.success() { "fait" } else { "refuse" }));
    if o.status.success() {
        Ok(derniere(&o.stdout))
    } else if o.status.code() == Some(126) {
        Err("Annulé : le mot de passe n'a pas été donné.".into())
    } else {
        let e = derniere(&o.stderr);
        Err(if e.is_empty() { "La réparation du Bluetooth a échoué.".into() } else { e })
    }
}

// ---- Le son d'un appareil Bluetooth connecté --------------------------------------
//
// 5 décembre, Grenofar : « sélectionner la sortie son connectée en
// Bluetooth ». Un casque connecté propose « Son ici » (la haute qualité,
// A2DP) et « Micro » (le profil casque-micro, HFP : le son passe en qualité
// téléphone, c'est le Bluetooth qui veut ça). PipeWire nomme la carte
// `bluez_card.AA_BB_…`, la sortie `bluez_output.AA_BB_…`, le micro
// `bluez_input.AA_BB_…`.

fn cle_bt(adresse: &str) -> String {
    adresse.replace(':', "_").to_lowercase()
}

/// La source (micro) d'un appareil : `bluez_input.AA_BB_….N`, ou
/// `bluez_input.AA:BB:…` — la source que WirePlumber 0.5 laisse en place
/// même en haute qualité, et qui passe d'elle-même en profil micro quand une
/// application écoute (vu le 5 décembre avec un casque OW810).
pub(crate) fn entree_bt_de(sources: &str, adresse: &str) -> Option<String> {
    let cle = format!("bluez_input.{}", cle_bt(adresse));
    sources
        .lines()
        .filter_map(|l| l.split('\t').nth(1).or_else(|| l.split_whitespace().nth(1)))
        .find(|nom| nom.to_lowercase().replace(':', "_").starts_with(&cle) && !nom.ends_with(".monitor"))
        .map(str::to_string)
}

/// La carte de l'appareil dans `pactl -f json list cards` : (nom, profil actif).
pub(crate) fn carte_bt_de(cartes: &serde_json::Value, adresse: &str) -> Option<(String, String)> {
    let cle = format!("bluez_card.{}", cle_bt(adresse));
    cartes.as_array()?.iter().find_map(|c| {
        let nom = c["name"].as_str()?;
        nom.to_lowercase().starts_with(&cle).then(|| (nom.to_string(), c["active_profile"].as_str().unwrap_or("").to_string()))
    })
}

/// Le meilleur profil disponible dont le nom commence par `prefixe`
/// (« a2dp-sink » ou « headset-head-unit »).
pub(crate) fn profil_bt_de(cartes: &serde_json::Value, adresse: &str, prefixe: &str) -> Option<String> {
    let cle = format!("bluez_card.{}", cle_bt(adresse));
    let carte = cartes.as_array()?.iter().find(|c| c["name"].as_str().map(|n| n.to_lowercase().starts_with(&cle)).unwrap_or(false))?;
    carte["profiles"]
        .as_object()?
        .iter()
        .filter(|(nom, p)| nom.starts_with(prefixe) && p["available"].as_bool().unwrap_or(true))
        .max_by_key(|(_, p)| p["priority"].as_u64().unwrap_or(0))
        .map(|(nom, _)| nom.clone())
}

fn cartes() -> serde_json::Value {
    serde_json::from_str(&pactl(&["-f", "json", "list", "cards"])).unwrap_or(serde_json::Value::Null)
}

/// « ici » (c'est la sortie / le micro utilisé), « dispo » (on peut le
/// choisir), ou vide.
fn etat_son(a: &mut Appareil, cartes: &serde_json::Value, sinks: &str, sources: &str, sortie: &str, entree: &str) {
    let carte = carte_bt_de(cartes, &a.adresse);
    let s = sortie_bt_de(sinks, &a.adresse);
    a.son = match (&s, &carte) {
        (Some(s), _) if s == sortie => "ici",
        (Some(_), _) | (None, Some(_)) => "dispo",
        _ => "",
    }
    .into();
    let e = entree_bt_de(sources, &a.adresse);
    a.micro = match e {
        Some(e) if e == entree => "ici".into(),
        Some(_) => "dispo".into(),
        None if profil_bt_de(cartes, &a.adresse, "headset-head-unit").is_some() => "dispo".into(),
        None => String::new(),
    };
}

/// Attendre que PipeWire crée le nœud (quelques secondes après un changement).
fn attendre_noeud(liste: &[&str], trouver: impl Fn(&str) -> Option<String>) -> Option<String> {
    for _ in 0..10 {
        if let Some(n) = trouver(&pactl(liste)) {
            return Some(n);
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    None
}

#[tauri::command]
pub async fn connexions_bt_sortie(adresse: String, nom: String) -> Result<String, String> {
    if !adresse_valide(&adresse) {
        return Err("Adresse Bluetooth invalide.".into());
    }
    let c = cartes();
    // En profil micro, la sortie existe mais en qualité téléphone : on
    // repasse en haute qualité.
    if let (Some((carte, actif)), Some(a2dp)) = (carte_bt_de(&c, &adresse), profil_bt_de(&c, &adresse, "a2dp-sink")) {
        if !actif.starts_with("a2dp-sink") {
            pactl(&["set-card-profile", &carte, &a2dp]);
            std::thread::sleep(Duration::from_secs(1));
        }
    }
    match attendre_noeud(&["list", "short", "sinks"], |s| sortie_bt_de(s, &adresse)) {
        Some(sortie) => {
            choisir_sortie(&sortie);
            crate::systeme::dire("connexions : bluetooth son ici");
            Ok(format!("Le son sort maintenant par {nom}."))
        }
        None => Err(format!("{nom} n'offre pas de sortie de son. Déconnecte-le puis reconnecte-le.")),
    }
}

#[tauri::command]
pub async fn connexions_bt_micro(adresse: String, nom: String) -> Result<String, String> {
    if !adresse_valide(&adresse) {
        return Err("Adresse Bluetooth invalide.".into());
    }
    let c = cartes();
    if entree_bt_de(&pactl(&["list", "short", "sources"]), &adresse).is_none() {
        match (carte_bt_de(&c, &adresse), profil_bt_de(&c, &adresse, "headset-head-unit")) {
            (Some((carte, _)), Some(hfp)) => {
                pactl(&["set-card-profile", &carte, &hfp]);
            }
            _ => return Err(format!("{nom} n'a pas de micro utilisable en Bluetooth.")),
        }
    }
    let Some(entree) = attendre_noeud(&["list", "short", "sources"], |s| entree_bt_de(s, &adresse)) else {
        return Err(format!("Le micro de {nom} n'a pas répondu. Déconnecte-le puis reconnecte-le."));
    };
    pactl(&["set-default-source", &entree]);
    for ligne in pactl(&["list", "short", "source-outputs"]).lines() {
        if let Some(index) = ligne.split_whitespace().next() {
            pactl(&["move-source-output", index, &entree]);
        }
    }
    // Le son du casque suit : en profil micro, c'est sa seule sortie.
    if let Some(sortie) = sortie_bt_de(&pactl(&["list", "short", "sinks"]), &adresse) {
        choisir_sortie(&sortie);
    }
    crate::systeme::dire("connexions : bluetooth micro ici");
    Ok(format!("Le micro de {nom} est utilisé. En mode micro, le Bluetooth transmet le son en qualité téléphone : « Son ici » revient à la haute qualité."))
}

#[cfg(test)]
mod essais {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn reseaux_tries_sans_doublon() {
        let connus = vec!["Voisin".to_string()];
        let r = reseaux_de(" :Voisin:40:WPA2\n*:Box\\:5G:72:WPA2\n :Voisin:30:WPA2\n :Cafe:90:\n :Libre:20:--\n ::10:\n", &connus);
        let noms: Vec<_> = r.iter().map(|r| r.nom.as_str()).collect();
        // Le réseau utilisé, puis ceux qu'on connaît, puis la force.
        assert_eq!(noms, ["Box:5G", "Voisin", "Cafe", "Libre"]);
        assert!(r[0].connecte && r[0].protege && !r[0].connu);
        assert!(r[1].connu);
        assert!(!r[2].protege);
        assert!(!r.iter().find(|x| x.nom == "Libre").unwrap().protege);
    }

    #[test]
    fn lien() {
        let l = lien_de("loopback:connected (externally):lo\nethernet:connected:Câble 1\n");
        assert!(l.connecte && l.par == "câble" && l.nom == "Câble 1");
        assert!(!lien_de("wifi:disconnected:\n").connecte);
    }

    #[test]
    fn le_wifi_utilise_meme_avec_le_cable() {
        assert_eq!(wifi_actif_de("no:Voisin\nyes:Maison\nno:\n"), "Maison");
        assert_eq!(wifi_actif_de("yes:Box\\:5G\n"), "Box:5G");
        assert_eq!(wifi_actif_de("no:Voisin\n"), "");
    }

    #[test]
    fn profils_wifi_seulement() {
        let n = noms_wifi_de("Wired connection 1:802-3-ethernet\nMaison:802-11-wireless\nlo:loopback\nBox\\:5G:802-11-wireless\n");
        assert_eq!(n, ["Maison", "Box:5G"]);
    }

    #[test]
    fn appareils_nommes_et_tries() {
        let liste = adresses_de("Device AA:BB:CC:DD:EE:FF JBL Flip 5\nDevice 11:22:33:44:55:66 11-22-33-44-55-66\nController 00:00:00:00:00:00 x\nDevice zz pas une adresse\n");
        assert_eq!(liste.len(), 2);
        let enceinte = appareil_de("AA:BB:CC:DD:EE:FF", "JBL Flip 5", "Device AA:BB:CC:DD:EE:FF (public)\n\tName: JBL Flip 5\n\tAlias: JBL Flip 5\n\tIcon: audio-card\n\tPaired: no\n\tConnected: no\n");
        assert_eq!(enceinte.genre, "audio");
        let anonyme = appareil_de("11:22:33:44:55:66", "11-22-33-44-55-66", "\tAlias: 11-22-33-44-55-66\n\tPaired: no\n");
        let clavier = appareil_de("12:34:56:78:9A:BC", "", "\tName: K380\n\tAlias: Clavier salon\n\tIcon: input-keyboard\n\tPaired: yes\n\tConnected: yes\n");
        assert_eq!((clavier.nom.as_str(), clavier.genre.as_str()), ("Clavier salon", "clavier"));
        let casque = appareil_de("98:76:54:32:10:FE", "Casque", "\tName: Casque\n\tPaired: yes\n\tUUID: Audio Sink (0000110b-0000-1000-8000-00805f9b34fb)\n");
        assert_eq!(casque.genre, "audio");
        let vus = a_montrer(vec![anonyme.clone(), enceinte, clavier, casque]);
        let noms: Vec<_> = vus.iter().map(|a| a.nom.as_str()).collect();
        // L'appareil sans nom disparaît ; connecté, associé (le son d'abord), puis le reste.
        assert_eq!(noms, ["Clavier salon", "Casque", "JBL Flip 5"]);
        // Associé mais sans nom : il reste, sous un nom lisible.
        let associe = Appareil { apparie: true, ..anonyme };
        assert_eq!(a_montrer(vec![associe])[0].nom, "Appareil sans nom");
    }

    #[test]
    fn sans_nom_reconnu() {
        assert!(sans_nom("AA-BB-CC-DD-EE-FF", "aa:bb:cc:dd:ee:ff"));
        assert!(sans_nom("  ", "AA:BB:CC:DD:EE:FF"));
        assert!(!sans_nom("JBL", "AA:BB:CC:DD:EE:FF"));
    }

    #[test]
    fn sortie_d_une_enceinte() {
        let s = "36\talsa_output.usb-casque.analog-stereo\tPipeWire\ts16le 2ch 48000Hz\tRUNNING\n61\tbluez_output.AA_BB_CC_DD_EE_FF.1\tPipeWire\ts16le 2ch 48000Hz\tSUSPENDED\n";
        assert_eq!(sortie_bt_de(s, "AA:BB:CC:DD:EE:FF").as_deref(), Some("bluez_output.AA_BB_CC_DD_EE_FF.1"));
        assert_eq!(sortie_bt_de(s, "11:22:33:44:55:66"), None);
    }

    #[test]
    fn adaptateur_dit_ce_qu_il_est_et_pourquoi_il_ne_marche_pas() {
        let realtek = ("0bda".to_string(), "Realtek".to_string(), "Bluetooth Radio".to_string(), "btusb".to_string());
        let marche = LuBt { usb: vec![realtek.clone()], hci: vec!["btusb".into()], rfkill: vec![(false, false)], service: true, bluez: true, show: "Controller E8:00:00:00:00:01 (public)\n\tVersion: 0x0c (12)\n".into() };
        assert_eq!(adaptateur_de(&marche), Adaptateur { etat: "marche".into(), nom: "Realtek Bluetooth Radio".into(), pilote: "btusb".into(), version: "5.3".into() });
        // La touche avion passe avant tout le reste, puis le blocage logiciel.
        assert_eq!(adaptateur_de(&LuBt { rfkill: vec![(true, true)], ..LuBt { usb: vec![realtek.clone()], ..Default::default() } }).etat, "coupe");
        assert_eq!(adaptateur_de(&LuBt { rfkill: vec![(true, false)], bluez: true, ..Default::default() }).etat, "bloque");
        // Le matériel est là, BlueZ ne le voit pas : service arrêté, ou pilote.
        let sans_pilote = LuBt { usb: vec![("0cf3".into(), String::new(), String::new(), String::new())], service: true, ..Default::default() };
        let a = adaptateur_de(&sans_pilote);
        assert_eq!((a.etat.as_str(), a.nom.as_str(), a.pilote.as_str(), a.version.as_str()), ("pilote", "Qualcomm Atheros Bluetooth", "", ""));
        assert_eq!(adaptateur_de(&LuBt { service: false, ..sans_pilote }).etat, "service");
        assert_eq!(adaptateur_de(&LuBt { hci: vec!["hci_uart".into()], service: true, bluez: true, ..Default::default() }).nom, "Adaptateur Bluetooth intégré");
        assert_eq!(adaptateur_de(&LuBt::default()), Adaptateur { etat: "absent".into(), ..Default::default() });
        // Un produit qui porte déjà le nom de son fabricant n'est pas doublé.
        let intel = LuBt { usb: vec![("8087".into(), "Intel Corp.".into(), "Intel Wireless Bluetooth".into(), "btusb".into())], ..Default::default() };
        assert_eq!(adaptateur_de(&intel).nom, "Intel Wireless Bluetooth");
        assert_eq!(version_bt_de("\tVersion: 0x09 (9)\n"), "5.0");
        assert_eq!(version_bt_de("rien"), "");
    }

    #[test]
    fn formes_des_appareils_audio() {
        assert_eq!(forme_de("audio-headset"), "casque");
        assert_eq!(forme_de("audio-headphones"), "casque");
        assert_eq!(forme_de("audio-card"), "enceinte");
        assert_eq!(forme_de("audio-input-microphone"), "micro");
        assert_eq!(forme_de("input-gaming"), "");
        let casque = appareil_de("98:76:54:32:10:FE", "Casque", "\tName: Casque\n\tIcon: audio-headset\n");
        assert_eq!((casque.genre.as_str(), casque.forme.as_str()), ("audio", "casque"));
    }

    // `pactl -f json list cards` d'un casque connecté (PipeWire 1.4), réduit.
    const CARTES: &str = r#"[{"name":"alsa_card.pci-0000_00_1f.3","active_profile":"output:analog-stereo","profiles":{}},
      {"name":"bluez_card.98_76_54_32_10_FE","active_profile":"a2dp-sink","profiles":{
        "off":{"priority":0,"available":true},
        "a2dp-sink-sbc":{"priority":18,"available":true},
        "a2dp-sink":{"priority":19,"available":true},
        "headset-head-unit-cvsd":{"priority":1,"available":true},
        "headset-head-unit":{"priority":3,"available":true},
        "headset-head-unit-msbc":{"priority":2,"available":false}}}]"#;

    #[test]
    fn son_et_micro_d_un_casque() {
        let c: serde_json::Value = serde_json::from_str(CARTES).unwrap();
        let ad = "98:76:54:32:10:FE";
        assert_eq!(carte_bt_de(&c, ad), Some(("bluez_card.98_76_54_32_10_FE".into(), "a2dp-sink".into())));
        assert_eq!(profil_bt_de(&c, ad, "a2dp-sink").as_deref(), Some("a2dp-sink"));
        // Le meilleur profil micro DISPONIBLE (msbc ne l'est pas).
        assert_eq!(profil_bt_de(&c, ad, "headset-head-unit").as_deref(), Some("headset-head-unit"));
        assert_eq!(carte_bt_de(&c, "AA:BB:CC:DD:EE:FF"), None);
        let sinks = "36\talsa_output.usb-casque.analog-stereo\tPipeWire\n70\tbluez_output.98_76_54_32_10_FE.1\tPipeWire\n";
        let sources = "71\tbluez_output.98_76_54_32_10_FE.1.monitor\tPipeWire\n";
        let mut a = Appareil { adresse: ad.into(), connecte: true, genre: "audio".into(), ..Default::default() };
        etat_son(&mut a, &c, sinks, sources, "bluez_output.98_76_54_32_10_FE.1", "alsa_input.x");
        assert_eq!((a.son.as_str(), a.micro.as_str()), ("ici", "dispo"));
        // En profil micro : la source existe, et c'est elle qui est utilisée.
        let sources = "72\tbluez_input.98_76_54_32_10_FE.0\tPipeWire\n";
        assert_eq!(entree_bt_de(sources, ad).as_deref(), Some("bluez_input.98_76_54_32_10_FE.0"));
        etat_son(&mut a, &c, sinks, sources, "alsa_output.usb-casque.analog-stereo", "bluez_input.98_76_54_32_10_FE.0");
        assert_eq!((a.son.as_str(), a.micro.as_str()), ("dispo", "ici"));
        // WirePlumber 0.5 : la source porte l'adresse avec ses « : ».
        let sources = "12915\tbluez_input.98:76:54:32:10:FE\tPipeWire\tfloat32le 1ch 48000Hz\tSUSPENDED\n";
        etat_son(&mut a, &c, sinks, sources, "bluez_output.98_76_54_32_10_FE.1", "bluez_input.98:76:54:32:10:FE");
        assert_eq!((a.son.as_str(), a.micro.as_str()), ("ici", "ici"));
        // Une enceinte sans micro ni carte connue : rien à proposer pour le micro.
        let mut e = Appareil { adresse: "AA:BB:CC:DD:EE:FF".into(), ..Default::default() };
        etat_son(&mut e, &c, sinks, "", "", "");
        assert_eq!((e.son.as_str(), e.micro.as_str()), ("", ""));
    }

    #[test]
    fn adresses() {
        assert!(adresse_valide("AA:bb:01:23:45:67"));
        assert!(!adresse_valide("AA:bb:01:23:45"));
        assert!(!adresse_valide("--help"));
    }

    #[test]
    fn refus_traduits() {
        assert_eq!(refus("Error: Secrets were required, but not provided."), "Ce réseau demande un mot de passe.");
        assert_eq!(refus("802-11-wireless-security.psk: property is invalid"), "Mot de passe refusé.");
        assert_eq!(refus("Error: No network with SSID 'X' found."), "Ce réseau n'est plus à portée.");
        assert_eq!(refus("Error: Connection activation failed: The Wi-Fi network could not be found."), "Ce réseau n'est plus à portée.");
        assert_eq!(refus(""), "La connexion a échoué.");
    }

    // ---- Avec de faux nmcli, bluetoothctl et pactl ----------------------------
    //
    // Pas de Wi-Fi ni de Bluetooth dans la CI : les faux programmes répondent
    // comme les vrais (sorties relevées chez Grenofar le 27 novembre) et
    // notent chaque appel. On vérifie CE QUI EST DEMANDÉ au système.

    const FAUX_NMCLI: &str = r#"#!/bin/sh
echo "nmcli $*" >> "$JOURNAL"
case "$*" in
  "-t -f NAME,TYPE connection show") printf 'Wired connection 1:802-3-ethernet\nMaison:802-11-wireless\nVieux réseau:802-11-wireless\n' ;;
  "-g 802-11-wireless.ssid connection show id Maison") echo "Maison" ;;
  "-g 802-11-wireless.ssid connection show id Vieux réseau") echo "Ancienne Box" ;;
  "--wait 45 connection up id Maison")
    [ -f "$ICI/bon" ] && exit 0
    echo "Error: Connection activation failed: Secrets were required, but not provided." >&2; exit 4 ;;
  "--ask device wifi connect Maison")
    # Comme le vrai 1.52 : une question, et la même encore si c'est refusé.
    printf "Push of the WPS button on the router or a password is required to access the wireless network 'Maison'.\nPassword (802-11-wireless-security.psk): "
    IFS= read -r mot
    if [ "$mot" = 'b$n "é' ]; then touch "$ICI/bon"; echo "Device 'wlan0' successfully activated."; exit 0; fi
    printf "Passwords or encryption keys are required to access the wireless network 'Maison'.\nPassword (802-11-wireless-security.psk): "
    exec sleep 60 ;;
  "--ask device wifi connect Lycee")
    printf "Username (802-1x.identity): "
    IFS= read -r mot; echo "DONNE $mot" >> "$JOURNAL"; exec sleep 60 ;;
  "--ask device wifi connect Neuve")
    # WPA3, mauvais mot de passe : la box se tait.
    printf "Password (802-11-wireless-security.psk): "; IFS= read -r mot
    echo "Error: Connection activation failed: The Wi-Fi network could not be found." >&2; exit 4 ;;
  "connection delete id "*) echo "Connection successfully deleted." ;;
  *) exit 0 ;;
esac
"#;

    const FAUX_BLUETOOTHCTL: &str = r#"#!/bin/sh
echo "bluetoothctl $*" >> "$JOURNAL"
case "$*" in
  "devices") printf 'Device AA:BB:CC:DD:EE:FF JBL Flip 5\nDevice 11:22:33:44:55:66 11-22-33-44-55-66\n' ;;
  "info AA:BB:CC:DD:EE:FF")
    printf '\tName: JBL Flip 5\n\tAlias: JBL Flip 5\n\tIcon: audio-card\n'
    if [ -f "$ICI/associe" ]; then echo "	Paired: yes"; else echo "	Paired: no"; fi
    if [ -f "$ICI/connecte" ]; then echo "	Connected: yes"; else echo "	Connected: no"; fi ;;
  "info 11:22:33:44:55:66") printf '\tAlias: 11-22-33-44-55-66\n\tPaired: no\n\tConnected: no\n' ;;
  "--timeout 40 scan on") echo recherche >> "$ICI/recherches"; sleep 30 ;;
  "pair AA:BB:CC:DD:EE:FF") [ -f "$ICI/recherches" ] || { echo "Device AA:BB:CC:DD:EE:FF not available"; exit 1; }; touch "$ICI/associe"; echo "Pairing successful" ;;
  "connect AA:BB:CC:DD:EE:FF") touch "$ICI/connecte"; echo "Connection successful" ;;
  "remove AA:BB:CC:DD:EE:FF") rm -f "$ICI/associe" "$ICI/connecte"; echo "Device has been removed" ;;
  *) exit 0 ;;
esac
"#;

    const FAUX_PACTL: &str = r#"#!/bin/sh
echo "pactl $*" >> "$JOURNAL"
case "$*" in
  "list short sinks")
    printf '36\talsa_output.usb-casque.analog-stereo\tPipeWire\ts16le 2ch 48000Hz\tRUNNING\n'
    [ -f "$ICI/connecte" ] && printf '61\tbluez_output.AA_BB_CC_DD_EE_FF.1\tPipeWire\ts16le 2ch 48000Hz\tSUSPENDED\n' ;;
  "list short sink-inputs") printf '85\t36\t84\tPipeWire\tfloat32le 2ch 48000Hz\n' ;;
  "list short sources") [ -f "$ICI/hfp" ] && printf '72\tbluez_input.AA_BB_CC_DD_EE_FF.0\tPipeWire\ts16le 1ch 16000Hz\tSUSPENDED\n' ;;
  "list short source-outputs") printf '90\t59\t89\tPipeWire\tfloat32le 1ch 48000Hz\n' ;;
  "-f json list cards")
    [ -f "$ICI/connecte" ] || { echo '[]'; exit 0; }
    if [ -f "$ICI/hfp" ]; then p=headset-head-unit; else p=a2dp-sink; fi
    echo '[{"name":"bluez_card.AA_BB_CC_DD_EE_FF","active_profile":"'$p'","profiles":{"a2dp-sink":{"priority":19,"available":true},"headset-head-unit":{"priority":3,"available":true}}}]' ;;
  "set-card-profile bluez_card.AA_BB_CC_DD_EE_FF headset-head-unit") touch "$ICI/hfp" ;;
  "set-card-profile bluez_card.AA_BB_CC_DD_EE_FF a2dp-sink") rm -f "$ICI/hfp" ;;
  "set-default-sink "*) echo "${2}" > "$ICI/defaut" ;;
  "get-default-sink") cat "$ICI/defaut" 2>/dev/null ;;
  *) exit 0 ;;
esac
"#;

    fn bac_a_sable() -> (std::path::PathBuf, std::path::PathBuf) {
        let ici = std::env::temp_dir().join(format!("grenos-connexions-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&ici);
        std::fs::create_dir_all(&ici).unwrap();
        for (nom, contenu) in [("nmcli", FAUX_NMCLI), ("bluetoothctl", FAUX_BLUETOOTHCTL), ("pactl", FAUX_PACTL)] {
            let f = ici.join(nom);
            std::fs::write(&f, contenu.replace("$ICI", &ici.to_string_lossy()).replace("$JOURNAL", &ici.join("journal").to_string_lossy())).unwrap();
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let chemin = format!("{}:{}", ici.display(), std::env::var("PATH").unwrap_or_default());
        CHEMIN.with(|c| *c.borrow_mut() = Some(chemin));
        (ici.clone(), ici.join("journal"))
    }

    fn journal(j: &std::path::Path) -> Vec<String> {
        std::fs::read_to_string(j).unwrap_or_default().lines().map(str::to_string).collect()
    }

    fn attendre<F: std::future::Future>(f: F) -> F::Output {
        tauri::async_runtime::block_on(f)
    }

    #[test]
    fn wifi_mot_de_passe_enregistre_puis_redemande() {
        let (ici, j) = bac_a_sable();
        // Le mot de passe enregistré : pas de question, le profil est ouvert.
        assert!(attendre(connexions_wifi_connu("Maison".into())));
        assert!(!attendre(connexions_wifi_connu("Voisin".into())));
        // … et il est faux : l'erreur revient, la page redemandera.
        let e = attendre(connexions_wifi_connecter("Maison".into(), String::new())).unwrap_err();
        assert_eq!(e, "Ce réseau demande un mot de passe.");
        assert!(journal(&j).contains(&"nmcli --wait 45 connection up id Maison".to_string()));
        // Un mauvais mot de passe : refusé, dit en français.
        let debut = std::time::Instant::now();
        let e = attendre(connexions_wifi_connecter("Maison".into(), "faux".into())).unwrap_err();
        assert_eq!(e, "Mot de passe refusé.");
        assert!(debut.elapsed() < Duration::from_secs(20), "refusé tout de suite, pas après une minute");
        // Avant (le profil d'avant) ET après (celui qui vient d'échouer).
        assert_eq!(journal(&j).iter().filter(|l| *l == "nmcli connection delete id Maison").count(), 2);
        let e = attendre(connexions_wifi_connecter("Neuve".into(), "faux".into())).unwrap_err();
        assert!(e.contains("vérifie le mot de passe"), "{e}");
        // Un réseau d'entreprise : le mot de passe ne part pas comme identifiant.
        let e = attendre(connexions_wifi_connecter("Lycee".into(), "secret".into())).unwrap_err();
        assert!(e.contains("identifiant"), "{e}");
        assert!(!journal(&j).iter().any(|l| l.contains("secret")));
        // Le bon : l'ancien profil est supprimé AVANT, puis la connexion.
        std::fs::remove_file(&j).unwrap();
        let ok = attendre(connexions_wifi_connecter("Maison".into(), "b$n \"é".into())).unwrap();
        assert_eq!(ok, "Connecté à Maison.");
        let appels = journal(&j);
        // Le mot de passe n'est dans AUCUNE ligne de commande.
        assert!(!appels.iter().any(|l| l.contains("b$n") || l.contains("password")), "{appels:?}");
        // Une deuxième ligne répondrait à une autre question : rien n'est lancé.
        assert!(attendre(connexions_wifi_connecter("Maison".into(), "a\nb".into())).is_err());
        assert_eq!(journal(&j).len(), appels.len());
        let supprime = appels.iter().position(|l| l == "nmcli connection delete id Maison").expect("ancien profil supprimé");
        let connecte = appels.iter().position(|l| l == "nmcli --ask device wifi connect Maison").expect("connexion");
        assert!(supprime < connecte, "{appels:?}");
        // Et ensuite, sans rien redemander.
        assert!(attendre(connexions_wifi_connecter("Maison".into(), String::new())).is_ok());
        let _ = std::fs::remove_dir_all(ici);
    }

    /// Avec le vrai nmcli et un vrai NetworkManager, dans une machine d'essai
    /// aux radios simulées : WIFI=<réseau> MOT=<mot de passe> … --ignored.
    #[test]
    #[ignore]
    fn wifi_reel() {
        let v = |n: &str| std::env::var(n).unwrap_or_default();
        println!("REPONSE {:?}", attendre(connexions_wifi_connecter(v("WIFI"), v("MOT"))));
    }

    #[test]
    fn wifi_oublier_par_le_nom_du_reseau() {
        let (ici, j) = bac_a_sable();
        // Le profil « Vieux réseau » porte le SSID « Ancienne Box ».
        assert_eq!(attendre(connexions_wifi_enregistres()), ["Ancienne Box", "Maison"]);
        let ok = attendre(connexions_wifi_oublier("Ancienne Box".into())).unwrap();
        assert_eq!(ok, "Ancienne Box est oublié : son mot de passe est effacé.");
        assert!(journal(&j).contains(&"nmcli connection delete id Vieux réseau".to_string()));
        assert!(attendre(connexions_wifi_oublier("Inconnu".into())).is_err());
        let _ = std::fs::remove_dir_all(ici);
    }

    #[test]
    fn bluetooth_enceinte_associee_et_choisie() {
        let (ici, j) = bac_a_sable();
        let liste = attendre(connexions_bt_liste());
        assert_eq!(liste.len(), 1, "l'appareil sans nom n'est pas montré : {liste:?}");
        assert_eq!((liste[0].nom.as_str(), liste[0].genre.as_str(), liste[0].apparie), ("JBL Flip 5", "audio", false));
        // Associer : la recherche tourne PENDANT l'association.
        let ok = attendre(connexions_bt_lier("AA:BB:CC:DD:EE:FF".into(), "JBL Flip 5".into())).unwrap();
        assert_eq!(ok, "Connecté à JBL Flip 5 : le son sort maintenant par là.");
        let appels = journal(&j);
        let ordre = |l: &str| appels.iter().position(|x| x == l).unwrap_or_else(|| panic!("{l} absent : {appels:?}"));
        assert!(ordre("bluetoothctl --timeout 40 scan on") < ordre("bluetoothctl pair AA:BB:CC:DD:EE:FF"));
        assert!(ordre("bluetoothctl pair AA:BB:CC:DD:EE:FF") < ordre("bluetoothctl connect AA:BB:CC:DD:EE:FF"));
        // Le son passe sur l'enceinte, et ce qui jouait la suit.
        assert!(appels.contains(&"pactl set-default-sink bluez_output.AA_BB_CC_DD_EE_FF.1".to_string()));
        assert!(appels.contains(&"pactl move-sink-input 85 bluez_output.AA_BB_CC_DD_EE_FF.1".to_string()));
        // La liste le dit : le son sort ici, le micro peut être choisi.
        let liste = attendre(connexions_bt_liste());
        assert_eq!((liste[0].son.as_str(), liste[0].micro.as_str(), liste[0].forme.as_str()), ("ici", "dispo", "enceinte"));
        // « Micro » : profil casque-micro, puis le micro et ce qui l'écoute.
        std::fs::remove_file(&j).unwrap();
        attendre(connexions_bt_micro("AA:BB:CC:DD:EE:FF".into(), "JBL Flip 5".into())).unwrap();
        let appels = journal(&j);
        let ordre = |l: &str| appels.iter().position(|x| x == l).unwrap_or_else(|| panic!("{l} absent : {appels:?}"));
        assert!(ordre("pactl set-card-profile bluez_card.AA_BB_CC_DD_EE_FF headset-head-unit") < ordre("pactl set-default-source bluez_input.AA_BB_CC_DD_EE_FF.0"));
        assert!(appels.contains(&"pactl move-source-output 90 bluez_input.AA_BB_CC_DD_EE_FF.0".to_string()));
        // « Son ici » : retour en haute qualité.
        std::fs::remove_file(&j).unwrap();
        assert_eq!(attendre(connexions_bt_sortie("AA:BB:CC:DD:EE:FF".into(), "JBL Flip 5".into())).unwrap(), "Le son sort maintenant par JBL Flip 5.");
        let appels = journal(&j);
        assert!(appels.contains(&"pactl set-card-profile bluez_card.AA_BB_CC_DD_EE_FF a2dp-sink".to_string()), "{appels:?}");
        assert!(attendre(connexions_bt_micro("--help".into(), "x".into())).is_err());
        // Oublier, puis on n'accepte qu'une adresse.
        assert_eq!(attendre(connexions_bt_oublier("AA:BB:CC:DD:EE:FF".into(), "JBL Flip 5".into())).unwrap(), "JBL Flip 5 est oublié.");
        assert!(attendre(connexions_bt_oublier("--help".into(), "x".into())).is_err());
        let _ = std::fs::remove_dir_all(ici);
    }
}
