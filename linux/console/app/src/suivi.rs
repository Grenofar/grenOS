//! Ce qui se passe à l'écran, et ce que la Console en fait toute seule.
//!
//! * On lance un jeu : la Console reste devant, avec son chargement, pendant
//!   que Steam, Epic ou Heroic travaillent. Leurs fenêtres vont en
//!   arrière-plan ; quand la fenêtre du JEU arrive, et pas avant, on la montre.
//! * Un lanceur veut une réponse (se connecter, une étape d'EA ou d'Ubisoft) :
//!   on montre cette fenêtre-là, avec le petit rond.
//! * La manette est une souris dans tout ce qui n'est pas un jeu.
//! * Le jeu garde l'écran quand on clique ailleurs (deuxième écran, volet).
//! * En session Console, il n'y a pas de bureau dessous : dès que plus rien
//!   n'est à l'écran, la Console revient.

use crate::applis::MODE_SOURIS;
use crate::fenetres::{chercher, lanceur, Cible, Ecran, Fenetre, Genre, Trouvee};
use crate::systeme::{dire, sortie};
use serde::Serialize;
use std::collections::HashSet;
use std::os::raw::c_ulong;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager};

/// La personne est allée sur le bureau grenOS : la Console n'y range plus rien.
pub static BUREAU: AtomicBool = AtomicBool::new(false);

const AIDE_BUREAU: &str = "/usr/lib/grenos-console/bureau";

/// Cette session a-t-elle la Console à la place du bureau ? (grenos-session)
pub fn en_session() -> bool {
    static S: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *S.get_or_init(|| std::env::var("GRENOS_SESSION_CONSOLE").is_ok_and(|v| v == "1"))
}

#[derive(Clone, PartialEq)]
enum Quoi { Jeu { origine: String, id: String }, Appli { classe: String } }

impl Quoi {
    fn cible(&self) -> Cible<'_> {
        match self {
            Quoi::Jeu { origine, id } => Cible::Jeu { origine, id },
            Quoi::Appli { classe } => Cible::Appli { classe },
        }
    }
}

struct Attente { quoi: Quoi, debut: Instant, candidate: Option<(Trouvee, Instant)>, lent: bool }

struct Suivi {
    attente: Option<Attente>,
    /// Le jeu lancé, gardé tant qu'il tourne : sa fenêtre peut changer.
    jeu: Option<Quoi>,
    fenetre: Option<c_ulong>,
    /// Les fenêtres d'avant le lancement.
    deja: HashSet<c_ulong>,
    /// Le lanceur que la personne regarde : on ne le range pas.
    voulu: Option<&'static str>,
    /// La petite fenêtre montrée en attendant le jeu (EA, connexion…).
    guichet: Option<c_ulong>,
    /// La fenêtre de Steam qu'on attend est une discussion : on va y écrire.
    discussion: bool,
}

static SUIVI: LazyLock<Mutex<Suivi>> = LazyLock::new(|| Mutex::new(Suivi { attente: None, jeu: None, fenetre: None, deja: HashSet::new(), voulu: None, guichet: None, discussion: false }));

#[derive(Serialize, Clone)]
struct Nouvelle { etat: &'static str, nom: Option<String> }

pub fn annoncer(app: &tauri::AppHandle, etat: &'static str, nom: Option<&str>) {
    let _ = app.emit("console-attente", Nouvelle { etat, nom: nom.map(String::from) });
}

static ANNULATION: AtomicUsize = AtomicUsize::new(0);

/// Annuler ce qui se lance (le menu du bouton Xbox, pendant un chargement).
/// Un jeu : son lanceur a peut-être déjà l'ordre de le démarrer, et rien ne
/// permet de le lui reprendre. On guette donc le jeu, et on le ferme dès qu'il
/// apparaît. Une application : on cesse de l'attendre, elle reste derrière.
#[tauri::command]
pub fn console_annuler() {
    let quoi = {
        let mut s = SUIVI.lock().unwrap();
        s.voulu = None;
        s.attente.take().map(|a| a.quoi)
    };
    let Some(Quoi::Jeu { origine, id }) = quoi else { return };
    dire("lancement annulé");
    crate::console::console_oublier();
    let mon_tour = ANNULATION.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        let debut = Instant::now();
        while debut.elapsed() < Duration::from_secs(180) && ANNULATION.load(Ordering::SeqCst) == mon_tour {
            if crate::console::tourne(&origine, &id) {
                match tauri::async_runtime::block_on(crate::console::fermer(&origine, &id)) {
                    Ok(_) => dire("lancement annulé : le jeu est refermé"),
                    Err(e) => dire(&format!("lancement annulé : {e}")),
                }
            }
            std::thread::sleep(Duration::from_millis(1500));
        }
    });
}

