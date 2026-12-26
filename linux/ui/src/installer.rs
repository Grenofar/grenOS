//! Installer (ou mettre à jour) une application : Flathub ou les dépôts Debian.
//!
//! La fenêtre « Installation de … » de GrenPlace et de Jeux (Python), en une
//! seule pour les deux le 18 novembre : une barre, une phrase, le détail
//! complet pour qui veut le lire. Les commandes sont celles du Python, au mot
//! près — `flatpak install -y --noninteractive flathub <id>`, ou `apt-get
//! install -y <paquet>` par sudo/pkexec.
//!
//! L'identifiant passe la même règle que dans le magasin (IDENTIFIANT_SAIN) :
//! un catalogue empoisonné ne peut pas glisser une option ou un `;` jusqu'à
//! la ligne de commande.

use crate::systeme::{dire, privilegie};
use serde::Serialize;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use tauri::{Emitter, Manager};

const PAQUET: &str = "/usr/lib/grenos/grenos-paquet";

/// `^[A-Za-z0-9][A-Za-z0-9._+-]*$`, comme `IDENTIFIANT_SAIN` de grenplace.
pub fn identifiant_sain(id: &str) -> bool {
    let mut c = id.chars();
    matches!(c.next(), Some(p) if p.is_ascii_alphanumeric())
        && c.all(|x| x.is_ascii_alphanumeric() || "._+-".contains(x))
}

#[derive(Serialize, Clone)]
struct Avance {
    cle: String,
    /// De 0 à 100, ou absent quand la ligne ne dit pas où l'on en est.
    part: Option<u32>,
    ligne: Option<String>,
    texte: Option<String>,
    fin: bool,
    bien: bool,
}

/// Le premier « NN% » d'une ligne.
pub(crate) fn pour_cent(texte: &str) -> Option<u32> {
    let i = texte.find('%')?;
    // La fin du dernier caractère qui n'est pas un chiffre — PAS « j + 1 » :
    // ce caractère peut tenir sur plusieurs octets (la barre « ██42% » de
    // flatpak), et couper au milieu fait paniquer Rust. Trouvé par le fuzzing
    // (aleatoire.rs) le 18 novembre.
    let debut = texte[..i].char_indices().rev().find(|(_, c)| !c.is_ascii_digit()).map(|(j, c)| j + c.len_utf8()).unwrap_or(0);
    texte[debut..i].parse().ok().filter(|p| *p <= 100)
}

pub(crate) fn etape(ligne: &str) -> bool {
    ["Unpacking", "Dépaquetage", "Setting up", "Paramétrage", "Installing"].iter().any(|d| ligne.starts_with(d))
}

/// Lance une commande et rapporte chaque ligne (flatpak réécrit la sienne
/// avec \r : on découpe sur les deux). Rend le code de sortie.
fn courir(programme: &str, arguments: &[&str], mut ligne: impl FnMut(&str)) -> bool {
    let Ok(mut enfant) = Command::new(programme)
        .args(arguments)
        .env("DEBIAN_FRONTEND", "noninteractive")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    else {
        ligne(&format!("{programme} : introuvable"));
        return false;
    };
    // stderr dans un fil : un tube d'erreurs plein bloquerait le programme.
    let erreurs = enfant.stderr.take().map(|mut e| {
        std::thread::spawn(move || {
            let mut t = String::new();
            let _ = e.read_to_string(&mut t);
            t
        })
    });
    if let Some(mut sortie) = enfant.stdout.take() {
        // En OCTETS jusqu'à la fin de la ligne (23 décembre) : décodée par
        // morceaux de 1 024, une lettre accentuée à cheval sur deux lectures
        // devenait deux « � » dans le détail.
        let mut tampon = [0u8; 1024];
        let mut courante: Vec<u8> = Vec::new();
        let mut rendre = |octets: &mut Vec<u8>| {
            let texte = String::from_utf8_lossy(octets);
            if !texte.trim().is_empty() {
                ligne(texte.trim_end());
            }
            octets.clear();
        };
        while let Ok(n) = sortie.read(&mut tampon) {
            if n == 0 {
                break;
            }
            for &o in &tampon[..n] {
                if o == b'\r' || o == b'\n' {
                    rendre(&mut courante);
                } else {
                    courante.push(o);
                }
            }
        }
        rendre(&mut courante);
    }
    if let Some(Ok(t)) = erreurs.map(|f| f.join()) {
        for l in t.lines().filter(|l| !l.trim().is_empty()) {
            ligne(l);
        }
    }
    enfant.wait().map(|s| s.success()).unwrap_or(false)
}

