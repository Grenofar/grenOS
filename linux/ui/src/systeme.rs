//! Ce que toutes les fenêtres partagent : parler au port série, lancer une
//! commande, lire un fichier, et les préférences de la personne.

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

/// Une ligne sur le port série : c'est par là que la CI nous regarde.
///
/// Les phrases sont reprises MOT POUR MOT de l'assistant Python : la machine
/// d'intégration attend « premier : ecran … », « nom choisi », etc. En changer
/// une seule lettre ferait échouer l'essai pour une raison qui n'a rien à voir
/// avec grenOS.
///
/// En root (l'assistant, avant le bureau), on écrit sur le port. Dans la
/// session, le compte n'a PAS le droit d'y écrire (pas dans `dialout`) : on
/// dépose un billet dans /tmp/grenos-billets, que `grenos-preuve` (root)
/// relaie — exactement ce que fait `grenos-dire`. Jusqu'au 18 novembre, les
/// fenêtres grenos-ui ouvertes dans la session ne disaient donc RIEN à la CI.
pub fn dire(texte: &str) {
    eprintln!("grenos-ui: {texte}");
    if let Ok(mut port) = fs::OpenOptions::new().write(true).open("/dev/ttyS0") {
        let _ = writeln!(port, "grenos: {texte}");
        return;
    }
    deposer_billet(texte);
}

#[cfg(unix)]
fn deposer_billet(texte: &str) {
    use std::os::unix::fs::{FileTypeExt, PermissionsExt};
    // Sans port série, personne ne relèvera le billet : on n'en dépose pas.
    match fs::metadata("/dev/ttyS0") {
        Ok(m) if m.file_type().is_char_device() => {}
        _ => return,
    }
    // Ni une fois grenos-preuve parti, un quart d'heure après le démarrage.
    if std::path::Path::new("/run/grenos/billets-fermes").exists() {
        return;
    }
    let boite = std::path::Path::new("/tmp/grenos-billets");
    if fs::create_dir_all(boite).is_err() {
        return;
    }
    let _ = fs::set_permissions(boite, fs::Permissions::from_mode(0o1777));
    use std::sync::atomic::{AtomicU32, Ordering};
    static NUMERO: AtomicU32 = AtomicU32::new(0);
    let secondes = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // Numéro sur six chiffres : le relais lit les billets dans l'ordre
    // alphabétique, et « 10 » passerait avant « 2 ». Écrit sous un nom caché
    // puis renommé : le relais (qui ignore les noms en « . ») ne lit jamais
    // un billet à moitié écrit.
    let nom = format!("{secondes}-{}-{:06}", std::process::id(), NUMERO.fetch_add(1, Ordering::SeqCst));
    let cache = boite.join(format!(".{nom}"));
    use std::os::unix::fs::OpenOptionsExt;
    let ecrit = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&cache)
        .and_then(|mut f| writeln!(f, "{texte}"));
    if ecrit.is_ok() {
        let _ = fs::rename(&cache, boite.join(nom));
    }
}

#[cfg(not(unix))]
fn deposer_billet(_texte: &str) {}

pub fn lancer(programme: &str, arguments: &[&str]) -> Option<Output> {
    Command::new(programme)
        .args(arguments)
        .stdin(Stdio::null())
        .output()
        .ok()
}

pub fn reussit(programme: &str, arguments: &[&str]) -> bool {
    lancer(programme, arguments).map(|s| s.status.success()).unwrap_or(false)
}

pub fn sortie(programme: &str, arguments: &[&str]) -> String {
    lancer(programme, arguments)
        .map(|s| String::from_utf8_lossy(&s.stdout).into_owned())
        .unwrap_or_default()
}

/// Le système tourne depuis la clé (ou l'image), pas depuis un disque installé.
pub fn sur_cle() -> bool {
    lire("/proc/cmdline").split_whitespace().any(|m| m == "boot=live")
}

pub fn lire(chemin: &str) -> String {
    fs::read_to_string(chemin).unwrap_or_default()
}

/// Avec sudo quand il ne demande rien (le cas tant qu'aucun mot de passe
/// n'est défini), pkexec sinon — exactement la règle de `maj.py`.
pub fn privilegie() -> Vec<String> {
    if reussit("sudo", &["-n", "true"]) {
        vec!["sudo".into(), "-n".into()]
    } else {
        vec!["pkexec".into()]
    }
}

/// Avant d'écrire par-dessus un JSON qu'on n'a pas su lire : le mettre de
/// côté, à côté (`agenda.json.illisible`). Un fichier abîmé (coupure, disque
/// plein) se lisait comme un fichier vide, et le premier ajout l'effaçait avec
/// tout ce qu'on aurait pu y récupérer (23 décembre).
pub fn garder_si_illisible(fichier: &std::path::Path) -> Result<(), String> {
    let octets = match fs::read(fichier) {
        Ok(o) => o,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("Ce fichier ne peut pas être lu, rien n'est écrit : {e}")),
    };
    if octets.is_empty() || serde_json::from_slice::<serde_json::Value>(&octets).is_ok() {
        return Ok(());
    }
    let mut cote = fichier.as_os_str().to_owned();
    cote.push(".illisible");
    let cote = PathBuf::from(cote);
    // Le premier mis de côté est le bon : on ne le remplace pas.
    if cote.exists() { Ok(()) } else { fs::rename(fichier, &cote).map_err(|e| e.to_string()) }
}