/// Un chargement est à l'écran.
pub fn en_attente() -> bool { SUIVI.lock().unwrap().attente.is_some() }

/// Pendant un chargement, la Console passe au-dessus des petites fenêtres qui
/// vont et viennent (anti-triche, lanceur) ; `cacher` et `montrer` la rendent.
fn devant(app: &tauri::AppHandle) {
    if crate::forme() != crate::PLEINE { return; }
    if let Some(f) = app.get_webview_window("console") { let _ = f.set_always_on_top(true); }
}

fn ids_presents() -> HashSet<c_ulong> {
    Ecran::ouvrir().map(|e| e.toutes().iter().map(|f| f.id).collect()).unwrap_or_default()
}

/// Un jeu va se lancer (appelé AVANT, pour connaître les fenêtres d'avant).
pub fn attendre_jeu(app: &tauri::AppHandle, origine: &str, id: &str) {
    // Un nouveau lancement : on ne ferme plus celui d'avant.
    ANNULATION.fetch_add(1, Ordering::SeqCst);
    devant(app);
    let deja = ids_presents();
    let quoi = Quoi::Jeu { origine: origine.into(), id: id.into() };
    let mut s = SUIVI.lock().unwrap();
    s.deja = deja;
    s.jeu = Some(quoi.clone());
    s.fenetre = None;
    s.guichet = None;
    s.voulu = None;
    s.attente = Some(Attente { quoi, debut: Instant::now(), candidate: None, lent: false });
}

/// Une discussion Steam va s'ouvrir : sa fenêtre en haut de l'écran, et le petit
/// clavier dessous, prêt.
pub fn attendre_discussion(app: &tauri::AppHandle, pseudo: &str) {
    attendre_appli(app, "steam", pseudo);
    SUIVI.lock().unwrap().discussion = true;
}

fn montrer_discussion(app: &tauri::AppHandle, e: &Ecran, id: c_ulong) {
    if let Some(f) = e.lire(id) {
        let (x, y, l, h) = app.available_monitors().ok().into_iter().flatten().map(|m| (m.position().x, m.position().y, m.size().width as i32, m.size().height as i32))
            .find(|&(x, y, l, h)| f.x >= x && f.x < x + l && f.y >= y && f.y < y + h).unwrap_or((0, 0, e.taille().0, e.taille().1));
        // Le petit clavier prend au plus 1100 × 462 points, en bas.
        let haut = h - ((l as f64 * 0.5).clamp(640.0, 1100.0).min(l as f64) * 0.42) as i32 - 60;
        e.poser(id, x + l / 10, y + 20, l * 8 / 10, haut - 40);
    }
    crate::pointeur::ouvrir_clavier_en_bas(app);
}

/// Une application ou un lanceur va s'ouvrir : le chargement, puis lui.
pub fn attendre_appli(app: &tauri::AppHandle, classe: &str, nom: &str) {
    let deja = ids_presents();
    {
        let mut s = SUIVI.lock().unwrap();
        // Le jeu en cours reste suivi ; ses fenêtres d'avant restent « d'avant ».
        if s.jeu.is_none() { s.deja = deja; } else { s.deja.extend(deja); }
        s.voulu = lanceur(classe);
        s.discussion = false;
        s.attente = Some(Attente { quoi: Quoi::Appli { classe: classe.into() }, debut: Instant::now(), candidate: None, lent: false });
    }
    devant(app);
    annoncer(app, "ouverture", Some(nom));
}

/// Le jeu est fini (ou n'est jamais parti) : on oublie tout de lui.
pub fn oublier() {
    let mut s = SUIVI.lock().unwrap();
    if matches!(s.attente.as_ref().map(|a| &a.quoi), Some(Quoi::Jeu { .. })) { s.attente = None; }
    s.jeu = None;
    s.fenetre = None;
    s.guichet = None;
}

pub fn fenetre_du_jeu() -> Option<c_ulong> { SUIVI.lock().unwrap().fenetre }

/// Un jeu occupe-t-il l'écran : celui qu'on a lancé, ou un autre (lancé depuis
/// GrenLaunch ou Steam), en plein écran.
pub fn jeu_a_l_ecran() -> bool {
    let Some(e) = Ecran::ouvrir() else { return false };
    if let Some(f) = fenetre_du_jeu().and_then(|j| e.lire(j)) { return !f.reduite || en_session(); }
    let active = e.active();
    if active == 0 { return false; }
    e.lire(active).is_some_and(|f| f.normale && f.plein_ecran && f.genre() == Genre::Autre && !application_connue(&f.classe))
}

