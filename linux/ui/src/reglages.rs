//! Les Réglages : tout ce qui se règle, au même endroit — douze pages.
//!
//! Repris de `grenos-parametres` (Python) le 18 novembre. Ce que la fenêtre
//! change, elle le change pour de vrai : la définition par RandR (ecran.py),
//! le son par PipeWire (son.py), l'heure par timedatectl (heure.py), le mot de
//! passe par `grenos-compte`. Ces modules restent : ils sont éprouvés, et le
//! pont (linux/outils, src/pont.rs) les appelle.
//!
//! Les lignes série sont celles d'avant, au mot près — quatre sont EXIGÉES par
//! la construction : « reglages ouvert », « reglages securite : », « reglages
//! composants : », et « reglages son : melangeur ». Comme avant, toutes les
//! pages se remplissent dès l'ouverture (une par une), pas seulement celle
//! qu'on regarde : sinon ces preuves disparaîtraient.

use crate::pont;
use crate::systeme::{dire, lire, privilegie, sortie};
use serde_json::{json, Value};
use std::process::{Command, Stdio};

/// Les fonctions du pont que la page Réglages a le droit d'appeler.
const PERMISES: &[&str] = &[
    "reglages_ecran", "reglages_ecran_appliquer", "reglages_ecran_garder", "reglages_ecran_revenir", "reglages_composants", "reglages_composants_chercher",
    "reglages_affichage", "reglages_affichage_reessayer", "reglages_affichage_confirmer", "reglages_ecran_proposition",
    "reglages_securite", "reglages_son", "reglages_son_regler", "reglages_heure", "reglages_heure_regler",
    "reglages_materiel", "reglages_maj", "reglages_navigateurs", "reglages_navigateur_choisir",
    "reglages_partitions", "reglages_partitions_monter",
];

pub const PAGES: usize = 12;

#[tauri::command]
pub fn reglages_ouvert() {
    dire(&format!("reglages ouvert, {PAGES} pages"));
}

/// Les lignes série que chaque lecture doit dire, comme l'ancienne fenêtre.
fn dire_pour(fonction: &str, v: &Value) {
    match fonction {
        "reglages_ecran" => {
            if let (Some(e), Some(modes)) = (v["ecran"].as_object(), v["modes"].as_array()) {
                let actuelle = e["actuelle"].as_str().unwrap_or("");
                let mode = modes.iter().find(|m| m["taille"] == actuelle).or(modes.first());
                let taux = mode.and_then(|m| m["taux"].as_array()).cloned().unwrap_or_default();
                let annoncees = taux.iter().filter(|t| t["annoncee"] == true).count();
                dire(&format!(
                    "reglages ecran : {}, {} definitions, {} frequences offertes dont {annoncees} annoncees",
                    if actuelle.is_empty() { "inconnue" } else { actuelle },
                    modes.len(),
                    taux.len()
                ));
            }
        }
        "reglages_composants" => {
            if v["present"] == true {
                dire(&format!("reglages composants : {} composant(s) lus par fwupd", v["composants"].as_array().map(|c| c.len()).unwrap_or(0)));
            }
        }
        "reglages_securite" => dire(&format!(
            "reglages securite : clamav {}, signatures {}",
            if v["present"] == true { "present" } else { "absent" },
            if v["signatures"] == true { "presentes" } else { "absentes" }
        )),
        "reglages_son" => {
            for l in v["lignes_serie"].as_array().into_iter().flatten() {
                if let Some(l) = l.as_str() {
                    dire(l);
                }
            }
        }
        _ => {}
    }
}

#[tauri::command]
pub async fn reglages(fonction: String, arguments: Option<Value>) -> Result<Value, String> {
    if !PERMISES.contains(&fonction.as_str()) {
        return Err("réglage inconnu".into());
    }
    let v = pont::appeler(&fonction, arguments.unwrap_or_else(|| json!({})))?;
    dire_pour(&fonction, &v);
    Ok(v)
}

/// La base de signatures de ClamAV : plusieurs centaines de Mo, pas dans
/// l'image, téléchargée ici et seulement à la demande.
#[tauri::command]
pub async fn reglages_signatures() -> Result<Value, String> {
    let p = privilegie();
    let mut arguments: Vec<&str> = vec!["900"];
    arguments.extend(p.iter().map(String::as_str));
    arguments.push("freshclam");
    let reussi = Command::new("timeout").args(&arguments).stdin(Stdio::null()).output().map(|o| o.status.success()).unwrap_or(false);
    // ET ELLE SE TIENT À JOUR ENSUITE (audit du 17 décembre). Une base
    // téléchargée une fois et plus jamais était périmée en quelques jours :
    // l'antivirus disait « rien trouvé » avec des signatures d'il y a des
    // mois. Le service de Debian (clamav-freshclam) ne prend que les
    // différences, quelques fois par jour. Armé seulement APRÈS ce premier
    // téléchargement, que la personne a demandé.
    if reussi {
        let mut armer: Vec<&str> = p.iter().map(String::as_str).collect();
        armer.extend(["systemctl", "enable", "--now", "clamav-freshclam.service"]);
        let (programme, reste) = armer.split_first().ok_or("rien à lancer")?;
        let _ = Command::new(programme).args(reste).stdin(Stdio::null()).output();
    }
    let mut v = pont::appeler("reglages_securite", json!({}))?;
    if !reussi {
        v["souci"] = json!("Le téléchargement n'a pas abouti.");
    }
    Ok(v)
}

