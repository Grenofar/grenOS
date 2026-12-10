//! Le compte de la personne au premier démarrage : le nom, le renommage du
//! compte du live, qui ouvre la session (porté de l'assistant Python, puis
//! de grenos-ui ; en commun le 9 décembre). Partagé par grenos-ui (la page
//! « premier ») et par le secours GTK de linux/natif (grenos-premier), qui
//! prend la main si l'interface web ne s'affiche pas.
//!
//! CE CODE EST LE SEUL DONT UNE PANNE EMPÊCHE D'ENTRER DANS LA MACHINE : le
//! renommage du compte est porté ligne pour ligne, et si le renommage
//! échoue, on garde l'ancien compte plutôt que d'ouvrir une session vers un
//! compte qui n'existe pas.

use serde::{Deserialize, Serialize};
use std::fs;
use std::process::{Command, Stdio};

fn reussit(programme: &str, arguments: &[&str]) -> bool {
    Command::new(programme).args(arguments).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

fn sortie(programme: &str, arguments: &[&str]) -> String {
    Command::new(programme).args(arguments).stderr(Stdio::null()).output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}

pub const IDENTITE: &str = "/etc/grenos/identite";
pub const REGLAGES: &str = "/etc/grenos/premier-choix";
pub const MACHINE: &str = "grenos";
pub const FILE_DES_TRAVAUX: &str = "/usr/lib/grenos/grenos-au-prochain-demarrage";
pub const PRET: &str = "/run/grenos/premier-ui-pret";
pub const RESERVES: &[&str] = &[
    "root", "daemon", "bin", "sys", "sync", "nobody", "systemd", "lightdm",
    "messagebus", "grenos", "admin", "user", "live",
];

static DONNEES_JSON: &str = include_str!("../../config/includes.chroot/usr/share/grenos/premier.json");

#[derive(Deserialize, Serialize, Clone)]
pub struct Ecran { pub cle: String, pub titre: String, pub parcours: Vec<String> }
#[derive(Deserialize, Serialize, Clone)]
pub struct Usage { pub cle: String, pub titre: String, pub note: String, pub paquets: Vec<String> }
#[derive(Deserialize, Serialize, Clone)]
pub struct Clavier { pub nom: String, pub disposition: String, pub variante: String, pub fuseau: String }
#[derive(Deserialize, Serialize, Clone)]
pub struct Donnees { pub ecrans: Vec<Ecran>, pub usages: Vec<Usage>, pub claviers: Vec<Clavier> }

pub fn donnees() -> Donnees {
    serde_json::from_str(DONNEES_JSON).expect("premier.json est vérifié à la compilation par les essais")
}

// ------------------------------------------------------------------ le nom

fn sans_accent(c: char) -> &'static str {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' => "a",
        'ç' | 'ć' | 'č' => "c",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ę' | 'ě' => "e",
        'ì' | 'í' | 'î' | 'ï' | 'ī' => "i",
        'ñ' | 'ń' | 'ň' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' => "o",
        'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' => "u",
        'ý' | 'ÿ' => "y",
        'ś' | 'š' => "s",
        'ź' | 'ż' | 'ž' => "z",
        'œ' => "oe",
        'æ' => "ae",
        'ß' => "ss",
        _ => "",
    }
}

/// Le nom affiché, tel qu'il peut entrer dans /etc/grenos/identite (une
/// ligne `nom=…`) et dans le champ GECOS de `usermod -c` (audit de sécurité du
/// 3 décembre 2026) : sans caractère de contrôle — un retour à la ligne y
/// ajoutait des lignes au fichier —, sans « : » ni « , » ni « = », ni « < » « > »,
/// et au plus 64 caractères.
pub fn nom_affiche_sur(texte: &str) -> String {
    let propre: String = texte
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, ':' | ',' | '=' | '<' | '>' | '\\' | '"' | '`' | '$'))
        .take(64)
        .collect();
    propre.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// « Léa Martin » → « lea-martin ». Un compte Unix n'a ni accent ni espace.
pub fn en_login(texte: &str) -> String {
    let mut propre = String::new();
    for c in texte.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' {
            propre.push(c);
        } else if c == ' ' {
            propre.push('-');
        } else {
            propre.push_str(sans_accent(c));
        }
    }
    let propre = propre.trim_matches('-');
    propre.chars().take(31).collect::<String>().trim_end_matches('-').to_string()
}

pub fn existe(login: &str) -> bool {
    reussit("getent", &["passwd", login])
}

/// Ce qui cloche dans le nom lui-même (sans regarder cette machine) : la
/// règle que l'installateur partage avec l'assistant.
pub fn probleme_de_forme(login: &str) -> Option<&'static str> {
    if login.is_empty() {
        return Some("Un nom, avec au moins une lettre.");
    }
    if !login.chars().next().map(|c| c.is_ascii_alphabetic()).unwrap_or(false) {
        return Some("Un nom commence par une lettre.");
    }
    if RESERVES.contains(&login) {
        return Some("Ce nom est déjà pris par le système, choisis-en un autre.");
    }
    None
}

pub fn probleme(login: &str) -> Option<&'static str> {
    if let Some(souci) = probleme_de_forme(login) {
        return Some(souci);
    }
    if existe(login) {
        return Some("Ce compte existe déjà sur cette machine.");
    }
    None
}

pub fn compte_actuel() -> String {
    sortie("getent", &["passwd", "1000"]).split(':').next().unwrap_or("").trim().to_string()
}