/// Le milieu de la fenêtre du jeu : le volet s'ouvre sur cet écran-là.
pub fn ecran_du_jeu() -> Option<(i32, i32)> {
    let e = Ecran::ouvrir()?;
    let f = e.lire(fenetre_du_jeu().unwrap_or_else(|| e.active()))?;
    Some((f.x + f.l / 2, f.y + f.h / 2))
}

/// La Console revient en grand : les lanceurs retournent en arrière-plan.
pub fn console_revenue() {
    SUIVI.lock().unwrap().voulu = None;
    if BUREAU.swap(false, Ordering::SeqCst) && en_session() {
        // Le bureau se referme ; ce qui y était ouvert reste, en arrière-plan.
        std::thread::spawn(|| {
            let _ = Command::new(AIDE_BUREAU).arg("fermer").stdin(Stdio::null()).status();
            let jeu = fenetre_du_jeu();
            if let Some(e) = Ecran::ouvrir() {
                for f in e.toutes() { if f.genre() != Genre::Console && Some(f.id) != jeu && !f.reduite { e.reduire(f.id); } }
            }
        });
    }
}

/// « Revenir sur grenOS » : le bureau s'ouvre (il n'était pas là), et la
/// manette y est une souris.
pub fn ouvrir_bureau(app: &tauri::AppHandle) {
    BUREAU.store(true, Ordering::SeqCst);
    if en_session() {
        let ok = Command::new(AIDE_BUREAU).arg("ouvrir").stdin(Stdio::null()).status().map(|s| s.success()).unwrap_or(false);
        dire(&format!("bureau ouvert : {ok}"));
    }
    crate::applis::passer_en_souris(app);
}

/// Montrer un lanceur, avec le petit rond.
fn voir(app: &tauri::AppHandle, e: &Ecran, id: c_ulong, souris: bool) {
    if souris { crate::applis::passer_en_souris(app); } else { crate::cacher(app); }
    // Le temps que la Console soit partie : sinon elle reprendrait le focus.
    std::thread::sleep(Duration::from_millis(80));
    e.activer(id);
    // Vu de loin, à la manette : la grande fenêtre d'un lanceur prend l'écran.
    if let Some(f) = e.lire(id) {
        if f.genre() == Genre::Lanceur && f.l >= 900 && f.h >= 500 { e.agrandir(id); }
    }
}

fn application_connue(classe: &str) -> bool {
    crate::applis::classes_connues().any(|c| classe.contains(c))
}

/// La manette est-elle une souris dans cette fenêtre ? None : on ne change rien.
fn souris_pour(active: Option<&Fenetre>, jeu: Option<c_ulong>, memes: Option<&str>, bureau: bool, session: bool) -> Option<bool> {
    let Some(f) = active else { return bureau.then_some(true) };
    if Some(f.id) == jeu { return Some(false); }
    // Une autre fenêtre du même jeu (Rocket League en change en route).
    if memes.is_some_and(|c| !c.is_empty() && f.classe == c) && f.genre() == Genre::Autre { return Some(false); }
    match f.genre() {
        Genre::GrandEcran => Some(false),
        Genre::Lanceur | Genre::Guichet => Some(true),
        // La demande de mot de passe administrateur : le rond, et A dans le
        // champ ouvre le petit clavier. Même quand le bureau est dessous.
        Genre::Autre if f.classe.contains("polkit") => Some(true),
        Genre::Console | Genre::Passage => None,
        // Un plein écran inconnu, sur le bureau : un jeu qu'on y a lancé.
        Genre::Autre if f.plein_ecran => if application_connue(&f.classe) { None } else { Some(false) },
        Genre::Autre => (bureau || session).then_some(true),
    }
}

/// Win+D cache toutes les fenêtres pour montrer le bureau. Dans la Console, il
/// n'y a pas de bureau à montrer : on ne voyait plus que du vide. Il ne fait donc
/// plus rien, sauf sur le bureau grenOS lui-même.
fn sans_montrer_le_bureau() {
    std::thread::spawn(|| loop {
        if let Some(e) = Ecran::ouvrir() {
            e.garder_du_bureau(|| !BUREAU.load(Ordering::SeqCst) && (en_session() || crate::forme() != crate::CACHEE));
        }
        std::thread::sleep(Duration::from_secs(2));
    });
}