/// Le pare-feu (audit du 17 décembre) : allumé par défaut, et la page dit
/// s'il l'est. L'éteindre ou le rallumer passe par `grenos-parefeu`, en
/// administrateur ; le choix est retenu et plus jamais refait seul.
#[tauri::command]
pub async fn reglages_parefeu(actif: bool) -> Result<Value, String> {
    let mut l = privilegie();
    l.extend(["/usr/lib/grenos/grenos-parefeu".into(), (if actif { "activer" } else { "desactiver" }).into()]);
    let (programme, reste) = l.split_first().ok_or("rien à lancer")?;
    let ok = Command::new(programme).args(reste).stdin(Stdio::null()).output().map(|o| o.status.success()).unwrap_or(false);
    dire(&format!("reglages securite : pare-feu {} {}", if actif { "active" } else { "desactive" }, if ok { "" } else { "REFUSE" }));
    let mut v = pont::appeler("reglages_securite", json!({}))?;
    if !ok {
        v["souci"] = json!("Le système a refusé.");
    }
    Ok(v)
}

/// Analyser Téléchargements avec ClamAV, avec les droits de la personne
/// (jamais root : un fichier piégé ouvert par l'analyseur ne gagne rien).
/// Jusqu'ici la page ne savait que télécharger les signatures ; analyser
/// demandait d'ouvrir ClamTk et de le régler.
#[tauri::command]
pub async fn reglages_analyser() -> Result<Value, String> {
    use outils::reglages::securite;
    if !securite::present() {
        return Err("ClamAV n'est pas installé sur cette machine.".into());
    }
    if !securite::signatures().0 {
        return Err("Télécharge d'abord les signatures : sans elles, l'analyse ne trouverait rien.".into());
    }
    let dossier = securite::dossier_analyse();
    if !dossier.is_dir() {
        return Err(format!("Le dossier {} n'existe pas.", dossier.display()));
    }
    let chemin = dossier.to_string_lossy().into_owned();
    let sortie = Command::new("timeout")
        .args(["1800", "nice", "-n", "10", "clamscan", "--recursive", "--infected", "--max-filesize=200M", "--max-scansize=400M", "--", &chemin])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("clamscan : {e}"))?;
    let texte = String::from_utf8_lossy(&sortie.stdout);
    let (infectes, analyses) = securite::lire_analyse(&texte);
    // clamscan : 0 rien, 1 trouvé, 2 erreur (timeout : 124).
    let code = sortie.status.code().unwrap_or(2);
    dire(&format!("reglages securite : analyse de {chemin}, {} fichier(s), {} infecte(s), code {code}", analyses.unwrap_or(0), infectes.len()));
    if code != 0 && code != 1 {
        return Err(if code == 124 { "L'analyse a dépassé trente minutes et a été arrêtée.".into() } else { "L'analyse n'a pas pu se faire.".into() });
    }
    let resume = match (infectes.len(), analyses) {
        (0, Some(n)) => format!("Rien de malveillant dans {n} fichier{} de {chemin}.", if n > 1 { "s" } else { "" }),
        (0, None) => format!("Rien de malveillant dans {chemin}."),
        (k, _) => format!("{k} fichier{} malveillant{} trouvé{} : ne l'ouvre pas, supprime-le.", if k > 1 { "s" } else { "" }, if k > 1 { "s" } else { "" }, if k > 1 { "s" } else { "" }),
    };
    Ok(json!({"resume": resume, "infectes": infectes, "analyses": analyses}))
}

// ---- Partitions ----------------------------------------------------------------