// ---- La file (26 décembre) ----------------------------------------------------------
//
// Grenofar : « la possibilité d'installer plusieurs applis en même temps ». Une
// installation ouvrait une fenêtre qu'il fallait fermer avant la suivante, et
// deux fenêtres (GrenPlace et Jeux) se marchaient dessus : apt n'accepte qu'un
// programme à la fois, le second échouait aussitôt.
//
// On en demande donc autant qu'on veut, et elles se font L'UNE APRÈS L'AUTRE.
// La file est ici et non dans la page : fermer GrenPlace n'arrête rien, et la
// rouvrir montre où on en est.

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Tache {
    cle: String,
    nom: String,
    source: String,
    identifiant: String,
    mise_a_jour: bool,
    /// attente | cours | fait | echec
    etat: &'static str,
    part: u32,
    texte: String,
    detail: String,
}

#[derive(Default)]
struct File {
    taches: Vec<Tache>,
    /// Un fil s'en occupe déjà.
    tourne: bool,
}

/// Ce qu'on garde du détail d'une installation, et des installations finies.
const DETAIL_MAX: usize = 40_000;
const FINIES_MAX: usize = 30;

impl File {
    fn finie(t: &Tache) -> bool {
        t.etat == "fait" || t.etat == "echec"
    }

    /// Rend combien passent avant elle, et s'il faut lancer un fil.
    fn ajouter(&mut self, t: Tache) -> Result<(usize, bool), String> {
        let memes = |a: &Tache| a.source == t.source && a.identifiant == t.identifiant;
        if self.taches.iter().any(|a| memes(a) && !Self::finie(a)) {
            return Err(format!("{} est déjà dans la file.", t.nom));
        }
        // Un nouvel essai remplace l'ancien résultat.
        self.taches.retain(|a| !memes(a));
        let avant = self.taches.iter().filter(|a| !Self::finie(a)).count();
        let trop = self.taches.iter().filter(|a| Self::finie(a)).count().saturating_sub(FINIES_MAX);
        let mut a_oter = trop;
        self.taches.retain(|a| !(Self::finie(a) && a_oter > 0 && { a_oter -= 1; true }));
        self.taches.push(t);
        Ok((avant, !std::mem::replace(&mut self.tourne, true)))
    }

    /// La suivante, ou rien : et alors le fil s'arrête. Les deux sous le même
    /// verrou, sinon une demande arrivée entre les deux attendrait toujours.
    fn suivante(&mut self) -> Option<Tache> {
        let t = self.taches.iter_mut().find(|t| t.etat == "attente");
        match t {
            Some(t) => {
                t.etat = "cours";
                Some(t.clone())
            }
            None => {
                self.tourne = false;
                None
            }
        }
    }

    /// Seulement ce qui attend : couper apt au milieu casse des paquets.
    fn retirer(&mut self, cle: &str) -> bool {
        let n = self.taches.len();
        self.taches.retain(|t| !(t.cle == cle && t.etat == "attente"));
        self.taches.len() < n
    }

    fn noter(&mut self, a: &Avance) {
        let Some(t) = self.taches.iter_mut().find(|t| t.cle == a.cle) else { return };
        if let Some(p) = a.part {
            t.part = p;
        }
        if let Some(x) = &a.texte {
            t.texte = x.clone();
        }
        if let Some(l) = &a.ligne {
            if t.detail.len() < DETAIL_MAX {
                t.detail.push_str(l);
                t.detail.push('\n');
            }
        }
        if a.fin {
            t.etat = if a.bien { "fait" } else { "echec" };
        }
    }
}

static FILE: Mutex<File> = Mutex::new(File { taches: Vec::new(), tourne: false });

fn file() -> std::sync::MutexGuard<'static, File> {
    FILE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Quelque chose s'installe, ou attend son tour.
pub fn occupe() -> bool {
    file().tourne
}

/// Noter, puis le dire à toutes les fenêtres.
fn emettre(app: &tauri::AppHandle, a: Avance) {
    file().noter(&a);
    let _ = app.emit("installation", a);
}

#[tauri::command]
pub fn installer(app: tauri::AppHandle, cle: String, nom: String, source: String, identifiant: String, mise_a_jour: bool) -> Result<(), String> {
    if !identifiant_sain(&identifiant) || !(source == "flatpak" || source == "apt") {
        return Err("Cette fiche n'est pas installable : identifiant ou source refusés.".into());
    }
    let tache = Tache { cle: cle.clone(), nom, source, identifiant, mise_a_jour, etat: "attente", part: 0, texte: "En attente".into(), detail: String::new() };
    let (avant, lancer) = file().ajouter(tache)?;
    if lancer {
        std::thread::spawn(move || derouler(app));
    } else {
        let texte = format!("En attente : {avant} installation{} avant celle-ci.", if avant > 1 { "s" } else { "" });
        emettre(&app, Avance { cle, part: None, ligne: None, texte: Some(texte), fin: false, bien: false });
    }
    Ok(())
}