/// Steam ouvert d'avance, sans fenêtre : le lancement d'un jeu ne l'attend plus
/// (son démarrage et ses mises à jour prennent dix à trente secondes). Seulement
/// si un compte y est déjà connecté. `true` s'il vient d'être ouvert.
#[tauri::command]
pub async fn console_steam_pret() -> bool {
    if en_marche().contains("steam") || crate::amis::steamid().is_none() { return false; }
    *PRECHAUFFE.lock().unwrap() = Some(Instant::now());
    let ouvert = crate::applis::ouvrir_steam(&["-silent"]).is_ok();
    dire(&format!("Steam ouvert d'avance : {ouvert}"));
    ouvert
}

static PRECHAUFFE: Mutex<Option<Instant>> = Mutex::new(None);

/// Il montre parfois une petite fenêtre en démarrant : on la range.
fn steam_se_prepare() -> bool { PRECHAUFFE.lock().unwrap().is_some_and(|d| d.elapsed() < Duration::from_secs(90)) }

pub fn surveiller(app: tauri::AppHandle) {
    sans_montrer_le_bureau();
    std::thread::spawn(move || {
        let mut ecran = None;
        let mut vide = 0u32;
        let mut partie = 0u32;
        let mut remises: Vec<Instant> = vec![];
        let mut compte = 0u32;
        loop {
            let presse = SUIVI.lock().unwrap().attente.is_some();
            std::thread::sleep(Duration::from_millis(if presse { 200 } else { 400 }));
            if ecran.is_none() { ecran = Ecran::ouvrir(); }
            let Some(e) = &ecran else { std::thread::sleep(Duration::from_secs(2)); continue };
            if compte % 12 == 0 {
                *crate::fenetres::ECRANS.lock().unwrap() = app.available_monitors().ok().into_iter().flatten()
                    .map(|m| (m.position().x, m.position().y, m.size().width as i32, m.size().height as i32)).collect();
            }
            compte += 1;
            tour(&app, e, &mut vide, &mut partie, &mut remises);
        }
    });
}

/// Le mot de passe administrateur est demandé pendant que la Console a l'écran
/// (une mise à jour) : le rond et le petit clavier viennent tout seuls, sinon la
/// manette n'y pourrait rien. Sur le bureau, on ne touche à rien. Rend `true`
/// tant que la demande est là.
fn autorisation(app: &tauri::AppHandle, e: &Ecran, toutes: &[Fenetre], active: Option<&Fenetre>, forme: u8, sans_bureau: bool) -> bool {
    static OUVERTE: AtomicBool = AtomicBool::new(false);
    let demande = toutes.iter().find(|f| f.classe.contains("polkit") && !f.reduite)
        .filter(|_| forme == crate::PLEINE || (forme == crate::CACHEE && sans_bureau));
    let Some(d) = demande else {
        if OUVERTE.swap(false, Ordering::SeqCst) {
            crate::pointeur::fermer_clavier(app);
            // La Console reprend la manette ; ailleurs, la suite du tour décide.
            if forme == crate::PLEINE { MODE_SOURIS.store(false, Ordering::SeqCst); }
        }
        return false;
    };
    // Cachée sous la Console, elle attendrait pour toujours.
    if active.is_some_and(|f| f.genre() == Genre::Console) { e.activer(d.id); }
    if !OUVERTE.swap(true, Ordering::SeqCst) {
        MODE_SOURIS.store(true, Ordering::SeqCst);
        crate::pointeur::montrer(app);
        // En haut de son écran : le petit clavier est en bas, il la couvrirait.
        let haut = app.available_monitors().ok().into_iter().flatten().map(|m| (*m.position(), *m.size()))
            .find(|(p, t)| d.x >= p.x && d.x < p.x + t.width as i32 && d.y >= p.y && d.y < p.y + t.height as i32)
            .map_or(0, |(p, _)| p.y);
        e.deplacer(d.id, d.x, haut + 60);
        crate::pointeur::ouvrir_clavier(app);
    }
    crate::manette::tenir(true);
    true
}