/// Ce qui ÉCRIT sur un disque (23 novembre) : formater, renommer, supprimer,
/// créer. En administrateur, par `grenos-partitions`, qui revérifie TOUT et
/// refuse ce qui fait tourner grenOS. Ici, seulement la forme des arguments :
/// rien de libre n'atteint la ligne de commande.
///
/// `donner` (26 novembre) : réduire une partition à `taille` Mio gardés, et
/// donner la place libérée à grenOS (ext4, ouverte à chaque démarrage).
/// `pour_grenos` fait de même pour une partition créée dans l'espace libre.
pub(crate) fn gestes_partitions(geste: &str, peripherique: &str, systeme: &str, nom: &str, taille: &str, pour_grenos: bool) -> Result<Vec<String>, String> {
    let nom_dev = peripherique.strip_prefix("/dev/").unwrap_or("");
    if nom_dev.is_empty() || !nom_dev.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err("Ce périphérique n'existe pas.".into());
    }
    if nom.chars().count() > 16 || !nom.chars().all(|c| c.is_ascii_alphanumeric() || " -_".contains(c)) {
        return Err("Le nom : 16 caractères au plus, lettres sans accent, chiffres, espaces, - et _.".into());
    }
    let fs_valide = matches!(systeme, "ext4" | "exfat" | "ntfs" | "fat32");
    let mut a = vec![geste.to_string(), peripherique.to_string()];
    match geste {
        "formater" if fs_valide => a.extend([systeme.to_string(), nom.to_string()]),
        "renommer" if !nom.is_empty() => a.push(nom.to_string()),
        "supprimer" => {}
        "creer" if fs_valide && taille.chars().all(|c| c.is_ascii_digit()) && (!pour_grenos || systeme == "ext4") => {
            a.extend([systeme.to_string(), nom.to_string()]);
            if !taille.is_empty() || pour_grenos {
                a.push(taille.to_string());
            }
            if pour_grenos {
                a.push("grenos".into());
            }
        }
        "donner" if !taille.is_empty() && taille.len() <= 12 && taille.chars().all(|c| c.is_ascii_digit()) && !nom.is_empty() => {
            a.extend([taille.to_string(), nom.to_string()]);
        }
        _ => return Err("Demande incomplète.".into()),
    }
    Ok(a)
}

#[tauri::command]
pub async fn reglages_partitions_agir(geste: String, peripherique: String, systeme: Option<String>, nom: Option<String>, taille: Option<String>, grenos: Option<bool>) -> Result<Value, String> {
    let arguments = gestes_partitions(&geste, &peripherique, systeme.as_deref().unwrap_or(""), nom.as_deref().unwrap_or(""), taille.as_deref().unwrap_or(""), grenos.unwrap_or(false))?;
    // Réduire un NTFS plein déplace ses données : des dizaines de minutes,
    // parfois plus. Le couper en plein déplacement abîmerait la partition —
    // « donner » a donc six heures, les autres gestes dix minutes.
    let delai = if geste == "donner" { "21600" } else { "600" };
    let mut commande: Vec<String> = vec![delai.into()];
    commande.extend(privilegie());
    commande.push("/usr/lib/grenos/grenos-partitions".into());
    commande.extend(arguments);
    let sortie = Command::new("timeout").args(&commande).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    let texte = |b: &[u8]| String::from_utf8_lossy(b).trim().lines().last().unwrap_or("").to_string();
    dire(&format!("reglages partitions : {geste} {peripherique} -> {}", if sortie.status.success() { "fait" } else { "refuse" }));
    let mut v = pont::appeler("reglages_partitions", json!({}))?;
    if sortie.status.success() {
        v["fait"] = json!(texte(&sortie.stdout[..]));
    } else {
        let erreur = texte(&sortie.stderr[..]);
        // pkexec fermé sans mot de passe : code 126, rien d'autre à dire.
        v["souci"] = json!(if sortie.status.code() == Some(126) || erreur.is_empty() { "Annulé : le mot de passe n'a pas été donné.".to_string() } else { erreur });
    }
    Ok(v)
}

// ---- Réseau ------------------------------------------------------------------

#[tauri::command]
pub async fn reglages_reseau() -> String {
    let etat = sortie("nmcli", &["-t", "-f", "STATE", "general"]);
    match etat.trim() {
        "connected" => "connecté".into(),
        "disconnected" => "déconnecté".into(),
        "connecting" => "connexion en cours".into(),
        "" => "inconnu".into(),
        autre => autre.into(),
    }
}

// ---- Compte ------------------------------------------------------------------

const COMPTE: &str = "/usr/lib/grenos/grenos-compte";

fn login() -> String {
    crate::systeme::identite()["login"].clone()
}

#[tauri::command]
pub async fn reglages_compte() -> Value {
    // `passwd -S` lit la base des mots de passe : en root, sans rien demander
    // tant qu'aucun mot de passe n'existe. S'il refuse, c'est qu'il y en a un.
    let qui = login();
    let s = Command::new("sudo").args(["-n", "passwd", "-S", &qui]).output();
    let protege = match s {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).split_whitespace().nth(1) == Some("P"),
        _ => true,
    };
    let id = crate::systeme::identite();
    json!({ "protege": protege, "adresse": crate::systeme::adresse(), "nom": id["nom"] })
}

fn en_root(arguments: &[&str], entree: &str) -> Result<(), String> {
    use std::io::Write;
    let p = privilegie();
    let mut c = Command::new(&p[0]);
    c.args(&p[1..]).arg(COMPTE).args(arguments).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut enfant = c.spawn().map_err(|e| e.to_string())?;
    if let Some(mut e) = enfant.stdin.take() {
        let _ = e.write_all(entree.as_bytes());
    }
    let fin = enfant.wait_with_output().map_err(|e| e.to_string())?;
    if fin.status.success() {
        Ok(())
    } else {
        let t = String::from_utf8_lossy(&fin.stderr).trim().to_string();
        Err(if t.is_empty() { "Le système a refusé.".into() } else { t })
    }
}