/// La file telle qu'elle est : ce que GrenPlace montre en s'ouvrant.
#[tauri::command]
pub fn installations() -> Vec<Tache> {
    file().taches.clone()
}

#[tauri::command]
pub fn installation_retirer(app: tauri::AppHandle, cle: String) -> Result<(), String> {
    if !file().retirer(&cle) {
        return Err("Elle a déjà commencé : grenOS la laisse finir, l'arrêter au milieu casserait des paquets.".into());
    }
    let _ = app.emit("installation", Avance { cle, part: None, ligne: None, texte: Some("Retirée de la file.".into()), fin: true, bien: false });
    Ok(())
}

/// Oublier celles qui sont finies.
#[tauri::command]
pub fn installations_ranger() {
    file().taches.retain(|t| !File::finie(t));
}

fn bilan(faites: usize, ratees: usize) -> String {
    let s = |n: usize| if n > 1 { "s" } else { "" };
    match (faites, ratees) {
        (f, 0) => format!("{f} applications sont prêtes."),
        (0, r) => format!("{r} installation{} n'ont pas abouti. GrenPlace dit pourquoi.", s(r)),
        (f, r) => format!("{f} application{} prête{}, {r} n'{} pas abouti. GrenPlace dit pourquoi.", s(f), s(f), if r > 1 { "ont" } else { "a" }),
    }
}

/// Le fil qui vide la file.
fn derouler(app: tauri::AppHandle) {
    let (mut faites, mut ratees) = (0, 0);
    loop {
        // Le verrou se rend ici : l'installation en a besoin pour se noter.
        let suivante = file().suivante();
        let Some(t) = suivante else { break };
        // Une panique ne doit pas laisser les suivantes en attente pour toujours.
        let bien = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| executer(&app, &t))).unwrap_or_else(|_| {
            emettre(&app, Avance { cle: t.cle.clone(), part: Some(100), ligne: None, texte: Some("L'installation s'est arrêtée.".into()), fin: true, bien: false });
            false
        });
        if bien { faites += 1 } else { ratees += 1 }
    }
    if faites + ratees > 1 {
        let _ = crate::systeme::detacher("notify-send", &["--app-name=GrenPlace", "--icon=grenplace", "--", "GrenPlace a fini", &bilan(faites, ratees)]);
    }
    // Sans résident, plus de fenêtre et plus rien à faire : on s'en va (main.rs
    // a gardé le programme en vie pour la file).
    if !crate::RESIDENT.load(std::sync::atomic::Ordering::SeqCst) && app.webview_windows().is_empty() {
        app.exit(0);
    }
}

fn executer(app: &tauri::AppHandle, t: &Tache) -> bool {
    let Tache { cle, nom, source, identifiant, mise_a_jour, .. } = t;
    let mise_a_jour = *mise_a_jour;
    let avance = |part: Option<u32>, ligne: Option<String>, texte: Option<String>| Avance {
        cle: cle.clone(), part, ligne, texte, fin: false, bien: false,
    };
    emettre(app, avance(Some(2), None, Some(if mise_a_jour { "Téléchargement et mise à jour…" } else { "Téléchargement et installation…" }.into())));
    let mut faits = 0u32;
    // Ce qu'un script demande de faire ensuite (grenos-a-faire: …) : le
    // code d'inscription de la clé des pilotes, avec le Secure Boot. Il
    // finit dans la phrase de fin, pas perdu dans le détail.
    let a_faire = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
    let a_faire_note = a_faire.clone();
    let mut suivre = |l: &str| {
        if let Some(reste) = l.trim().strip_prefix("grenos-a-faire:") {
            *a_faire_note.borrow_mut() = reste.trim().to_string();
        }
        let part = if let Some(p) = pour_cent(l) {
            Some(p)
        } else if etape(l) {
            faits += 1;
            Some((15 + faits * 100 / 30).min(95))
        } else {
            None
        };
        emettre(app, avance(part, Some(l.to_string()), None));
    };
    let bien = if source == "flatpak" {
        courir("flatpak", &["remote-add", "--if-not-exists", "flathub", "https://dl.flathub.org/repo/flathub.flatpakrepo"], &mut suivre);
        if mise_a_jour {
            courir("flatpak", &["update", "-y", "--noninteractive", identifiant], &mut suivre)
        } else {
            courir("flatpak", &["install", "-y", "--noninteractive", "flathub", identifiant], &mut suivre)
        }
    } else {
        // UN SEUL programme en administrateur (23 décembre), donc une seule
        // demande de mot de passe : dépôt de l'éditeur, lecture des dépôts,
        // installation, vérification d'un pilote. Voir grenos-paquet.
        let p = privilegie();
        let mut commande: Vec<&str> = p[1..].iter().map(String::as_str).collect();
        commande.extend([PAQUET, if mise_a_jour { "mettre-a-jour" } else { "installer" }, identifiant.as_str()]);
        courir(&p[0], &commande, &mut suivre)
    };
    let ensuite = a_faire.borrow().clone();
    let texte = match (bien, mise_a_jour) {
        (true, _) if !ensuite.is_empty() => format!("{nom} est installé. {ensuite}"),
        (true, true) => format!("{nom} est à jour."),
        (true, false) => format!("{nom} est installé. Il est dans le menu."),
        (false, true) => "La mise à jour s'est arrêtée. Le détail est ci-dessous.".into(),
        (false, false) => "L'installation s'est arrêtée. Le détail est ci-dessous.".into(),
    };
    dire(&format!("installation : {identifiant} {}", if bien { "ok" } else { "echec" }));
    emettre(app, Avance { cle: cle.clone(), part: Some(100), ligne: None, texte: Some(texte), fin: true, bien });
    bien
}