fn tour(app: &tauri::AppHandle, e: &Ecran, vide: &mut u32, partie: &mut u32, remises: &mut Vec<Instant>) {
    let toutes = e.toutes();
    let bureau = BUREAU.load(Ordering::SeqCst);
    let session = en_session();
    let forme = crate::forme();
    let mut s = SUIVI.lock().unwrap();

    // Un lanceur qui demande de se connecter, pendant un lancement : sans
    // réponse, le jeu ne viendrait jamais. On le montre.
    if matches!(s.attente.as_ref().map(|a| &a.quoi), Some(Quoi::Jeu { .. })) && s.guichet.is_none() {
        if let Some(f) = toutes.iter().find(|f| f.demande_connexion()) {
            s.voulu = lanceur(&f.classe);
            s.guichet = Some(f.id);
            drop(s);
            dire(&format!("connexion demandée : {}", f.titre));
            annoncer(app, "reponse", Some(&f.titre));
            voir(app, e, f.id, true);
            return;
        }
    }

    // 1. Les lanceurs restent en arrière-plan.
    if !bureau && (session || s.jeu.is_some() || (forme == crate::PLEINE && steam_se_prepare())) {
        for f in toutes.iter().filter(|f| !f.reduite && matches!(f.genre(), Genre::Lanceur | Genre::GrandEcran)) {
            if s.voulu.is_none() || lanceur(&f.classe) != s.voulu { e.reduire(f.id); }
        }
    }

    // 2. Ce qu'on attend est-il là ?
    let (tl, th) = e.taille();
    // La moitié d'un écran ; deux écrans côte à côte comptent pour deux.
    let grand = (if tl > th * 2 { tl / 4 } else { tl / 2 }, th / 2);
    if let Some(mut a) = s.attente.take() {
        let est_jeu = matches!(a.quoi, Quoi::Jeu { .. });
        let t = chercher(&toutes, &s.deja, &a.quoi.cible(), grand);
        if t == Trouvee::Non { a.candidate = None; }
        else if a.candidate.as_ref().is_none_or(|(c, _)| *c != t) { a.candidate = Some((t.clone(), Instant::now())); }
        let depuis = a.candidate.as_ref().map(|(_, d)| d.elapsed()).unwrap_or_default();
        let guichet = |id: &c_ulong| toutes.iter().any(|f| f.id == *id && f.genre() == Genre::Guichet);
        match t {
            // Stable un instant : pas une fenêtre qui ne fait que passer.
            Trouvee::Oui(id) if depuis >= Duration::from_millis(350) => {
                if est_jeu { s.fenetre = Some(id); s.voulu = None; }
                s.guichet = None;
                let discussion = !est_jeu && std::mem::take(&mut s.discussion);
                drop(s);
                let f = toutes.iter().find(|f| f.id == id);
                let souris = !est_jeu && f.is_none_or(|f| f.genre() != Genre::GrandEcran);
                dire(&format!("à l'écran après {:.1} s : {}", a.debut.elapsed().as_secs_f32(), f.map(|f| f.titre.as_str()).unwrap_or("")));
                annoncer(app, "pret", None);
                voir(app, e, id, souris);
                if discussion { montrer_discussion(app, e, id); }
                return;
            }
            Trouvee::PeutEtre(id) if s.guichet != Some(id)
                && depuis >= Duration::from_millis(if !est_jeu { 1500 } else if guichet(&id) { 3000 } else { 12000 }) => {
                if est_jeu { s.guichet = Some(id); s.attente = Some(a); }
                let discussion = !est_jeu && std::mem::take(&mut s.discussion);
                drop(s);
                annoncer(app, if est_jeu { "reponse" } else { "pret" }, None);
                voir(app, e, id, true);
                if discussion { montrer_discussion(app, e, id); }
                return;
            }
            _ => {}
        }
        if !est_jeu && a.debut.elapsed() > Duration::from_secs(40) {
            s.voulu = None;
            drop(s);
            annoncer(app, "echec", None);
            return;
        }
        if est_jeu && !a.lent && a.debut.elapsed() > Duration::from_secs(20) {
            a.lent = true;
            annoncer(app, "lent", None);
        }
        s.attente = Some(a);
        *vide = 0;
        *partie = 0;
    }

    // 3. La fenêtre du jeu est partie alors que le jeu tourne encore : il en
    // prépare une autre. Le chargement revient, puis la nouvelle fenêtre.
    if let Some(id) = s.fenetre {
        match toutes.iter().find(|f| f.id == id) {
            None => {
                *partie += 1;
                if *partie >= 3 {
                    *partie = 0;
                    s.fenetre = None;
                    let quoi = s.jeu.clone();
                    if let Some(Quoi::Jeu { origine, .. }) = &quoi {
                        if origine == "nuage" {
                            drop(s);
                            oublier();
                            let _ = app.emit("console-jeu-ferme", ());
                            crate::montrer_bientot(app);
                            return;
                        }
                    }
                    if let (Some(q), None) = (quoi, &s.attente) {
                        s.attente = Some(Attente { quoi: q, debut: Instant::now(), candidate: None, lent: false });
                        drop(s);
                        if crate::forme() == crate::CACHEE && !bureau {
                            annoncer(app, "suite", None);
                            crate::montrer_bientot(app);
                        }
                        return;
                    }
                }
            }
            // 4. Il s'est réduit tout seul en perdant le focus (on a cliqué sur
            // l'autre écran, ou dans une application) : il revient, derrière
            // elle, sans lui prendre le focus. Pas plus de trois fois en dix secondes.
            Some(f) if f.reduite && !bureau && forme != crate::PLEINE => {
                let (sx, sy) = e.souris();
                let ailleurs = !(sx >= f.x && sx < f.x + f.l && sy >= f.y && sy < f.y + f.h);
                remises.retain(|r| r.elapsed() < Duration::from_secs(10));
                if (session || ailleurs || forme == crate::VOLET) && remises.len() < 3 {
                    remises.push(Instant::now());
                    e.remontrer(f.id);
                    dire("le jeu s'était réduit : il est revenu");
                }
            }
            Some(_) => *partie = 0,
        }
    }

    // 5. La manette : souris, ou manette.
    let jeu = s.fenetre;
    let charge = s.attente.is_some();
    let en_attente = charge && s.guichet.is_none();
    let voulu = s.voulu;
    let jeu_suivi = s.jeu.is_some();
    drop(s);
    let id_active = e.active();
    let active = toutes.iter().find(|f| f.id == id_active);
    if autorisation(app, e, &toutes, active, forme, session && !bureau) { return; }
    if forme == crate::CACHEE && !en_attente && (session || bureau || voulu.is_some() || jeu.is_some()) {
        let classe = toutes.iter().find(|f| Some(f.id) == jeu).map(|f| f.classe.as_str());
        if let Some(oui) = souris_pour(active, jeu, classe, bureau, session) {
            if MODE_SOURIS.swap(oui, Ordering::SeqCst) != oui {
                if oui { crate::pointeur::montrer(app); } else { crate::pointeur::fermer_clavier(app); }
            }
        }
    }
    // Tant qu'on regarde la Console, la manette est à elle seule. Steam, ouvert
    // derrière, en faisait une souris et des flèches de clavier : chaque appui
    // comptait deux fois, et son bouton Xbox ouvrait Steam.
    crate::manette::tenir(MODE_SOURIS.load(Ordering::SeqCst) || crate::manette::console_au_premier_plan() || (forme == crate::PLEINE && jeu_suivi));

    // La Console en grand a perdu le focus (une fenêtre de passage l'a pris) :
    // elle le reprend, sinon le clavier et les pages ne répondraient plus. Pas
    // pendant un chargement : le jeu qui arrive le perdrait, et se réduirait.
    if session && !bureau && !charge && forme == crate::PLEINE {
        if let Some(c) = toutes.iter().find(|f| f.genre() == Genre::Console && f.titre == "grenOS Console").filter(|c| c.id != id_active) {
            e.activer(c.id);
        }
    }

    // 6. Plus rien à l'écran, et pas de bureau dessous : la Console revient.
    let visible = toutes.iter().any(|f| !f.reduite && f.genre() != Genre::Passage && !f.titre.ends_with("— clavier"));
    if session && !bureau && forme == crate::CACHEE && !en_attente && !visible {
        *vide += 1;
        if *vide >= 2 {
            *vide = 0;
            // Le jeu tourne encore, réduit : c'est lui qu'on veut revoir.
            match jeu.filter(|j| toutes.iter().any(|f| f.id == *j)) {
                Some(j) => e.activer(j),
                None => crate::montrer_bientot(app),
            }
        }
    } else { *vide = 0; }
}

