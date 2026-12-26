//! GrenServeurs : gérer ses serveurs, ou que ce PC en soit un. On choisit à la
//! première ouverture, et on change quand on veut.
//!
//! Il n'y a presque rien ici : tout le travail est dans `grenserveur`
//! (../outils), le même code que la commande. Cette fenêtre ne sait donc rien
//! faire que le terminal ne sache faire aussi.
#![cfg_attr(windows, windows_subsystem = "windows")]

use grenserveur::gestion::{self, Liens, Serveur};
use grenserveur::reunion::{self, Voulu};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_dialog::DialogExt;

/// Les connexions ouvertes : une par serveur, pour toute la fenêtre.
static LIENS: LazyLock<Liens> = LazyLock::new(Liens::default);
/// Les commandes et transferts en route : tant qu'il y en a, on ne raccroche pas.
static EN_COURS: AtomicUsize = AtomicUsize::new(0);
/// L'attente d'un PC par « Être un serveur ». Lâcher ce bout l'arrête.
static ATTENTE: Mutex<Option<ChildStdin>> = Mutex::new(None);

type Rep<T> = Result<T, String>;

/// Loin du fil de la fenêtre : une réponse qui tarde ne la fige jamais.
async fn ailleurs<T: Send + 'static>(f: impl FnOnce() -> Rep<T> + Send + 'static) -> Rep<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