/// Cette application est-elle déjà là ? (`flatpak info`, ou dpkg.)
pub fn installe(source: &str, identifiant: &str) -> bool {
    if !identifiant_sain(identifiant) {
        return false;
    }
    if source == "flatpak" {
        crate::systeme::reussit("flatpak", &["info", identifiant])
    } else {
        crate::systeme::sortie("dpkg-query", &["-W", "-f=${Status}", identifiant]).starts_with("install ok")
    }
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn identifiants() {
        assert!(identifiant_sain("com.valvesoftware.Steam"));
        assert!(identifiant_sain("g++"));
        assert!(identifiant_sain("nvidia-driver"));
        assert!(!identifiant_sain("-y"));
        assert!(!identifiant_sain("a;rm"));
        assert!(!identifiant_sain(""));
        assert!(!identifiant_sain("a b"));
    }

    fn tache(cle: &str, identifiant: &str) -> Tache {
        Tache { cle: cle.into(), nom: identifiant.into(), source: "apt".into(), identifiant: identifiant.into(), mise_a_jour: false, etat: "attente", part: 0, texte: String::new(), detail: String::new() }
    }

    fn fin(cle: &str, bien: bool) -> Avance {
        Avance { cle: cle.into(), part: Some(100), ligne: None, texte: None, fin: true, bien }
    }

    #[test]
    fn la_file_une_par_une() {
        let mut f = File::default();
        // La première lance le fil, les autres attendent.
        assert_eq!(f.ajouter(tache("1", "gimp")), Ok((0, true)));
        assert_eq!(f.ajouter(tache("2", "vlc")), Ok((1, false)));
        assert_eq!(f.ajouter(tache("3", "kdenlive")), Ok((2, false)));
        assert!(f.ajouter(tache("4", "vlc")).is_err(), "deux fois la même");
        assert_eq!(f.suivante().unwrap().cle, "1");
        // On retire ce qui attend, jamais ce qui a commencé.
        assert!(!f.retirer("1") && f.retirer("2") && !f.retirer("2"));
        f.noter(&fin("1", false));
        // Un échec n'arrête pas la suite.
        assert_eq!(f.suivante().unwrap().cle, "3");
        f.noter(&fin("3", true));
        assert_eq!((f.suivante(), f.tourne), (None, false));
        // Réessayer remplace le résultat d'avant, et relance un fil.
        assert_eq!(f.ajouter(tache("5", "gimp")), Ok((0, true)));
        assert_eq!(f.taches.iter().map(|t| (t.cle.as_str(), t.etat)).collect::<Vec<_>>(), [("3", "fait"), ("5", "attente")]);
    }

    #[test]
    fn la_file_ne_grossit_pas() {
        let mut f = File::default();
        for i in 0..100 {
            f.ajouter(tache(&i.to_string(), &format!("p{i}"))).unwrap();
            f.suivante().unwrap();
            for _ in 0..3 {
                f.noter(&Avance { cle: i.to_string(), part: None, ligne: Some("é".repeat(DETAIL_MAX)), texte: None, fin: false, bien: false });
            }
            f.noter(&fin(&i.to_string(), true));
        }
        assert!(f.taches.len() <= FINIES_MAX + 1);
        assert!(f.taches.iter().all(|t| t.detail.len() < DETAIL_MAX * 3));
        assert_eq!(f.taches.last().unwrap().cle, "99");
    }

    #[test]
    fn le_bilan() {
        assert_eq!(bilan(3, 0), "3 applications sont prêtes.");
        assert_eq!(bilan(2, 1), "2 applications prêtes, 1 n'a pas abouti. GrenPlace dit pourquoi.");
    }

    #[test]
    fn avance_lue() {
        assert_eq!(pour_cent("Installing 3/7… ████  42%  1.2 MB/s"), Some(42));
        assert_eq!(pour_cent("rien"), None);
        assert!(etape("Setting up firefox-esr (128.0)"));
        assert!(!etape("Get:1 http://deb.debian.org"));
    }
}