#[tauri::command]
pub async fn reglages_mot_de_passe(premier: String, second: String) -> Result<String, String> {
    if premier.chars().count() < 4 {
        return Err("Quatre caractères au minimum.".into());
    }
    if premier != second {
        return Err("Les deux ne sont pas identiques.".into());
    }
    if premier.contains('\n') {
        return Err("Un mot de passe tient sur une ligne.".into());
    }
    en_root(&["definir", &login()], &format!("{premier}\n"))?;
    Ok("C'est fait. Il sera demandé à la prochaine ouverture.".into())
}

#[tauri::command]
pub async fn reglages_retirer_mot_de_passe() -> Result<String, String> {
    en_root(&["effacer", &login()], "")?;
    Ok("Retiré : la session s'ouvrira toute seule.".into())
}

// ---- Apparence -----------------------------------------------------------------

#[tauri::command]
pub fn reglages_theme(moment: String) -> Result<(), String> {
    if moment != "nuit" && moment != "jour" {
        return Err("thème inconnu".into());
    }
    crate::systeme::detacher("grenos-theme", &[&moment])
}

const IMAGES: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp"];

/// Les images de la personne, pour le fond d'écran : ses dossiers Images,
/// Bureau et Téléchargements (sans descendre), les plus récentes d'abord.
#[tauri::command]
pub async fn reglages_fonds() -> Vec<Value> {
    let maison = std::env::var("HOME").unwrap_or_default();
    let mut trouvees: Vec<(std::time::SystemTime, String, String)> = Vec::new();
    for dossier in ["Images", "Bureau", "Téléchargements"] {
        let Ok(entrees) = std::fs::read_dir(format!("{maison}/{dossier}")) else { continue };
        for e in entrees.flatten() {
            let chemin = e.path();
            let bonne = chemin.extension().and_then(|x| x.to_str()).map(|x| IMAGES.contains(&x.to_lowercase().as_str())).unwrap_or(false);
            if !bonne {
                continue;
            }
            let quand = e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
            trouvees.push((quand, format!("{dossier}/{}", e.file_name().to_string_lossy()), chemin.to_string_lossy().into_owned()));
        }
    }
    trouvees.sort_by(|a, b| b.0.cmp(&a.0));
    let actuel = lire(&format!("{maison}/.config/grenos/fond")).trim().to_string();
    trouvees.into_iter().take(60).map(|(_, nom, chemin)| json!({ "nom": nom, "actuel": chemin == actuel, "chemin": chemin })).collect()
}

/// Le vrai sélecteur de fichiers de GTK (celui de l'ancienne fenêtre), ouvert
/// sur le dossier Images, filtré sur les images. Rend le chemin choisi, déjà
/// posé en fond, ou None si la personne a annulé. Commande synchrone : elle
/// tourne sur le fil principal, celui de GTK.
#[cfg(target_os = "linux")]
#[tauri::command]
pub fn reglages_parcourir_fond(fenetre: tauri::WebviewWindow) -> Result<Option<String>, String> {
    use gtk::prelude::*;
    let parent = fenetre.gtk_window().ok();
    let boite = gtk::FileChooserNative::new(Some("Choisir un fond d'écran"), parent.as_ref(), gtk::FileChooserAction::Open, Some("Choisir"), Some("Annuler"));
    let filtre = gtk::FileFilter::new();
    filtre.set_name(Some("Images"));
    for e in IMAGES {
        filtre.add_pattern(&format!("*.{e}"));
        filtre.add_pattern(&format!("*.{}", e.to_uppercase()));
    }
    boite.add_filter(filtre);
    let maison = std::env::var("HOME").unwrap_or_default();
    let images = std::path::Path::new(&maison).join("Images");
    let _ = boite.set_current_folder(if images.is_dir() { images } else { std::path::PathBuf::from(&maison) });
    let reponse = boite.run();
    let choisi = boite.filename();
    boite.destroy();
    if reponse != gtk::ResponseType::Accept {
        return Ok(None);
    }
    let Some(chemin) = choisi.map(|p| p.to_string_lossy().into_owned()) else { return Ok(None) };
    reglages_fond(chemin.clone())?;
    Ok(Some(chemin))
}

#[cfg(not(target_os = "linux"))]
#[tauri::command]
pub fn reglages_parcourir_fond(_fenetre: tauri::WebviewWindow) -> Result<Option<String>, String> {
    Err("Le sélecteur de fichiers n'existe que sous Linux.".into())
}