/// Le fichier d'un réglage dans ~/.config/grenos.
pub fn chemin_reglage(nom: &str) -> PathBuf {
    dossier_reglages().join(nom)
}

pub fn dossier_reglages() -> PathBuf {
    let maison = std::env::var("HOME").unwrap_or_else(|_| "/root".into());
    PathBuf::from(maison).join(".config").join("grenos")
}

/// Les préférences visuelles de la personne, lues par CHAQUE fenêtre.
///
/// Les mêmes fichiers que `grenosui.py` : une personnalisation faite ici se
/// voit aussi dans les applications Python qui n'ont pas encore migré.
#[derive(serde::Serialize)]
pub struct Apparence {
    pub theme: String,
    pub accent: String,
    pub effets: String,
}

pub fn apparence() -> Apparence {
    let base = dossier_reglages();
    let lu = |nom: &str, defaut: &str| {
        let v = fs::read_to_string(base.join(nom)).unwrap_or_default();
        let v = v.trim();
        if v.is_empty() { defaut.to_string() } else { v.to_string() }
    };
    Apparence {
        theme: lu("theme", "auto"),
        accent: lu("accent", "violet"),
        effets: lu("effets", "equilibres"),
    }
}

pub fn ecrire_reglage(nom: &str, valeur: &str) -> Result<(), String> {
    let base = dossier_reglages();
    fs::create_dir_all(&base).map_err(|e| e.to_string())?;
    fs::write(base.join(nom), format!("{valeur}\n")).map_err(|e| e.to_string())
}

/// WebKitGTK sur une machine sans carte 3D.
///
/// Le mode composité demande OpenGL ; sans accélération, il passe par
/// llvmpipe et coûte plus cher que le rendu logiciel direct. Le rendu par
/// DMA-BUF, lui, laisse une fenêtre blanche sur plusieurs cartes virtuelles.
/// On ne force rien si la personne (ou un essai) a déjà choisi.
///
/// SUR UNE VRAIE CARTE, LE RENDU PAR LA CARTE (23 novembre). Grenofar :
/// « quand je scroll dans GrenLaunch, c'est à 20 frames ». Le mode composité
/// était coupé PARTOUT : chaque image d'un défilement plein écran, vignettes
/// comprises, était peinte par le processeur — une vingtaine par seconde sur
/// un écran 300 Hz. Avec un pilote de vraie carte (NVIDIA officiel, AMD,
/// Intel), WebKit dessine par OpenGL et suit l'écran. `nouveau` reste au
/// rendu logiciel : son OpenGL sur les RTX 50 est encore trop jeune (voir
/// grenos-session, le compositeur).
pub fn preparer_webkit() {
    let mut reglages = vec![("WEBKIT_DISABLE_DMABUF_RENDERER", "1")];
    if !carte_acceleree() {
        reglages.push(("WEBKIT_DISABLE_COMPOSITING_MODE", "1"));
    }
    for (cle, valeur) in reglages {
        if std::env::var_os(cle).is_none() {
            std::env::set_var(cle, valeur);
        }
    }
}

/// Un pilote de carte graphique dont l'OpenGL est matériel et éprouvé.
/// Une machine virtuelle n'en a pas (virtio_gpu, vmwgfx, qxl, bochs).
pub fn carte_acceleree() -> bool {
    let Ok(cartes) = fs::read_dir("/sys/class/drm") else { return false };
    cartes.flatten().any(|c| {
        let nom = c.file_name();
        let nom = nom.to_string_lossy();
        if !nom.starts_with("card") || nom.contains('-') {
            return false;
        }
        fs::read_link(c.path().join("device/driver"))
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .map(|pilote| pilote_accelere(&pilote))
            .unwrap_or(false)
    })
}

pub fn pilote_accelere(pilote: &str) -> bool {
    matches!(pilote, "nvidia" | "amdgpu" | "radeon" | "i915" | "xe")
}

/// UN SEUL PROCESSUS POUR TOUTES LES FENÊTRES.
///
/// C'est ce qui rend Tauri moins gourmand que nos programmes Python et non
/// plus : chaque `grenos-ui <page>` lancé alors qu'un autre tourne déjà
/// envoie le nom de la page par une prise Unix et s'arrête aussitôt. La
/// fenêtre s'ouvre dans le processus existant, qui partage son moteur web.
#[cfg(unix)]
pub mod instance {
    use std::io::{Read, Write};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::PathBuf;
    use tauri::AppHandle;