struct EnCours;
impl EnCours {
    fn nouveau() -> Self {
        EN_COURS.fetch_add(1, Ordering::SeqCst);
        EnCours
    }
}
impl Drop for EnCours {
    fn drop(&mut self) {
        EN_COURS.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Ce que la personne a choisi : « gerer », « hote », ou rien encore.
fn role() -> String {
    if std::env::args().any(|a| a == "--hote") {
        return "hote".into();
    }
    grenserveur::commun::lire(gestion::dossier().join("role")).trim().to_string()
}

#[tauri::command]
fn choisir(role: String) -> Rep<()> {
    if !["gerer", "hote"].contains(&role.as_str()) {
        return Err("rôle inconnu".into());
    }
    grenserveur::commun::ecrire(gestion::dossier().join("role"), &role, false).map_err(|e| e.to_string())
}

/// Son choix, et les couleurs choisies dans les Paramètres de grenOS.
#[tauri::command]
fn depart() -> Value {
    let base = grenserveur::commun::maison().join(".config/grenos");
    let lu = |nom: &str, defaut: &str| {
        let v = grenserveur::commun::lire(base.join(nom)).trim().to_string();
        if v.is_empty() { defaut.to_string() } else { v }
    };
    json!({
        "role": role(), "windows": cfg!(windows), "admin": administrateur(), "version": grenserveur::VERSION,
        "theme": lu("theme", "auto"), "accent": lu("accent", "violet"), "effets": lu("effets", "equilibres"),
    })
}

// ---- Gérer ------------------------------------------------------------------------

/// Ce que la page a besoin de savoir d'un serveur.
fn fiche(s: &Serveur) -> Value {
    json!({"id": s.id, "nom": s.nom, "adresse": s.adresse, "port": s.port, "windows": s.systeme == "windows"})
}

#[tauri::command]
fn serveurs() -> Vec<Value> {
    gestion::liste().iter().map(fiche).collect()
}

#[tauri::command]
async fn ma_cle() -> Rep<String> {
    ailleurs(gestion::ma_cle).await
}

#[tauri::command]
async fn ajouter(code: String, lien: String, adresse: String) -> Rep<Value> {
    ailleurs(move || {
        let a = adresse.trim();
        // « maison.exemple.fr:2222 » : un port, comme partout ailleurs.
        let (a, port) = match a.rsplit_once(':') {
            Some((h, p)) if !h.contains(':') => (h, Some(p.parse().map_err(|_| "Après les deux-points, il faut un numéro de port.")?)),
            _ => (a, None),
        };
        let s = if lien.trim().is_empty() {
            // L'adresse et son port mènent ici à l'attente du code.
            gestion::ajouter_par_code(&code, Some(adresse.trim()).filter(|x| !x.is_empty()), None)?
        } else {
            gestion::ajouter_par_lien(&lien, a, port)?
        };
        LIENS.fermer(&s.id);
        Ok(fiche(&s))
    }).await
}

#[tauri::command]
async fn modifier(id: String, nom: Option<String>, adresse: Option<String>, port: Option<u16>) -> Rep<Value> {
    ailleurs(move || {
        let s = gestion::modifier(&id, nom.as_deref(), adresse.as_deref(), port)?;
        if adresse.is_some() || port.is_some() {
            LIENS.fermer(&id);
        }
        Ok(fiche(&s))
    }).await
}

#[tauri::command]
async fn retirer(id: String) -> Rep<()> {
    ailleurs(move || {
        LIENS.fermer(&id);
        gestion::retirer(&id)
    }).await
}

#[tauri::command]
async fn retrouver(id: String) -> Rep<Value> {
    ailleurs(move || {
        let s = gestion::retrouver(&id)?;
        LIENS.fermer(&id);
        Ok(fiche(&s))
    }).await
}

#[tauri::command]
async fn demander(id: String, op: String, args: Value) -> Rep<Value> {
    ailleurs(move || LIENS.vers(&id)?.demander(&op, args)).await
}

/// Une opération qui parle en route : ses morceaux arrivent par l'événement
/// « flux », avec la clé donnée par la page.
#[tauri::command]
fn suivre(app: AppHandle, id: String, op: String, args: Value, cle: u64) {
    std::thread::spawn(move || {
        let _en_cours = EnCours::nouveau();
        let dire = |mut v: Value| {
            v["cle"] = json!(cle);
            let _ = app.emit("flux", v);
        };
        let r = LIENS.vers(&id).and_then(|l| l.suivre_tout(&op, args, |n| dire(json!({"numero": n})), |r| dire(json!({"sortie": r["sortie"], "terminal": r["terminal"], "secret": r["secret"]}))));
        dire(match r {
            Ok((code, dossier)) => json!({"fin": code, "dossier": dossier}),
            Err(e) => json!({"fin": 1, "erreur": e}),
        });
    });
}

/// Répondre à une commande qui attend, ou l'arrêter.
#[tauri::command]
async fn signaler(id: String, op: String, cible: u64, texte: Option<String>) -> Rep<()> {
    ailleurs(move || {
        LIENS.vers(&id)?.signaler(&op, json!({"cible": cible, "texte": texte}));
        Ok(())
    }).await
}

/// La fenêtre est cachée : plus de connexion ouverte, donc plus rien qui
/// tourne sur les serveurs. Sauf si une commande est en route.
#[tauri::command]
fn raccrocher() {
    if EN_COURS.load(Ordering::SeqCst) == 0 {
        std::thread::spawn(|| LIENS.fermer_tout());
    }
}

#[tauri::command]
async fn terminal(id: String) -> Rep<()> {
    ailleurs(move || gestion::fenetre_terminal(&gestion::trouver(&id)?, &programme_ia()?)).await
}

/// Ouvre la page web d'une application du serveur dans le navigateur.
#[tauri::command]
async fn ouvrir_page(id: String, port: u16) -> Rep<()> {
    ailleurs(move || {
        let s = gestion::trouver(&id)?;
        let a = if s.adresse.contains(':') { format!("[{}]", s.adresse) } else { s.adresse };
        ouvrir(&if port == 80 { format!("http://{a}/") } else { format!("http://{a}:{port}/") })
    }).await
}

fn ouvrir(quoi: &str) -> Rep<()> {
    let p = if cfg!(windows) { "explorer.exe" } else { "xdg-open" };
    grenserveur::commun::programme(p).arg(quoi).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Choisir des fichiers (ou prendre ceux qu'on a lâchés sur la fenêtre), et les
/// déposer dans le stockage. Rend combien sont arrivés.
#[tauri::command]
async fn envoyer(app: AppHandle, id: String, dossier: String, chemins: Option<Vec<String>>, commun: bool, cle: u64) -> Rep<usize> {
    ailleurs(move || {
        let _en_cours = EnCours::nouveau();
        let chemins: Vec<PathBuf> = match chemins {
            Some(c) => c.into_iter().map(PathBuf::from).collect(),
            None => app.dialog().file().set_title("Ranger sur le serveur").blocking_pick_files().unwrap_or_default().into_iter().filter_map(|f| f.into_path().ok()).collect(),
        };
        let s = gestion::trouver(&id)?;
        let mut fichiers = Vec::new();
        for c in chemins {
            rassembler(&id, &c, &dossier, commun, &mut fichiers)?;
        }
        let total = fichiers.len();
        for (i, (c, distant)) in fichiers.iter().enumerate() {
            let nom = distant.rsplit('/').next().unwrap_or("").to_string();
            progres(&app, cle, &nom, i, total, |a| gestion::deposer(&s, c, distant, commun, a)).map_err(|e| format!("{nom} : {e}"))?;
        }
        Ok(total)
    }).await
}

/// Un dossier est refait de l'autre côté, avec ce qu'il contient. Les liens
/// sont sautés : ils peuvent tourner en rond.
fn rassembler(id: &str, c: &Path, dossier: &str, commun: bool, v: &mut Vec<(PathBuf, String)>) -> Rep<()> {
    let nom = c.file_name().ok_or("Ce fichier n'a pas de nom.")?.to_string_lossy();
    let distant = if dossier.is_empty() { nom.to_string() } else { format!("{dossier}/{nom}") };
    if !c.is_dir() {
        v.push((c.into(), distant));
        return Ok(());
    }
    let l = LIENS.vers(id)?;
    if l.demander("stockage", json!({"chemin": distant, "commun": commun})).is_err() {
        l.demander("creer", json!({"chemin": distant, "commun": commun}))?;
    }
    for e in std::fs::read_dir(c).map_err(|e| e.to_string())?.flatten() {
        if !e.file_type().is_ok_and(|t| t.is_symlink()) {
            rassembler(id, &e.path(), &distant, commun, v)?;
        }
    }
    Ok(())
}

/// Dit à la page où en est un transfert, dix fois par seconde au plus.
fn progres<T>(app: &AppHandle, cle: u64, nom: &str, i: usize, total: usize, faire: impl FnOnce(&mut dyn FnMut(f64)) -> Rep<T>) -> Rep<T> {
    let mut avant = None::<std::time::Instant>;
    faire(&mut |part| {
        if avant.is_none_or(|a| a.elapsed().as_millis() > 100) {
            avant = Some(std::time::Instant::now());
            let _ = app.emit("flux", json!({"cle": cle, "nom": nom, "part": (i as f64 + part) / total.max(1) as f64, "rang": i + 1, "total": total}));
        }
    })
}

/// Un fichier du serveur vers le dossier Téléchargements. Rend son nom.
#[tauri::command]
async fn prendre(app: AppHandle, id: String, chemin: String, commun: bool, cle: u64) -> Rep<String> {
    ailleurs(move || {
        let _en_cours = EnCours::nouveau();
        let d = app.path().download_dir().unwrap_or_else(|_| grenserveur::commun::maison());
        let nom = chemin.rsplit('/').next().unwrap_or("").to_string();
        let ici = progres(&app, cle, &nom, 0, 1, |a| gestion::prendre(&gestion::trouver(&id)?, &chemin, &d, commun, a))?;
        Ok(ici.file_name().unwrap_or_default().to_string_lossy().into_owned())
    }).await
}

#[tauri::command]
fn ouvrir_telechargements(app: AppHandle) -> Rep<()> {
    ouvrir(&app.path().download_dir().map_err(|e| e.to_string())?.to_string_lossy())
}

// ---- Le stockage commun -----------------------------------------------------------

#[tauri::command]
async fn commun_vue() -> Rep<Value> {
    ailleurs(|| Ok(reunion::vue(&LIENS))).await
}

/// Créer, ajouter, retirer ou défaire. Chaque étape est racontée par « flux ».
#[tauri::command]
async fn commun_agir(app: AppHandle, action: String, serveurs: Vec<Value>, copies: u64, noeud: String, cle: u64) -> Rep<()> {
    ailleurs(move || {
        let _en_cours = EnCours::nouveau();
        let dire = |nom: &str, texte: &str| {
            let _ = app.emit("flux", json!({"cle": cle, "nom": nom, "texte": texte}));
        };
        let voulus: Vec<Voulu> = serveurs.iter().map(|v| {
            Ok(Voulu { serveur: gestion::trouver(v["id"].as_str().unwrap_or(""))?, adresse: v["adresse"].as_str().map(String::from), place: v["place"].as_u64() })
        }).collect::<Rep<_>>()?;
        match action.as_str() {
            "creer" => reunion::creer(&LIENS, &voulus, copies, &dire),
            "ajouter" => reunion::ajouter(&LIENS, voulus.first().ok_or("Quel serveur ?")?, &dire),
            "retirer" => reunion::retirer(&LIENS, &noeud, &dire),
            "defaire" => reunion::defaire(&LIENS, &dire),
            _ => Err("action inconnue".into()),
        }
    }).await
}

#[tauri::command]
async fn commun_ou(chemin: String) -> Rep<Value> {
    ailleurs(move || reunion::ou(&LIENS, &chemin)).await
}

// ---- L'aperçu ---------------------------------------------------------------------

#[tauri::command]
async fn activite() -> Rep<Value> {
    ailleurs(|| Ok(grenserveur::activite::vue())).await
}

#[tauri::command]
async fn activite_effacer() -> Rep<()> {
    ailleurs(grenserveur::activite::effacer).await
}

// ---- L'IA -------------------------------------------------------------------------

/// Le programme que l'IA lancera. Sous Windows, il voyage dans l'application :
/// on le pose chez la personne, à un endroit qui ne bouge pas.
fn programme_ia() -> Rep<String> {
    #[cfg(windows)]
    {
        let d = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA")?).join("GrenServeurs");
        return poser_programme(&d).map(|f| f.to_string_lossy().into_owned());
    }
    #[cfg(unix)]
    Ok("grenserveur".into())
}

#[tauri::command]
async fn ia_etat() -> Rep<Value> {
    ailleurs(|| Ok(json!({
        "json": grenserveur::mcp::json_a_coller(&programme_ia()?), "permis": grenserveur::mcp::permis(),
        "ia": grenserveur::mcp::ia_du_pc(), "journal": grenserveur::mcp::journal(),
    }))).await
}

#[tauri::command]
async fn ia_permettre(quoi: String) -> Rep<()> {
    ailleurs(move || grenserveur::mcp::permettre(&quoi)).await
}

#[tauri::command]
async fn ia_brancher(nom: String, oui: bool) -> Rep<()> {
    ailleurs(move || grenserveur::mcp::brancher(&nom, &programme_ia()?, oui)).await
}

// ---- Être un serveur ----------------------------------------------------------------

/// Une version plus récente existe-t-elle ? Windows n'a pas de dépôt : c'est la
/// fenêtre qui regarde. Ailleurs, les mises à jour du système s'en chargent.
#[tauri::command]
async fn nouvelle_version() -> Rep<Option<String>> {
    ailleurs(|| {
        if !cfg!(windows) {
            return Ok(None);
        }
        let (_, s) = grenserveur::commun::sortie("curl.exe", &["-fsSL", "-m", "10", "https://github.com/Grenofar/grenOS/releases/download/depot-serveur/nouveautes.json"]);
        let v = serde_json::from_str::<Value>(&s).ok().and_then(|v| v["nouveautes"][0]["version"].as_str().map(String::from));
        Ok(v.filter(|v| plus_recente(v, grenserveur::VERSION)))
    }).await
}

fn plus_recente(v: &str, que: &str) -> bool {
    let n = |v: &str| v.split('.').map(|x| x.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
    n(v) > n(que)
}

#[tauri::command]
async fn telecharger_version() -> Rep<()> {
    ailleurs(|| ouvrir("https://grenos.vercel.app/serveur")).await
}

/// L'état de ce PC comme serveur. `ancien` : le programme que SSH y lance vient
/// d'une version d'avant ; rien d'autre que cette fenêtre ne le remplace.
fn etat_ici() -> Value {
    #[allow(unused_mut)]
    let mut e = grenserveur::hote::etat();
    #[cfg(windows)]
    if e["actif"] == true {
        let f = PathBuf::from(std::env::var_os("ProgramFiles").unwrap_or_default()).join("grenOS Serveur\\grenserveur.exe");
        e["ancien"] = json!(std::fs::read(f).is_ok_and(|x| x != EXE));
    }
    e
}

/// Peut-on changer ce PC sans rien demander de plus ? Sous Linux, pkexec pose
/// la question au moment voulu : toujours oui.
fn administrateur() -> bool {
    #[cfg(windows)]
    return grenserveur::commun::administrateur();
    #[cfg(unix)]
    true
}

/// Windows ne donne ses droits qu'au départ d'un programme : la fenêtre se
/// rouvre en administrateur, et seulement quand on veut être un serveur.
/// Gérer ses serveurs n'en demande jamais.
#[tauri::command]
async fn hote_admin(app: AppHandle) -> Rep<()> {
    ailleurs(move || {
        let soi = std::env::current_exe().map_err(|e| e.to_string())?.to_string_lossy().replace('\'', "''");
        if !grenserveur::commun::powershell(&format!("Start-Process -Verb RunAs -FilePath '{soi}' -ArgumentList '--hote' -ErrorAction Stop")).0 {
            return Err("Windows n'a pas donné les droits d'administrateur : rien n'a changé.".into());
        }
        app.exit(0);
        Ok(())
    }).await
}

/// Sous Windows, le programme que le serveur SSH lancera : dans « Program
/// Files », où seul un administrateur écrit, et non dans Téléchargements, où il
/// serait effacé un jour avec le reste.
#[cfg(windows)]
fn programme() -> Rep<PathBuf> {
    poser_programme(&PathBuf::from(std::env::var_os("ProgramFiles").ok_or("ProgramFiles")?).join("grenOS Serveur"))
}

#[cfg(windows)]
const EXE: &[u8] = include_bytes!(env!("GRENSERVEUR_EXE"));

#[cfg(windows)]
fn poser_programme(d: &Path) -> Rep<PathBuf> {
    let f = d.join("grenserveur.exe");
    if std::fs::read(&f).is_ok_and(|x| x == EXE) {
        return Ok(f);
    }
    std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    // Un PC connecté tient l'ancien fichier ouvert : Windows veut bien le
    // renommer, pas l'écraser.
    let _ = std::fs::remove_file(d.join("ancien.exe"));
    let _ = std::fs::rename(&f, d.join("ancien.exe"));
    std::fs::write(&f, EXE).map_err(|e| format!("{} : {e}", f.display()))?;
    Ok(f)
}

/// `grenserveur …` avec les droits d'administrateur. Sous Linux, pkexec pose la
/// question (systeme/grenserveurs.policy) ; sous Windows, la fenêtre les a déjà.
fn en_admin(args: &[&str]) -> Rep<Command> {
    #[cfg(windows)]
    {
        let mut k = grenserveur::commun::programme(&programme()?.to_string_lossy());
        k.args(args);
        Ok(k)
    }
    #[cfg(unix)]
    {
        let mut k = Command::new("pkexec");
        k.arg("/usr/bin/grenserveur").args(args);
        Ok(k)
    }
}

/// pkexec rend 126 quand on ferme la question, 127 quand il ne peut la poser.
fn refus(code: Option<i32>, texte: &str) -> String {
    match code {
        Some(126) => "Tu as fermé la question : rien n'a changé.".into(),
        Some(127) => "Ce PC n'a pas pu demander le mot de passe de l'administrateur.".into(),
        _ => {
            let l = texte.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("Ça n'a pas marché.");
            l.trim().trim_start_matches("✗ ").into()
        }
    }
}

#[tauri::command]
async fn hote_etat() -> Rep<Value> {
    ailleurs(|| Ok(etat_ici())).await
}

#[tauri::command]
async fn hote_agir(action: String, nom: Option<String>) -> Rep<Value> {
    ailleurs(move || {
        let args: Vec<&str> = match (action.as_str(), nom.as_deref()) {
            ("desactiver", _) => vec!["hote", "desactiver"],
            // Le nouveau programme se pose en chemin (`en_admin`).
            ("maj", _) => vec!["hote", "activer"],
            ("oublier", Some(n)) => vec!["oublier", n],
            _ => return Err("action inconnue".into()),
        };
        let o = en_admin(&args)?.stdin(Stdio::null()).env("NO_COLOR", "1").output().map_err(|e| e.to_string())?;
        if !o.status.success() {
            return Err(refus(o.status.code(), &format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))));
        }
        Ok(etat_ici())
    }).await
}

/// Allume le serveur si besoin et attend un PC : le code arrive par
/// l'événement « hote », puis le nom du PC relié, ou l'erreur.
#[tauri::command]
fn hote_relier(app: AppHandle) {
    std::thread::spawn(move || {
        let lancer = || -> Rep<Child> { en_admin(&["hote", "relier"])?.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string()) };
        let mut e = match lancer() {
            Ok(e) => e,
            Err(x) => {
                let _ = app.emit("hote", json!({"erreur": x}));
                return;
            }
        };
        *ATTENTE.lock().unwrap_or_else(|e| e.into_inner()) = e.stdin.take();
        let mut fini = false;
        for l in e.stdout.take().into_iter().flat_map(|s| BufReader::new(s).lines()).map_while(Result::ok) {
            if let Ok(v) = serde_json::from_str::<Value>(&l) {
                fini |= v.get("code").is_none() && v.get("prepare").is_none();
                let _ = app.emit("hote", v);
            }
        }
        let o = e.wait_with_output();
        if !fini {
            let (code, texte) = o.map(|o| (o.status.code(), String::from_utf8_lossy(&o.stderr).into_owned())).unwrap_or_default();
            let _ = app.emit("hote", json!({"erreur": refus(code, &texte)}));
        }
        *ATTENTE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    });
}

#[tauri::command]
fn hote_annuler() {
    *ATTENTE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn main() {
    grenserveur::activite::je_suis("fenetre");
    // WebKitGTK sur une carte NVIDIA : fenêtre blanche sans ce réglage (le même
    // que pour les autres fenêtres de grenOS).
    #[cfg(target_os = "linux")]
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            depart, choisir, hote_admin, serveurs, ma_cle, ajouter, modifier, retirer, retrouver, demander, suivre, signaler, raccrocher, terminal, ouvrir_page,
            envoyer, prendre, ouvrir_telechargements, activite, activite_effacer, ia_etat, ia_permettre, ia_brancher, commun_vue, commun_agir, commun_ou, hote_etat, hote_agir, hote_relier, hote_annuler, nouvelle_version, telecharger_version
        ])
        .setup(|app| {
            let f = tauri::WebviewWindowBuilder::new(app, "principale", tauri::WebviewUrl::App("index.html".into()))
                .title("GrenServeurs").inner_size(1120.0, 740.0).min_inner_size(760.0, 520.0).center()
                .background_color(tauri::window::Color(5, 6, 10, 255)).icon(tauri::include_image!("icons/icon.png"))?;
            // En administrateur, WebView2 refuse de partager son dossier avec
            // une fenêtre ordinaire encore ouverte.
            #[cfg(windows)]
            let f = if administrateur() { f.data_directory(app.path().app_local_data_dir()?.join("administrateur")) } else { f };
            f.build()?;
            // Celui que l'IA lance suit la version de la fenêtre.
            #[cfg(windows)]
            std::thread::spawn(programme_ia);
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("la fenêtre ne s'est pas ouverte")
        .run(|_, e| {
            if let tauri::RunEvent::Exit = e {
                hote_annuler();
                LIENS.fermer_tout();
                grenserveur::activite::garder();
            }
        });
}

#[cfg(test)]
mod essais {
    #[test]
    fn les_versions() {
        assert!(super::plus_recente("0.5.0", "0.4.9") && super::plus_recente("0.10.0", "0.9.0") && super::plus_recente("1.0", "0.9.9"));
        assert!(!super::plus_recente("0.5.0", "0.5.0") && !super::plus_recente("0.4.0", "0.5.0") && !super::plus_recente("", "0.5.0"));
    }
}