#[tauri::command]
pub fn reglages_fond(chemin: String) -> Result<(), String> {
    // Une image qui existe, n'importe où (le sélecteur peut montrer
    // /usr/share/backgrounds) — ou "" pour revenir au fond de grenOS.
    let p = std::path::Path::new(&chemin);
    let permis = chemin.is_empty()
        || (p.is_absolute()
            && !chemin.contains("/../")
            && p.extension().and_then(|x| x.to_str()).map(|x| IMAGES.contains(&x.to_lowercase().as_str())).unwrap_or(false)
            && p.is_file());
    if !permis {
        return Err("Cette image n'est pas utilisable.".into());
    }
    let maison = std::env::var("HOME").unwrap_or_default();
    let reglages = format!("{maison}/.config/grenos");
    std::fs::create_dir_all(&reglages).map_err(|e| e.to_string())?;
    let fichier = format!("{reglages}/fond");
    if chemin.is_empty() {
        let _ = std::fs::remove_file(&fichier);
    } else {
        std::fs::write(&fichier, format!("{chemin}\n")).map_err(|e| e.to_string())?;
    }
    crate::systeme::detacher("grenos-fond", &[])
}

// ---- F8 : la taille de l'affichage (DPI) ------------------------------------------

/// Les échelles proposées, en points par pouce : 100 % à 200 %. Rien entre
/// deux : une valeur bizarre (103 %) floute le texte de certains programmes.
const DPI: &[u32] = &[96, 108, 120, 144, 168, 192];

fn xresources() -> std::path::PathBuf {
    std::path::Path::new(&std::env::var("HOME").unwrap_or_default()).join(".Xresources")
}

pub(crate) fn dpi_de(texte: &str) -> u32 {
    texte
        .lines()
        .find_map(|l| l.trim().strip_prefix("Xft.dpi:").and_then(|v| v.trim().parse().ok()))
        .unwrap_or(96)
}

/// Remplace (ou ajoute) la ligne Xft.dpi, sans toucher au reste du fichier.
pub(crate) fn avec_dpi(texte: &str, dpi: u32) -> String {
    let mut lignes: Vec<String> = texte.lines().filter(|l| !l.trim().starts_with("Xft.dpi:")).map(String::from).collect();
    lignes.push(format!("Xft.dpi: {dpi}"));
    lignes.join("\n") + "\n"
}

#[tauri::command]
pub fn reglages_dpi_lire() -> u32 {
    dpi_de(&lire(&xresources().to_string_lossy()))
}

/// La taille de tout l'affichage. Écrite dans ~/.Xresources — que la session
/// relit à chaque ouverture (Xsession, 30x11-common_xresources) — et passée
/// tout de suite à `xrdb` : les fenêtres OUVERTES ENSUITE la prennent ; la
/// barre et le bureau, au prochain démarrage de session. La page le dit.
#[tauri::command]
pub fn reglages_dpi(dpi: u32) -> Result<String, String> {
    if !DPI.contains(&dpi) {
        return Err("Taille non proposée.".into());
    }
    let chemin = xresources();
    let neuf = avec_dpi(&lire(&chemin.to_string_lossy()), dpi);
    std::fs::write(&chemin, &neuf).map_err(|e| e.to_string())?;
    let _ = Command::new("xrdb").args(["-merge", &chemin.to_string_lossy()]).status();
    dire(&format!("reglages ecran : taille {} %", dpi * 100 / 96));
    Ok(format!("Taille {} %. Les fenêtres ouvertes à partir de maintenant la prennent ; la barre et le bureau, à la prochaine ouverture de session.", dpi * 100 / 96))
}

// ---------------------------------------------------------- G12 : le dock

/// La disposition de la barre : « barre » (pleine largeur) ou « dock ».
/// Le dock par défaut (19 novembre) : seul « barre » ramène la barre
/// pleine largeur — la même règle que natif::dock_selon.
fn disposition_de(texte: &str) -> &'static str {
    if texte.trim() == "barre" { "barre" } else { "dock" }
}

#[tauri::command]
pub fn reglages_barre_lire() -> String {
    let maison = std::env::var("HOME").unwrap_or_default();
    disposition_de(&lire(&format!("{maison}/.config/grenos/barre"))).to_string()
}

/// Changer de disposition, et que ça se voie TOUT DE SUITE : on arrête la
/// barre, grenos-veilleur la relance (une seconde), et elle relit le réglage
/// en démarrant. Plutôt qu'un signal qui la rebâtirait en place : la barre
/// pose sa bande réservée et sa forme à la création, et un état à moitié
/// défait est exactement ce qu'on ne voit qu'une fois en panne.
#[tauri::command]
pub fn reglages_barre(disposition: String) -> Result<String, String> {
    if !["barre", "dock"].contains(&disposition.as_str()) {
        return Err("Disposition inconnue.".into());
    }
    crate::systeme::ecrire_reglage("barre", &disposition)?;
    let _ = Command::new("pkill").args(["-TERM", "-f", "grenos-shell-natif"]).status();
    dire(&format!("reglages : barre en {disposition}"));
    Ok(if disposition == "dock" {
        "Dock : la barre flotte, centrée, et ne prend que la place de ce qu'elle porte.".into()
    } else {
        "Barre : pleine largeur, collée en bas de l'écran.".into()
    })
}

/// Les dispositions en glissant une fenêtre (20 novembre) : allumées sauf
/// « non » dans ~/.config/grenos/dispositions. La barre relit ce fichier à
/// chaque glissement : pas besoin de la relancer.
#[tauri::command]
pub fn reglages_dispositions_lire() -> bool {
    let maison = std::env::var("HOME").unwrap_or_default();
    lire(&format!("{maison}/.config/grenos/dispositions")).trim() != "non"
}