    fn chemin() -> PathBuf {
        match std::env::var("XDG_RUNTIME_DIR") {
            Ok(d) if !d.is_empty() => PathBuf::from(d).join("grenos-ui.sock"),
            _ => {
                let qui = std::env::var("USER").unwrap_or_else(|_| "inconnu".into());
                PathBuf::from(format!("/tmp/grenos-ui-{qui}.sock"))
            }
        }
    }

    /// Vrai si une instance tournait et a pris la demande.
    pub fn transmettre(page: &str) -> bool {
        match UnixStream::connect(chemin()) {
            Ok(mut prise) => prise.write_all(page.as_bytes()).is_ok(),
            Err(_) => false,
        }
    }

    pub fn ecouter(app: AppHandle) {
        let chemin = chemin();
        // Une prise restée d'un processus mort : personne n'y répond plus.
        let _ = std::fs::remove_file(&chemin);
        let Ok(ecoute) = UnixListener::bind(&chemin) else { return };
        std::thread::spawn(move || {
            for prise in ecoute.incoming().flatten() {
                // Un nom de page tient en un instant. Sans limite, un programme
                // relié puis figé empêchait TOUTE fenêtre de s'ouvrir ensuite.
                let _ = prise.set_read_timeout(Some(std::time::Duration::from_secs(2)));
                let mut page = String::new();
                if prise.take(4096).read_to_string(&mut page).is_ok() {
                    let page = page.trim().to_string();
                    if page.is_empty() {
                        continue;
                    }
                    let poignee = app.clone();
                    let _ = app.run_on_main_thread(move || {
                        let _ = crate::ouvrir(&poignee, &page);
                    });
                }
            }
        });
    }
}

#[cfg(not(unix))]
pub mod instance {
    pub fn transmettre(_page: &str) -> bool { false }
    pub fn ecouter(_app: tauri::AppHandle) {}
}

/// Lance un programme détaché : s'il meurt, la fenêtre survit, et s'il dure,
/// il ne garde pas grenos-ui comme parent attentif (`start_new_session` de
/// `grenosui.lancer`).
pub fn detacher(programme: &str, arguments: &[&str]) -> Result<(), String> {
    let mut c = Command::new(programme);
    c.args(arguments).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    let mut enfant = c.spawn().map_err(|e| format!("{programme} : {e}"))?;
    // Ramassé quand il se ferme : grenos-ui reste ouvert toute la session, et
    // chaque application lancée y laissait un processus zombie (25 décembre).
    std::thread::spawn(move || {
        let _ = enfant.wait();
    });
    Ok(())
}

/// Ce qu'une page a le droit d'ouvrir par `ouvrir_programme` : des
/// applications, jamais une commande libre. Une page compromise ne peut rien
/// lancer de plus qu'un clic dans le menu.
pub const PROGRAMMES: &[&str] = &[
    "grenplace", "grenlaunch", "grenos-jeux", "grenos-connexions", "grenos-parametres",
    "grenos-maj", "grenos-fichiers", "grenos-taches", "grenos-son", "grenos-hub",
    "grenos-perf", "grenos-secours", "grenos-bienvenue", "grenos-arret",
    "firefox-esr", "x-terminal-emulator", "installer", "pavucontrol", "nm-connection-editor", "arandr", "grenos-disposer-ecrans", "gnome-disks", "gparted", "gufw", "grenrecovery", "flatseal",
];

#[tauri::command]
pub fn ouvrir_programme(nom: String) -> Result<(), String> {
    if !PROGRAMMES.contains(&nom.as_str()) {
        return Err(format!("« {nom} » n'est pas une application de grenOS"));
    }
    if nom == "installer" {
        // Par le lanceur : il ouvre notre installateur (22 novembre), ou
        // Calamares avec --secours, disques refermés d'abord (21 novembre).
        return detacher("grenos-installer", &[]);
    }
    if nom == "flatseal" {
        // Les permissions des applications (26 décembre) : un Flatpak, donc
        // sans commande à son nom.
        return detacher("flatpak", &["run", "com.github.tchx84.Flatseal"]);
    }
    detacher(&nom, &[])
}

/// Le nom choisi au premier démarrage, comme `grenosui.identite()`.
pub fn identite() -> std::collections::HashMap<String, String> {
    let mut v = std::collections::HashMap::new();
    v.insert("login".to_string(), std::env::var("USER").unwrap_or_else(|_| "grenos".into()));
    v.insert("nom".to_string(), String::new());
    v.insert("machine".to_string(), "grenos".to_string());
    for ligne in lire("/etc/grenos/identite").lines() {
        if let Some((cle, valeur)) = ligne.trim().split_once('=') {
            v.insert(cle.trim().to_string(), valeur.trim().to_string());
        }
    }
    v
}

/// « login@machine », comme `grenosui.adresse()`.
pub fn adresse() -> String {
    let i = identite();
    format!("{}@{}", i["login"], i["machine"])
}