// ------------------------------------------------- ce que l'installateur a posé

pub const PREINSTALLATION: &str = "/etc/grenos/preinstallation";

/// Compte, clavier et fuseau choisis dans l'installateur (22 novembre) : le
/// compte existe déjà, avec son mot de passe. L'assistant ne les redemande
/// pas, et surtout ne passe pas par `appliquer`, qui finit par `passwd -d`.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Preinstalle {
    pub login: String,
    pub nom: String,
    pub clavier: String,
    pub variante: String,
    pub fuseau: String,
}

pub fn preinstallation_de(texte: &str) -> Option<Preinstalle> {
    let v = |cle: &str| {
        texte
            .lines()
            .filter_map(|l| l.trim().split_once('='))
            .find(|(c, _)| *c == cle)
            .map(|(_, v)| v.trim().to_string())
            .unwrap_or_default()
    };
    let login = v("login");
    let forme = login.starts_with(|c: char| c.is_ascii_lowercase())
        && login.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    forme.then(|| Preinstalle {
        nom: if v("nom").is_empty() { login.clone() } else { v("nom") },
        clavier: v("clavier"),
        variante: v("variante"),
        fuseau: v("fuseau"),
        login,
    })
}

pub fn preinstalle() -> Option<Preinstalle> {
    preinstallation_de(&fs::read_to_string(PREINSTALLATION).ok()?).filter(|p| existe(&p.login))
}

/// Rien à renommer, rien à effacer : il reste à dire qui habite ici.
pub fn reprendre(p: &Preinstalle, dire: &dyn Fn(&str)) -> Result<String, String> {
    fs::write(
        IDENTITE,
        format!(
            "# Qui habite cette machine. Écrit une seule fois, au premier démarrage.\n\
             login={}\nnom={}\nmachine={MACHINE}\nclavier={}\nvariante={}\nfuseau={}\n",
            p.login, p.nom, p.clavier, p.variante, p.fuseau
        ),
    )
    .map_err(|e| format!("La configuration n'a pas pu être gardée : {e}"))?;
    dire("premier : compte, clavier et fuseau repris de l installation");
    Ok(p.login.clone())
}

// ---------------------------------------------------------- l'application

pub fn ouverture(login: &str) {
    let lignes = format!(
        "# Écrit par grenOS. LightDM lit lightdm.conf en dernier.\n\
         [Seat:*]\nuser-session=grenos\ngreeter-session=lightdm-gtk-greeter\n\
         greeter-hide-users=false\n\
         autologin-user={login}\nautologin-user-timeout=0\nautologin-session=grenos\n"
    );
    let _ = fs::create_dir_all("/etc/lightdm/lightdm.conf.d");
    for chemin in ["/etc/lightdm/lightdm.conf", "/etc/lightdm/lightdm.conf.d/60-grenos.conf"] {
        let _ = fs::write(chemin, &lignes);
    }
}

pub fn ecrire_clavier(disposition: &str, variante: &str) {
    let contenu = format!(
        "# Écrit par grenOS, au premier démarrage.\nXKBMODEL=\"pc105\"\n\
         XKBLAYOUT=\"{disposition}\"\nXKBVARIANT=\"{variante}\"\nXKBOPTIONS=\"\"\nBACKSPACE=\"guess\"\n"
    );
    let _ = fs::write("/etc/default/keyboard", contenu);
}

/// Renomme le compte, écrit qui habite ici, et rend le nom retenu.
/// Porté de `grenos-premier` (Python) sans changer l'ordre des gestes.
pub fn appliquer(login: &str, affiche: &str, clavier: &Clavier, dire: &dyn Fn(&str)) -> String {
    ecrire_clavier(&clavier.disposition, &clavier.variante);
    let _ = Command::new("timedatectl").args(["set-timezone", &clavier.fuseau]).output();

    let ancien = compte_actuel();
    let mut login = login.to_string();
    if !ancien.is_empty() && ancien != login {
        let maison = format!("/home/{login}");
        let _ = Command::new("usermod").args(["-l", &login, "-d", &maison, "-m", &ancien]).status();
        let _ = Command::new("groupmod").args(["-n", &login, &ancien]).status();
    }
    if !existe(&login) {
        dire(&format!("le compte n'a pas pu etre renomme, on garde {ancien}"));
        login = if ancien.is_empty() { "grenos".into() } else { ancien };
    }
    let _ = Command::new("usermod").args(["-c", affiche, &login]).status();

    let _ = fs::create_dir_all("/etc/grenos");
    let _ = fs::write(
        IDENTITE,
        format!(
            "# Qui habite cette machine. Écrit une seule fois, au premier démarrage.\n\
             login={login}\nnom={affiche}\nmachine={MACHINE}\n\
             clavier={}\nvariante={}\nfuseau={}\n",
            clavier.disposition, clavier.variante, clavier.fuseau
        ),
    );

    ouverture(&login);
    let sudoers = "/etc/sudoers.d/grenos-identite";
    if fs::write(sudoers, format!("{login} ALL=(ALL) NOPASSWD: ALL\n")).is_ok() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(sudoers, fs::Permissions::from_mode(0o440));
        }
    }
    let _ = Command::new("passwd").args(["-d", &login]).output();
    // Le groupe que polkit lit (audit du 3 décembre 2026).
    let _ = Command::new("/usr/lib/grenos/grenos-sans-mdp").status();
    login
}