#[tauri::command]
pub fn reglages_dispositions(actif: bool) -> Result<String, String> {
    crate::systeme::ecrire_reglage("dispositions", if actif { "oui" } else { "non" })?;
    dire(&format!("reglages : dispositions {}", if actif { "allumees" } else { "coupees" }));
    Ok(if actif {
        "En faisant glisser une fenêtre vers le haut, la barre des dispositions apparaît : lâche la fenêtre sur une case.".into()
    } else {
        "Plus de barre des dispositions en faisant glisser une fenêtre.".into()
    })
}

// ------------------------------------------- la clé de sécurité (FIDO2/U2F)
//
// 19 novembre, Grenofar : « ajoute un système de clé d'accès » (une clé de
// sécurité, pour la connexion). pam_u2f la lit dans ~/.config/Yubico/u2f_keys,
// une ligne par compte : « compte:clé1:clé2… ». Le profil PAM
// (usr/share/pam-configs/grenos-cle-securite) la rend SUFFISANTE, pas
// obligatoire : toucher la clé, ou à défaut taper le mot de passe. Personne
// ne s'enferme dehors en perdant sa clé.

fn fichier_cles() -> std::path::PathBuf {
    let maison = std::env::var("HOME").unwrap_or_else(|_| "/root".into());
    std::path::PathBuf::from(maison).join(".config/Yubico/u2f_keys")
}

fn utilisateur() -> String {
    std::env::var("USER").unwrap_or_default()
}

/// Combien de clés ce compte a enregistrées.
fn nombre_cles(contenu: &str, compte: &str) -> usize {
    contenu.lines()
        .find(|l| l.split(':').next() == Some(compte))
        .map(|l| l.split(':').skip(1).filter(|c| !c.trim().is_empty()).count())
        .unwrap_or(0)
}

/// Ajouter ce que pamu2fcfg a rendu : une ligne neuve (« compte:clé ») si le
/// compte n'en avait pas, sinon la clé au bout de sa ligne (« :clé », rendu
/// par `pamu2fcfg -n`). Les autres comptes ne sont pas touchés.
fn ajouter_cle(contenu: &str, compte: &str, rendu: &str) -> String {
    let rendu = rendu.trim();
    let mut lignes: Vec<String> = contenu.lines().filter(|l| !l.trim().is_empty()).map(String::from).collect();
    // Ce que pamu2fcfg a rendu, ramené à la clé seule (sans « compte: »).
    let prefixe = format!("{compte}:");
    let cle = rendu.strip_prefix(prefixe.as_str()).or_else(|| rendu.strip_prefix(':')).unwrap_or(rendu);
    match lignes.iter_mut().find(|l| l.split(':').next() == Some(compte)) {
        Some(l) => {
            l.push(':');
            l.push_str(cle);
        }
        None => lignes.push(format!("{compte}:{cle}")),
    }
    lignes.join("\n") + "\n"
}

/// Retirer toutes les clés de ce compte (et seulement les siennes).
fn retirer_cles(contenu: &str, compte: &str) -> String {
    let reste: Vec<&str> = contenu.lines().filter(|l| !l.trim().is_empty() && l.split(':').next() != Some(compte)).collect();
    if reste.is_empty() { String::new() } else { reste.join("\n") + "\n" }
}