// ------------------------------------------------------- arrière-plan

#[derive(Serialize)]
pub struct EnArriere { cle: String, nom: String, genre: &'static str, detail: String, jeu: bool }

const LANCEURS: &[(&str, &str, &str)] = &[("steam", "Steam", "steam"), ("epic", "Epic Games", "EpicGamesLaunch"), ("heroic", "Heroic", "heroic")];

/// Les programmes en marche (le noyau coupe leur nom à quinze lettres).
fn en_marche() -> HashSet<String> {
    std::fs::read_dir("/proc").into_iter().flatten().flatten()
        .filter_map(|e| std::fs::read_to_string(e.path().join("comm")).ok()).map(|c| c.trim().to_string()).collect()
}

fn majuscule(t: &str) -> String {
    let mut c = t.chars();
    c.next().map(|p| p.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// Tout ce qui est ouvert, sauf la Console et le jeu en cours.
#[tauri::command]
pub async fn console_arriere() -> Vec<EnArriere> {
    let marche = en_marche();
    let (jeu, fenetre) = { let s = SUIVI.lock().unwrap(); (s.jeu.clone(), s.fenetre) };
    let origine = match &jeu { Some(Quoi::Jeu { origine, .. }) => origine.split('-').next().unwrap_or("").to_string(), _ => String::new() };
    let mut liste: Vec<EnArriere> = LANCEURS.iter().filter(|(_, _, p)| marche.contains(*p)).map(|(cle, nom, _)| {
        let sert = origine == *cle;
        EnArriere { cle: cle.to_string(), nom: nom.to_string(), genre: "lanceur", jeu: sert,
            detail: if sert { "Ouvert pour ton jeu".into() } else { "Ouvert en arrière-plan".into() } }
    }).collect();
    let mut classes = HashSet::new();
    for f in Ecran::ouvrir().map(|e| e.toutes()).unwrap_or_default() {
        if Some(f.id) == fenetre || f.genre() != Genre::Autre && f.genre() != Genre::Guichet { continue; }
        if !f.classe.is_empty() && !classes.insert(f.classe.clone()) { continue; }
        let nom = crate::applis::nom_connu(&f.classe).map(String::from)
            .unwrap_or_else(|| if f.titre.is_empty() { majuscule(f.classe.split_whitespace().last().unwrap_or("Application")) } else { f.titre.clone() });
        let detail = if f.titre == nom { "Ouverte".into() } else { f.titre.clone() };
        liste.push(EnArriere { cle: format!("f:{}", f.id), nom, genre: "appli", detail, jeu: false });
    }
    liste
}

fn fenetres_de(e: &Ecran, cle: &str) -> Vec<Fenetre> {
    let toutes = e.toutes();
    match cle.strip_prefix("f:").and_then(|i| i.parse::<c_ulong>().ok()) {
        // Toutes les fenêtres de la même application.
        Some(id) => {
            let classe = toutes.iter().find(|f| f.id == id).map(|f| f.classe.clone()).unwrap_or_default();
            toutes.into_iter().filter(|f| f.id == id || (!classe.is_empty() && f.classe == classe)).collect()
        }
        None => toutes.into_iter().filter(|f| lanceur(&f.classe) == Some(cle)).collect(),
    }
}

/// Voir ce qui est en arrière-plan : la fenêtre revient, avec le petit rond.
#[tauri::command]
pub fn console_arriere_voir(app: tauri::AppHandle, cle: String) -> Result<(), String> {
    let e = Ecran::ouvrir().ok_or("L'écran ne répond pas.")?;
    let fenetres = fenetres_de(&e, &cle);
    if let Some((c, nom, _)) = LANCEURS.iter().find(|(c, _, _)| *c == cle) {
        SUIVI.lock().unwrap().voulu = Some(c);
        if fenetres.is_empty() {
            // Il tourne sans fenêtre : on lui en demande une.
            attendre_appli(&app, classe_de(c), nom);
            return crate::lance::lance_ouvrir(c.to_string());
        }
    }
    // La plus grande : sa vraie fenêtre, pas une petite notification.
    let f = fenetres.iter().max_by_key(|f| f.l as i64 * f.h as i64).ok_or("Cette fenêtre vient de se fermer.")?;
    let (id, souris) = (f.id, f.genre() != Genre::GrandEcran);
    voir_a_part(app, id, souris);
    Ok(())
}

/// Dans un fil à part, avec sa propre connexion : `voir` attend un instant.
fn voir_a_part(app: tauri::AppHandle, id: c_ulong, souris: bool) {
    std::thread::spawn(move || { if let Some(e) = Ecran::ouvrir() { voir(&app, &e, id, souris); } });
}

fn classe_de(cle: &str) -> &'static str {
    match cle { "epic" => "epicgameslauncher", "heroic" => "heroic", _ => "steam" }
}

/// Ouvrir un lanceur parce qu'on l'a demandé (bibliothèque, installation).
#[tauri::command]
pub fn console_lanceur(app: tauri::AppHandle, cle: String, ouvrir: bool) -> Result<(), String> {
    let (c, nom, _) = LANCEURS.iter().find(|(c, _, _)| *c == cle).ok_or("lanceur inconnu")?;
    attendre_appli(&app, classe_de(c), nom);
    if ouvrir { crate::lance::lance_ouvrir(cle)?; }
    Ok(())
}

/// Fermer pour de bon. Steam a sa propre façon de s'arrêter ; les autres, on
/// ferme leurs fenêtres puis, pour un lanceur, le programme.
#[tauri::command]
pub async fn console_arriere_fermer(cle: String) -> Result<(), String> {
    match cle.as_str() {
        "steam" => {
            let flatpak = sortie("flatpak", &["ps", "--columns=application"]).lines().any(|l| l.trim() == "com.valvesoftware.Steam");
            let mut c = if flatpak { let mut c = Command::new("flatpak"); c.args(["run", "com.valvesoftware.Steam"]); c } else { Command::new("steam") };
            c.arg("-shutdown").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
        }
        "heroic" | "epic" => {
            if let Some(e) = Ecran::ouvrir() { for f in fenetres_de(&e, &cle) { e.fermer(f.id); } }
            std::thread::sleep(Duration::from_millis(1200));
            if cle == "heroic" { let _ = Command::new("flatpak").args(["kill", "com.heroicgameslauncher.hgl"]).stderr(Stdio::null()).status(); }
            let nom = if cle == "epic" { "EpicGamesLaunch" } else { "heroic" };
            let _ = Command::new("pkill").args(["-TERM", "-x", nom]).status();
        }
        _ => {
            let e = Ecran::ouvrir().ok_or("L'écran ne répond pas.")?;
            for f in fenetres_de(&e, &cle) { e.fermer(f.id); }
        }
    }
    let cible = cle.clone();
    // On ne dit « fermé » que si c'est vrai.
    for _ in 0..24 {
        std::thread::sleep(Duration::from_millis(500));
        let la = match LANCEURS.iter().find(|(c, _, _)| *c == cible) {
            Some((_, _, p)) => en_marche().contains(*p),
            None => Ecran::ouvrir().is_some_and(|e| !fenetres_de(&e, &cible).is_empty()),
        };
        if !la { return Ok(()); }
    }
    Err("Elle ne s'est pas fermée : ouvre-la, elle pose peut-être une question.".into())
}

/// Pendant un chargement : voir ce que fait le lanceur.
#[tauri::command]
pub fn console_attente_voir(app: tauri::AppHandle) -> Result<(), String> {
    let origine = match &SUIVI.lock().unwrap().jeu { Some(Quoi::Jeu { origine, .. }) => origine.clone(), _ => return Err("Rien n'est en cours de lancement.".into()) };
    let cle = origine.split('-').next().unwrap_or("").to_string();
    if !LANCEURS.iter().any(|(c, _, _)| *c == cle) { return Err("Ce jeu se lance sans lanceur.".into()); }
    let e = Ecran::ouvrir().ok_or("L'écran ne répond pas.")?;
    let f = fenetres_de(&e, &cle).into_iter().max_by_key(|f| f.l as i64 * f.h as i64).ok_or("Le lanceur n'a pas encore de fenêtre.")?;
    {
        let mut s = SUIVI.lock().unwrap();
        s.voulu = lanceur(&f.classe);
        s.guichet = Some(f.id);
    }
    voir_a_part(app, f.id, true);
    Ok(())
}

#[cfg(test)]
mod essais {
    use super::*;

    fn f(id: c_ulong, classe: &str, plein: bool) -> Fenetre {
        Fenetre { id, classe: classe.into(), titre: "x".into(), normale: true, plein_ecran: plein, l: 800, h: 600, ..Default::default() }
    }

    #[test]
    fn la_manette_suit_la_fenetre() {
        let jeu = f(5, "steam_app_1", true);
        assert_eq!(souris_pour(Some(&jeu), Some(5), None, false, true), Some(false));
        assert_eq!(souris_pour(Some(&f(6, "steamwebhelper steam", false)), Some(5), None, false, false), Some(true));
        // Une demande de mot de passe, en session Console.
        assert_eq!(souris_pour(Some(&f(7, "polkit-mate", false)), None, None, false, true), Some(true));
        // La Console ouverte par-dessus le bureau ne touche pas aux autres.
        assert_eq!(souris_pour(Some(&f(7, "gedit", false)), None, None, false, false), None);
        // Un jeu lancé depuis le bureau garde sa manette ; un navigateur, son rond.
        assert_eq!(souris_pour(Some(&f(8, "supertuxkart", true)), None, None, true, true), Some(false));
        assert_eq!(souris_pour(Some(&f(9, "spotify spotify", true)), None, None, true, true), None);
        assert_eq!(souris_pour(None, None, None, true, true), Some(true));
        assert_eq!(souris_pour(None, None, None, false, true), None);
        // Une deuxième fenêtre du jeu garde la manette ; pas une application.
        assert_eq!(souris_pour(Some(&f(6, "steam_app_1", false)), Some(5), Some("steam_app_1"), false, true), Some(false));
        assert_eq!(souris_pour(Some(&f(6, "gedit", false)), Some(5), Some("steam_app_1"), false, true), Some(true));
    }
}