fn ecrire_cles(contenu: &str) -> Result<(), String> {
    let chemin = fichier_cles();
    if let Some(d) = chemin.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::write(&chemin, contenu).map_err(|e| e.to_string())?;
    // Lisible par la personne seule : pam_u2f refuse un fichier ouvert aux autres.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&chemin, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

#[tauri::command]
pub fn reglages_cle_etat() -> Value {
    let contenu = std::fs::read_to_string(fichier_cles()).unwrap_or_default();
    let outil = Command::new("sh").args(["-c", "command -v pamu2fcfg"]).output().map(|o| o.status.success()).unwrap_or(false);
    json!({ "outil": outil, "cles": nombre_cles(&contenu, &utilisateur()) })
}

/// Enregistrer une clé : pamu2fcfg attend qu'on la TOUCHE (30 s au plus).
#[tauri::command]
pub async fn reglages_cle_ajouter() -> Result<String, String> {
    let compte = utilisateur();
    if compte.is_empty() {
        return Err("Compte inconnu.".into());
    }
    let contenu = std::fs::read_to_string(fichier_cles()).unwrap_or_default();
    let deja = nombre_cles(&contenu, &compte) > 0;
    let mut c = Command::new("timeout");
    c.args(["30", "pamu2fcfg"]);
    if deja { c.arg("-n"); } else { c.args(["-u", &compte]); }
    let sortie = c.output().map_err(|_| "pamu2fcfg n'est pas installé.".to_string())?;
    let rendu = String::from_utf8_lossy(&sortie.stdout).trim().to_string();
    if !sortie.status.success() || rendu.is_empty() {
        return Err("Aucune clé touchée dans les 30 secondes, ou clé non reconnue. Branche-la, puis touche-la quand elle clignote.".into());
    }
    ecrire_cles(&ajouter_cle(&contenu, &compte, &rendu))?;
    dire(&format!("reglages : cle de securite enregistree ({} au total)", nombre_cles(&std::fs::read_to_string(fichier_cles()).unwrap_or_default(), &compte)));
    Ok("Clé enregistrée. À l'ouverture de session et pour les gestes d'administrateur, toucher la clé suffit ; le mot de passe marche toujours.".into())
}

#[tauri::command]
pub fn reglages_cle_retirer() -> Result<String, String> {
    let contenu = std::fs::read_to_string(fichier_cles()).unwrap_or_default();
    ecrire_cles(&retirer_cles(&contenu, &utilisateur()))?;
    dire("reglages : cles de securite retirees");
    Ok("Clés retirées. Le mot de passe reste le seul moyen.".into())
}

// ------------------------------------------- les clés d'accès (passkeys)
//
// 4 décembre, Grenofar : « un système de clé d'accès, direct dans le PC ou un
// QR code à scanner pour en utiliser une depuis son mobile, comme Windows ».
// Les clés vivent dans ~/.local/share/grenos/cles-acces.json (écrit par
// /usr/lib/grenos/cles_acces.py). Cette page les liste et les oublie ; elle
// ne montre JAMAIS la clé privée.

fn fichier_cles_acces() -> std::path::PathBuf {
    let maison = std::env::var("HOME").unwrap_or_else(|_| "/root".into());
    std::path::PathBuf::from(maison).join(".local/share/grenos/cles-acces.json")
}

/// Ce qu'on peut montrer d'une clé : le site, le compte, les dates.
fn cles_acces_publiques(contenu: &str) -> Vec<Value> {
    let v: Value = serde_json::from_str(contenu).unwrap_or(Value::Null);
    v["cles"].as_array().map(|cles| cles.iter().map(|c| json!({
        "id": c["id"].as_str().unwrap_or(""),
        "site": c["site"].as_str().unwrap_or(""),
        "nom": c["utilisateur"]["nom"].as_str().unwrap_or(""),
        "affiche": c["utilisateur"]["affiche"].as_str().unwrap_or(""),
        "cree": c["cree"].as_str().unwrap_or(""),
        "utilise": c["utilise"].as_str().unwrap_or(""),
    })).collect()).unwrap_or_default()
}

fn sans_cle_acces(contenu: &str, id: &str) -> Option<String> {
    let mut v: Value = serde_json::from_str(contenu).ok()?;
    let cles = v["cles"].as_array_mut()?;
    let avant = cles.len();
    cles.retain(|c| c["id"].as_str() != Some(id));
    if cles.len() == avant { return None; }
    serde_json::to_string_pretty(&v).ok()
}

#[tauri::command]
pub fn reglages_cles_acces() -> Value {
    let contenu = std::fs::read_to_string(fichier_cles_acces()).unwrap_or_default();
    let pret = std::path::Path::new("/run/grenos-cles-acces/relais.sock").exists();
    json!({ "pret": pret, "cles": cles_acces_publiques(&contenu) })
}

#[tauri::command]
pub fn reglages_cle_acces_oublier(id: String) -> Result<String, String> {
    let chemin = fichier_cles_acces();
    let contenu = std::fs::read_to_string(&chemin).map_err(|_| "Aucune clé d'accès sur ce PC.".to_string())?;
    let neuf = sans_cle_acces(&contenu, &id).ok_or("Cette clé d'accès n'existe plus.")?;
    let provisoire = chemin.with_extension("json.neuf");
    std::fs::write(&provisoire, neuf).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&provisoire, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&provisoire, &chemin).map_err(|e| e.to_string())?;
    dire("reglages : cle d'acces oubliee");
    Ok("Clé d'accès supprimée de ce PC. Pense à la retirer aussi dans les réglages du site.".into())
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn les_cles_s_ajoutent_au_bon_compte_et_se_retirent() {
        let a = ajouter_cle("", "lea", "lea:K1,P1,es256,+presence");
        assert_eq!(a, "lea:K1,P1,es256,+presence\n");
        assert_eq!(nombre_cles(&a, "lea"), 1);
        // Une deuxième clé : pamu2fcfg -n rend « :clé », au bout de la ligne.
        let b = ajouter_cle(&format!("tom:T1\n{a}"), "lea", ":K2,P2,es256,+presence");
        assert_eq!(nombre_cles(&b, "lea"), 2);
        assert_eq!(nombre_cles(&b, "tom"), 1, "les autres comptes ne bougent pas");
        let c = retirer_cles(&b, "lea");
        assert_eq!(nombre_cles(&c, "lea"), 0);
        assert_eq!(c, "tom:T1\n");
        assert_eq!(retirer_cles("lea:K1\n", "lea"), "");
    }

    #[test]
    fn les_cles_d_acces_se_listent_sans_secret_et_s_oublient() {
        let contenu = r#"{"cles":[{"id":"A","site":"exemple.org","utilisateur":{"id":"u","nom":"lea","affiche":"Léa"},"privee":"secret","cree":"2026-12-04 10:00","utilise":""},{"id":"B","site":"autre.org","utilisateur":{"id":"v","nom":"tom"},"privee":"secret2"}],"telephone":[]}"#;
        let liste = cles_acces_publiques(contenu);
        assert_eq!(liste.len(), 2);
        assert_eq!(liste[0]["affiche"], "Léa");
        assert!(!serde_json::to_string(&liste).unwrap().contains("secret"), "jamais la clé privée");
        let reste = sans_cle_acces(contenu, "A").unwrap();
        assert_eq!(cles_acces_publiques(&reste).len(), 1);
        assert!(reste.contains("telephone"), "le reste du fichier ne bouge pas");
        assert!(sans_cle_acces(contenu, "Z").is_none());
        assert!(cles_acces_publiques("").is_empty());
    }

    #[test]
    fn la_disposition_ne_connait_que_deux_mots() {
        assert_eq!(disposition_de("dock
"), "dock");
        assert_eq!(disposition_de(""), "dock");
        assert_eq!(disposition_de("n'importe quoi"), "dock");
        assert_eq!(disposition_de("barre
"), "barre");
    }

    #[test]
    fn dpi_garde_le_reste() {
        assert_eq!(dpi_de(""), 96);
        assert_eq!(dpi_de("Xcursor.size: 24\nXft.dpi: 144\n"), 144);
        assert_eq!(avec_dpi("Xcursor.size: 24\nXft.dpi: 96\n", 120), "Xcursor.size: 24\nXft.dpi: 120\n");
        assert_eq!(avec_dpi("", 192), "Xft.dpi: 192\n");
    }

    #[test]
    fn seules_les_fonctions_des_reglages() {
        assert!(PERMISES.iter().all(|f| f.starts_with("reglages_")));
        assert!(!PERMISES.contains(&"hub_diagnostic"));
    }
}

#[cfg(test)]
mod tests_partitions {
    use super::gestes_partitions;

    #[test]
    fn rien_de_libre_n_atteint_la_commande() {
        assert_eq!(gestes_partitions("formater", "/dev/sdd1", "exfat", "Cle", "", false).unwrap(), ["formater", "/dev/sdd1", "exfat", "Cle"]);
        assert_eq!(gestes_partitions("creer", "/dev/sda", "ext4", "", "5000", false).unwrap(), ["creer", "/dev/sda", "ext4", "", "5000"]);
        assert_eq!(gestes_partitions("supprimer", "/dev/nvme0n1p4", "", "", "", false).unwrap(), ["supprimer", "/dev/nvme0n1p4"]);
        assert!(gestes_partitions("formater", "/dev/../sda", "ext4", "", "", false).is_err());
        assert!(gestes_partitions("formater", "/dev/sda1; rm", "ext4", "", "", false).is_err());
        assert!(gestes_partitions("formater", "/dev/sda1", "btrfs", "", "", false).is_err());
        assert!(gestes_partitions("formater", "/dev/sda1", "ext4", "$(x)", "", false).is_err());
        assert!(gestes_partitions("creer", "/dev/sda", "ext4", "", "12G", false).is_err());
        assert!(gestes_partitions("effacer", "/dev/sda", "", "", "", false).is_err());
        assert!(gestes_partitions("renommer", "/dev/sda1", "", "", "", false).is_err());
    }

    #[test]
    fn donner_de_la_place_a_grenos() {
        // Réduire sda1 à 1 Tio gardé ; la place libérée devient « Jeux », pour grenOS.
        assert_eq!(gestes_partitions("donner", "/dev/sda1", "", "Jeux", "1048576", false).unwrap(), ["donner", "/dev/sda1", "1048576", "Jeux"]);
        assert!(gestes_partitions("donner", "/dev/sda1", "", "Jeux", "", false).is_err());
        assert!(gestes_partitions("donner", "/dev/sda1", "", "", "1000", false).is_err());
        assert!(gestes_partitions("donner", "/dev/sda1", "", "Jeux", "-1", false).is_err());
        assert!(gestes_partitions("donner", "/dev/sda1", "", "Jeux", "99999999999999", false).is_err());
        // Une partition créée pour grenOS : ext4 seulement, la taille vide reste un argument.
        assert_eq!(gestes_partitions("creer", "/dev/sda", "ext4", "Jeux", "", true).unwrap(), ["creer", "/dev/sda", "ext4", "Jeux", "", "grenos"]);
        assert_eq!(gestes_partitions("creer", "/dev/sda", "ext4", "Jeux", "5000", true).unwrap(), ["creer", "/dev/sda", "ext4", "Jeux", "5000", "grenos"]);
        assert!(gestes_partitions("creer", "/dev/sda", "ntfs", "Jeux", "", true).is_err());
    }
}
