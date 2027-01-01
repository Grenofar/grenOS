//! L'assistant de première configuration, côté système.
//!
//! CE PROGRAMME EST LE SEUL DONT UNE PANNE EMPÊCHE D'ENTRER DANS LA MACHINE.
//! Trois règles en découlent, reprises de la version Python qu'il remplace :
//!
//! * le renommage du compte est porté ligne pour ligne — c'est du code qui a
//!   déjà démarré des centaines de machines, ce n'est pas le moment d'innover ;
//! * si le renommage échoue, on garde l'ancien compte plutôt que d'ouvrir une
//!   session vers un compte qui n'existe pas ;
//! * le lanceur (`grenos-premier-lanceur`) rebascule sur l'assistant Python
//!   si cette fenêtre ne s'affiche pas ou se termine sans avoir nommé la
//!   machine. Une interface plus belle ne vaut pas une machine fermée.

use crate::materiel;
use crate::systeme::{dire, reussit, sortie};
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};
use tauri::Emitter;

pub use outils::premier::{
    donnees, en_login, nom_affiche_sur, preinstalle, probleme, probleme_de_forme, Clavier, Donnees, Preinstalle,
    FILE_DES_TRAVAUX, MACHINE, PRET, REGLAGES,
};

/// Le renommage du compte : le code commun (linux/outils, src/premier.rs),
/// avec la façon de dire de grenos-ui.
fn appliquer(login: &str, affiche: &str, clavier: &Clavier) -> String {
    outils::premier::appliquer(login, affiche, clavier, &dire)
}

fn reprendre(p: &Preinstalle) -> Result<String, String> {
    outils::premier::reprendre(p, &dire)
}

/// Le mot de passe, passé par l'entrée standard à `grenos-compte`, qui règle
/// aussi l'administration et l'ouverture de la session.
fn poser_mot_de_passe(login: &str, mot: &str, auto: bool) -> bool {
    let Ok(mut enfant) = Command::new("/usr/lib/grenos/grenos-compte")
        .args(["definir", login, crate::mot_de_passe::mot_ouverture(auto)])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    if let Some(mut entree) = enfant.stdin.take() {
        let _ = writeln!(entree, "{mot}");
    }
    enfant.wait().map(|s| s.success()).unwrap_or(false)
}

/// Le thème, l'accent et le niveau d'effets, dans le compte de la personne.
/// « auto » ne s'écrit pas : l'absence de fichier veut dire « laisse grenOS
/// décider », et c'est ce que `grenosui.palette()` comprend.
fn poser_apparence(login: &str, reponses: &BTreeMap<String, String>) {
    let dossier = format!("/home/{login}/.config/grenos");
    if fs::create_dir_all(&dossier).is_err() {
        return;
    }
    if let Some(theme) = reponses.get("apparence").filter(|t| *t == "jour" || *t == "nuit") {
        let _ = fs::write(format!("{dossier}/theme"), format!("{theme}\n"));
    }
    for cle in ["accent", "effets"] {
        if let Some(v) = reponses.get(cle).filter(|v| !v.is_empty()) {
            let _ = fs::write(format!("{dossier}/{cle}"), format!("{v}\n"));
        }
    }
    let _ = Command::new("chown")
        .args(["-R", &format!("{login}:{login}"), &format!("/home/{login}/.config")])
        .status();
}

fn garder_choix(reponses: &BTreeMap<String, String>) {
    let mut texte = String::from("# Les réponses de l'assistant de première configuration.\n");
    for (cle, valeur) in reponses {
        texte.push_str(&format!("{cle}={valeur}\n"));
    }
    let _ = fs::create_dir_all("/etc/grenos");
    let _ = fs::write(REGLAGES, texte);
}

/// I11 — ENFIN APPLIQUÉ. L'assistant Python rangeait ce choix dans un fichier
/// que personne ne relisait : « Automatiques (recommandé) » n'allumait rien.
fn regler_majs(mode: &str) {
    let mode = match mode {
        "manuelles" => mode,
        _ => "automatiques",
    };
    let ok = reussit("/usr/lib/grenos/grenos-maj-reglage", &["mode", mode]);
    dire(&format!("premier : mises a jour reglees sur {mode}{}", if ok { "" } else { " — REFUSE" }));
}

/// I13 — les sauvegardes. « externe » allume le minuteur de session de
/// grenos-sauvegarde pour TOUS les comptes (`--global`) : une copie par jour
/// dès qu'un disque externe est branché, relue pour vérifier qu'elle se
/// restaure. Rien n'est allumé sans le choix explicite.
fn regler_sauvegardes(mode: &str) {
    if mode != "externe" {
        return;
    }
    let ok = reussit("systemctl", &["--global", "enable", "grenos-sauvegarde.timer"]);
    let _ = fs::write("/etc/grenos/sauvegardes", "externe
");
    dire(&format!("premier : sauvegardes quotidiennes vers disque externe{}", if ok { "" } else { " — minuteur REFUSE" }));
}

/// Faut-il allumer le pare-feu ? OUI par défaut sur un grenOS qui vient d'être
/// installé (1er janvier 2027) : rien n'y sert encore à personne, donc rien
/// n'est coupé. Le parcours Dev peut le refuser. Sur la clé d'essai, seulement
/// s'il est demandé. Les machines déjà installées, elles, ne bougent pas : un
/// pare-feu qui apparaît avec une mise à jour couperait un PC devenu serveur.
fn parefeu_voulu(reponses: &BTreeMap<String, String>, sur_cle: bool) -> bool {
    let dev = reponses.get("parcours").is_some_and(|p| p == "dev");
    if dev { reponses.get("parefeu").is_none_or(|p| p == "actif") } else { !sur_cle }
}

/// Le même geste que Réglages › Sécurité : entrant refusé, sauf ce qui vient
/// des appareils de la maison (GrenLink, KDE Connect, Steam).
fn regler_parefeu(reponses: &BTreeMap<String, String>) {
    if parefeu_voulu(reponses, crate::systeme::sur_cle()) {
        let ok = reussit("/usr/lib/grenos/grenos-parefeu", &["activer"]);
        dire(&format!("premier : pare-feu {}", if ok { "actif, entrant refuse" } else { "PAS active (ufw a refuse)" }));
    }
}

/// I17 — ce que le parcours Dev choisit en plus, appliqué pour de vrai. Les
/// écrans ne sont montrés qu'en Dev ; on n'applique rien hors de ce parcours,
/// même si une valeur par défaut traîne dans les réponses.
fn regler_dev(reponses: &BTreeMap<String, String>) {
    if reponses.get("parcours").map(|s| s.as_str()) != Some("dev") {
        return;
    }
    let v = |c: &str, d: &str| reponses.get(c).cloned().unwrap_or_else(|| d.to_string());

    // Les journaux : une taille et une durée, dans un fichier qui passe après
    // le nôtre (10-grenos-persistant.conf) et l'emporte donc.
    let (taille, duree) = match v("journaux", "mois").as_str() {
        "semaine" => ("50M", "1week"),
        "trimestre" => ("500M", "3month"),
        _ => ("100M", "1month"),
    };
    let _ = fs::create_dir_all("/etc/systemd/journald.conf.d");
    let _ = fs::write(
        "/etc/systemd/journald.conf.d/60-grenos-choix.conf",
        format!("# Choisi au premier démarrage (parcours Dev).
[Journal]
SystemMaxUse={taille}
MaxRetentionSec={duree}
"),
    );
    let _ = reussit("systemctl", &["restart", "systemd-journald"]);

    // L'échange : zram, et quand y puiser.
    if v("echange", "zram") == "aucun" {
        let _ = reussit("systemctl", &["disable", "--now", "zramswap.service"]);
    }
    let swappiness = if v("swappiness", "equilibre") == "reactif" { 10 } else { 60 };
    let _ = fs::create_dir_all("/etc/sysctl.d");
    let _ = fs::write("/etc/sysctl.d/60-grenos-choix.conf", format!("# Choisi au premier démarrage (parcours Dev).
vm.swappiness = {swappiness}
"));
    let _ = reussit("sysctl", &["-w", &format!("vm.swappiness={swappiness}")]);
    dire(&format!("premier : dev — journaux {taille}/{duree}, echange {}, swappiness {swappiness}", v("echange", "zram")));
}

fn deposer_les_travaux(reponses: &BTreeMap<String, String>, donnees: &Donnees) {
    let mut travaux: Vec<(String, Vec<String>)> = Vec::new();
    let mut choisies: Vec<String> = reponses
        .get("applications").map(|s| s.as_str()).unwrap_or("")
        .split(',').filter(|c| !c.is_empty()).map(String::from).collect();
    if let Some(usage) = donnees.usages.iter().find(|u| Some(&u.cle) == reponses.get("usage")) {
        for p in &usage.paquets {
            if !choisies.contains(p) {
                choisies.push(p.clone());
            }
        }
    }
    choisies.sort();
    if !choisies.is_empty() {
        travaux.push(("Installer les applications choisies".into(),
                      vec!["/usr/lib/grenos/grenos-installer-choix".into(), choisies.join(",")]));
    }
    if reponses.get("optimiser").map(|s| s.as_str()) == Some("oui") {
        travaux.push(("Régler la machine pour la performance".into(),
                      vec!["/usr/lib/grenos/grenos-performances".into()]));
    }
    if travaux.is_empty() {
        dire("premier : aucun travail a deposer — rien n a ete demande");
        return;
    }
    for (intitule, commande) in travaux {
        let mut arguments = vec!["20".to_string(), FILE_DES_TRAVAUX.into(), intitule.clone()];
        arguments.extend(commande);
        match Command::new("timeout").args(&arguments).output() {
            Ok(fin) if fin.status.success() => dire(&format!("premier : travail depose — {intitule}")),
            Ok(fin) => dire(&format!("premier : travail « {intitule} » refuse par la file — {}",
                                     String::from_utf8_lossy(&fin.stderr).trim().chars().take(80).collect::<String>())),
            Err(e) => dire(&format!("premier : travail « {intitule} » PAS depose — {e}")),
        }
    }
}

// ----------------------------------------------------------- Secure Boot

pub fn secure_boot(racine: &str) -> &'static str {
    let Ok(entrees) = fs::read_dir(racine) else { return "pas en UEFI" };
    let mut noms: Vec<_> = entrees.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    noms.sort();
    for nom in noms {
        if !nom.starts_with("SecureBoot-") {
            continue;
        }
        return match fs::read(format!("{racine}/{nom}")) {
            Ok(o) if o.len() >= 5 => if o[4] != 0 { "actif" } else { "inactif" },
            _ => "inconnu",
        };
    }
    "inconnu"
}

// La phrase disait encore « grenOS n'est pas encore signé : il faut le
// désactiver » le 20 novembre, alors que la CI venait de démarrer l'image
// Secure Boot ACTIF (shim signé Microsoft, GRUB et noyau signés Debian) — et
// que Grenofar refuse de le couper. Une phrase fausse à l'écran est une
// promesse sans rien derrière : elle dit maintenant ce qui est.
pub fn mot_sur_secure_boot(etat: &str) -> &'static str {
    match etat {
        "actif" => "Secure Boot est actif, et grenOS démarre avec : chaque étape du démarrage est signée et vérifiée. Rien à changer dans le BIOS.",
        "inactif" => "Secure Boot est désactivé. grenOS démarre aussi bien avec : tu peux l'activer dans le BIOS quand tu veux, rien ne cassera.",
        "pas en UEFI" => "Cette machine a démarré sans UEFI, donc Secure Boot ne s'applique pas.",
        _ => "L'état de Secure Boot n'a pas pu être lu sur cette machine.",
    }
}

// --------------------------------------------------------------- commandes

/// LE PILOTE DE LA CARTE GRAPHIQUE (20 novembre). Grenofar : « quand on
/// installe, il demande de redémarrer, boote sur le SSD, et affiche une page
/// pour mettre / activer les pilotes ». Vrai sur un grenOS INSTALLÉ (pas la
/// clé : le pilote y disparaîtrait au redémarrage) dont une carte NVIDIA
/// n'a pas le pilote officiel (`nvidia`).
///
/// 26 novembre (la GT 1030 de Grenofar) : seulement si un pilote signé de
/// NVIDIA connaît la carte (`variante_nvidia`). Une Kepler (GT 710/730,
/// GTX 600/700) n'en a plus aucun pour nos noyaux : lui proposer un bouton
/// installerait un pilote qui ne la prendrait pas.
pub fn pilote_nvidia_a_proposer(sysfs: &std::path::Path, ligne_noyau: &str) -> bool {
    if ligne_noyau.split_whitespace().any(|m| m == "boot=live") {
        return false;
    }
    variante_nvidia(sysfs).is_some() && cartes_nvidia(sysfs).iter().any(|(_, pilote)| pilote != "nvidia")
}

/// Les cartes graphiques NVIDIA : (identifiant PCI, pilote qui la tient).
pub fn cartes_nvidia(sysfs: &std::path::Path) -> Vec<(u32, String)> {
    let Ok(entrees) = std::fs::read_dir(sysfs.join("bus/pci/devices")) else { return vec![] };
    entrees
        .flatten()
        .filter_map(|e| {
            let d = e.path();
            let lire = |n: &str| std::fs::read_to_string(d.join(n)).unwrap_or_default().trim().to_string();
            if lire("vendor") != "0x10de" || !lire("class").starts_with("0x03") {
                return None;
            }
            let id = u32::from_str_radix(lire("device").trim_start_matches("0x"), 16).unwrap_or(0);
            let pilote = std::fs::read_link(d.join("driver"))
                .ok()
                .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                .unwrap_or_default();
            Some((id, pilote))
        })
        .collect()
}

/// LE PILOTE SIGNÉ QUI CONNAÎT CES CARTES (26 novembre), la règle de
/// /usr/lib/grenos/grenos-nvidia-variante, lue dans les paquets d'Ubuntu
/// (champ Modaliases du 580) :
///   - 0x1340 à 0x1dff (Maxwell, Pascal, Volta : GT 1030, GTX 1060…) → le
///     module FERMÉ, `nvidia-driver-580` — le « open » ne les connaît pas ;
///   - 0x1e00 et après (Turing, Ampere, Ada, Blackwell) → `nvidia-driver-620-open`
///     (22 décembre : avec le 580, Fortnite se fermait en DirectX 12) ;
///   - avant (Kepler et plus vieux) → aucun : le pilote libre les fait marcher.
/// Une carte des deux familles dans le même PC : le fermé, qui prend les deux.
pub fn variante_nvidia(sysfs: &std::path::Path) -> Option<&'static str> {
    let ids: Vec<u32> = cartes_nvidia(sysfs).into_iter().map(|(id, _)| id).collect();
    if ids.iter().any(|&id| (0x1340..0x1e00).contains(&id)) {
        Some("580")
    } else if ids.iter().any(|&id| id >= 0x1e00) {
        Some("620-open")
    } else {
        None
    }
}

/// Le paquet que le bouton installe : `nvidia-driver-580` ou `nvidia-driver-620-open`.
pub fn paquet_nvidia(sysfs: &std::path::Path) -> Option<String> {
    variante_nvidia(sysfs).map(|v| format!("nvidia-driver-{v}"))
}

#[derive(Serialize)]
pub struct Infos {
    donnees: Donnees,
    /// Proposer le pilote NVIDIA officiel (écran « pilotes »).
    pilote_nvidia: bool,
    /// Et lequel : `nvidia-driver-580` (Maxwell à Volta) ou `-620-open`.
    pilote_nvidia_paquet: String,
    materiel: Vec<materiel::Ligne>,
    virtuelle: String,
    secure_boot: String,
    secure_boot_phrase: String,
    machine: String,
    /// Ce que l'installateur a déjà posé : ces écrans-là ne reviennent pas.
    installe: Option<Preinstalle>,
    /// Sur la clé d'essai, le mot de passe reste un choix.
    sur_cle: bool,
    /// Le disque de grenOS est-il chiffré ? L'assistant le dit, tel que c'est.
    chiffre: bool,
}

#[tauri::command]
pub async fn premier_infos() -> Infos {
    let materiel = materiel::resume();
    let etat = secure_boot("/sys/firmware/efi/efivars");
    dire(&format!("premier : securite — secure boot {etat}"));
    if let (Some(cpu), Some(ram), Some(gpu)) = (materiel.first(), materiel.get(1), materiel.get(2)) {
        dire(&format!("premier : optimisation — {}, {}, carte {}", cpu.valeur, ram.valeur, gpu.valeur));
    }
    let ligne = std::fs::read_to_string("/proc/cmdline").unwrap_or_default();
    let pilote_nvidia = pilote_nvidia_a_proposer(std::path::Path::new("/sys"), &ligne);
    if pilote_nvidia {
        dire("premier : pilotes — carte NVIDIA sans le pilote officiel, il sera propose");
    }
    Infos {
        donnees: donnees(),
        pilote_nvidia,
        pilote_nvidia_paquet: paquet_nvidia(std::path::Path::new("/sys")).unwrap_or_default(),
        materiel,
        virtuelle: materiel::virtuelle(),
        secure_boot: etat.into(),
        secure_boot_phrase: mot_sur_secure_boot(etat).into(),
        machine: MACHINE.into(),
        installe: preinstalle(),
        sur_cle: crate::systeme::sur_cle(),
        chiffre: std::path::Path::new("/dev/mapper/grenos-racine").exists(),
    }
}

#[tauri::command]
pub fn premier_dire(texte: String) {
    dire(&texte);
}

/// La page est dessinée : on le dit au lanceur (qui sinon rebascule sur le
/// secours Python), et on prend le clavier. Sans gestionnaire de fenêtres,
/// personne d'autre ne le donnera — la machine d'intégration a déjà vu une
/// personne taper dans le vide.
#[tauri::command]
pub fn premier_pret(fenetre: tauri::WebviewWindow) {
    let _ = fs::create_dir_all("/run/grenos");
    let _ = fs::write(PRET, "oui\n");
    let _ = fenetre.set_focus();
    // LA SOURIS DANS L'ASSISTANT (21 novembre, « ajoute la possibilité
    // d'utiliser la souris »). Aucun gestionnaire de fenêtres ne tourne
    // encore : rien ne montre le curseur, et sur l'image du firmware, aucune
    // capture de l'assistant ne l'a jamais montré. On le rend visible, en
    // flèche, et on le pose au milieu de la fenêtre : il est là d'emblée, et
    // le clavier va à la fenêtre sous lui (sans gestionnaire, le focus suit
    // le pointeur).
    let _ = fenetre.set_cursor_visible(true);
    let _ = fenetre.set_cursor_icon(tauri::CursorIcon::Default);
    if let Ok(taille) = fenetre.inner_size() {
        let milieu = tauri::PhysicalPosition::new((taille.width / 2) as i32, (taille.height / 2) as i32);
        let place = fenetre.set_cursor_position(milieu).is_ok();
        dire(&format!("premier : souris au centre ({}x{}){}", taille.width / 2, taille.height / 2,
                      if place { "" } else { " — REFUSE" }));
    }
    dire("premier : interface grenos-ui affichee");
}

#[derive(Serialize)]
pub struct Nom { login: String, adresse: String, probleme: Option<String> }

#[tauri::command]
pub fn premier_nom(texte: String) -> Nom {
    let login = en_login(&texte);
    let souci = probleme(&login).map(String::from);
    Nom { adresse: if login.is_empty() { String::new() } else { format!("{login}@{MACHINE}") }, login, probleme: souci }
}

#[tauri::command]
pub fn premier_clavier(index: usize) {
    let d = donnees();
    if let Some(c) = d.claviers.get(index) {
        let mut arguments = vec![c.disposition.as_str()];
        if !c.variante.is_empty() {
            arguments.push(c.variante.as_str());
        }
        let _ = Command::new("setxkbmap").args(&arguments).output();
    }
}

fn mot_de_passe_manque(deja_installe: bool, sur_cle: bool, mot: Option<&str>) -> bool {
    !deja_installe && !sur_cle && mot.unwrap_or("").is_empty()
}

#[tauri::command]
pub async fn premier_terminer(
    app: tauri::AppHandle,
    reponses: BTreeMap<String, String>,
    mot_de_passe: Option<String>,
    ouverture_auto: Option<bool>,
) -> Result<String, String> {
    let donnees = donnees();
    let installe = preinstalle();
    let login = reponses.get("compte").cloned().unwrap_or_default();
    // Un grenOS installé a toujours un mot de passe (1er janvier 2027). Celui
    // de l'installateur est déjà posé ; sur la clé, il reste un choix.
    if mot_de_passe_manque(installe.is_some(), crate::systeme::sur_cle(), mot_de_passe.as_deref()) {
        return Err("Il faut un mot de passe pour créer ton compte.".into());
    }
    if installe.is_none() {
        if let Some(souci) = probleme(&login) {
            return Err(souci.into());
        }
    }
    let index: usize = reponses.get("clavier_index").and_then(|i| i.parse().ok()).unwrap_or(0);
    let clavier = donnees.claviers.get(index).cloned().unwrap_or_else(|| donnees.claviers[0].clone());
    let affiche = reponses
        .get("nom_affiche")
        .map(|s| nom_affiche_sur(s))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| login.clone());

    // Le pourcentage de « Mise en place… » (21 novembre) : la page coche ses
    // cinq gestes au fil de CES annonces, pas d'une minuterie.
    let etape = |fait: u32| {
        let _ = app.emit("premier-etape", fait);
    };
    let retenu = match &installe {
        Some(p) => reprendre(p)?,
        None => {
            let retenu = appliquer(&login, affiche.trim(), &clavier);
            if let Some(mot) = mot_de_passe.filter(|m| !m.is_empty()) {
                let ok = poser_mot_de_passe(&retenu, &mot, ouverture_auto.unwrap_or(false));
                dire(&format!("premier : mot de passe {}", if ok { "pose" } else { "PAS pose" }));
            }
            retenu
        }
    };
    etape(2); // le compte, le clavier et le fuseau
    poser_apparence(&retenu, &reponses);
    etape(3);
    regler_majs(reponses.get("majs").map(|s| s.as_str()).unwrap_or("automatiques"));
    regler_sauvegardes(reponses.get("sauvegardes").map(|s| s.as_str()).unwrap_or("non"));
    regler_parefeu(&reponses);
    regler_dev(&reponses);
    garder_choix(&reponses);
    etape(4);
    deposer_les_travaux(&reponses, &donnees);
    etape(5);
    dire(&format!("nom choisi, la machine est a {retenu}@{MACHINE}"));
    let v = |c: &str, d: &str| reponses.get(c).cloned().unwrap_or_else(|| d.to_string());
    dire(&format!("premier : choix gardes — apparence {}, telemetrie {}, majs {}",
                  v("apparence", "auto"), v("telemetrie", "aucune"), v("majs", "automatiques")));
    // DEUX CHEMINS VERS LA PAGE (18 novembre). La réponse de cette commande
    // passe par le protocole IPC de Tauri (une requête de la page) ; trois
    // machines d'essai sur huit ne l'ont jamais reçue, la page restait sur
    // « Mise en place… ». L'événement passe par un autre chemin — un script
    // injecté dans la page par WebKit — et la page prend le premier arrivé.
    let adresse = format!("{retenu}@{MACHINE}");
    let _ = app.emit("premier-fini", adresse.clone());
    // LE FILET DE FIN (18 novembre). Tout est écrit à cette ligne : la page
    // n'a plus qu'à afficher « grenOS est prêt » et appeler premier_quitter.
    // Deux machines d'essai sur cinq sont pourtant restées figées ici, la
    // réponse jamais arrivée à la page — et le bureau ne s'ouvrait jamais.
    // La cause n'est pas encore trouvée ; en attendant, le processus se ferme
    // seul douze secondes plus tard (la page le fait d'habitude à 2,6 s), et
    // il le DIT : la ligne du port série nommera chaque fois où il a servi.
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(12));
        dire("premier : la page n a pas quitte seule apres 12 s — fermeture par le filet");
        std::process::exit(0);
    });
    Ok(adresse)
}

#[tauri::command]
pub fn premier_quitter(app: tauri::AppHandle) {
    app.exit(0);
}

// ----------------------------------------------------- I4 : le réseau

#[derive(Serialize)]
pub struct EtatReseau { connecte: bool, wifi: bool, gestionnaire: bool, nom: String }

#[tauri::command]
pub async fn reseau_etat() -> EtatReseau {
    let general = sortie("nmcli", &["-t", "-f", "STATE", "general"]);
    let appareils = sortie("nmcli", &["-t", "-f", "TYPE,STATE,CONNECTION", "device"]);
    let nom = appareils
        .lines()
        .filter_map(|l| {
            let c = decouper(l);
            (c.len() >= 3 && c[1] == "connected").then(|| c[2].clone())
        })
        .next()
        .unwrap_or_default();
    EtatReseau {
        connecte: general.trim().starts_with("connected"),
        wifi: appareils.lines().any(|l| l.starts_with("wifi:")),
        gestionnaire: !general.trim().is_empty(),
        nom,
    }
}

/// `nmcli -t` sépare par « : » et échappe les « : » des valeurs en « \: ».
pub fn decouper(ligne: &str) -> Vec<String> {
    let mut champs = vec![String::new()];
    let mut echappe = false;
    for c in ligne.chars() {
        if echappe {
            champs.last_mut().unwrap().push(c);
            echappe = false;
        } else if c == '\\' {
            echappe = true;
        } else if c == ':' {
            champs.push(String::new());
        } else {
            champs.last_mut().unwrap().push(c);
        }
    }
    champs
}

#[derive(Serialize)]
pub struct Reseau { nom: String, signal: u32, protege: bool, actif: bool }

#[tauri::command]
pub async fn reseau_liste() -> Vec<Reseau> {
    let texte = sortie("nmcli", &["-t", "-f", "IN-USE,SSID,SIGNAL,SECURITY", "device", "wifi", "list", "--rescan", "auto"]);
    let mut vus: BTreeMap<String, Reseau> = BTreeMap::new();
    for ligne in texte.lines() {
        let c = decouper(ligne);
        if c.len() < 4 || c[1].is_empty() {
            continue;
        }
        let r = Reseau {
            nom: c[1].clone(),
            signal: c[2].parse().unwrap_or(0),
            protege: !c[3].is_empty() && c[3] != "--",
            actif: c[0] == "*",
        };
        let garder = vus.get(&r.nom).map(|v| r.signal > v.signal || r.actif).unwrap_or(true);
        if garder {
            vus.insert(r.nom.clone(), r);
        }
    }
    let mut liste: Vec<Reseau> = vus.into_values().collect();
    liste.sort_by(|a, b| b.actif.cmp(&a.actif).then(b.signal.cmp(&a.signal)));
    liste
}

/// Le même chemin que la fenêtre Connexions (25 décembre). Ici, un mauvais mot
/// de passe laissait son profil enregistré, et nmcli le reprenait à l'essai
/// suivant : le bon était refusé à son tour, dès le premier démarrage.
#[tauri::command]
pub async fn reseau_connecter(nom: String, mot_de_passe: Option<String>) -> Result<(), String> {
    crate::connexions::connexions_wifi_connecter(nom, mot_de_passe.unwrap_or_default()).await?;
    dire("premier : reseau — connecte en Wi-Fi");
    Ok(())
}

#[cfg(test)]
mod essais {
    use outils::premier::preinstallation_de;

    #[test]
    fn le_parefeu_s_allume_sur_un_disque_neuf() {
        let r = |paires: &[(&str, &str)]| paires.iter().map(|(c, v)| (c.to_string(), v.to_string())).collect::<BTreeMap<_, _>>();
        for parcours in ["rapide", "personnalise"] {
            assert!(parefeu_voulu(&r(&[("parcours", parcours)]), false));
            assert!(!parefeu_voulu(&r(&[("parcours", parcours)]), true), "pas sur la clé");
            // Une réponse d'un écran que ce parcours ne montre pas ne compte pas.
            assert!(parefeu_voulu(&r(&[("parcours", parcours), ("parefeu", "non")]), false));
        }
        assert!(parefeu_voulu(&r(&[("parcours", "dev"), ("parefeu", "actif")]), true));
        assert!(!parefeu_voulu(&r(&[("parcours", "dev"), ("parefeu", "non")]), false), "le choix de la personne");
    }

    #[test]
    fn le_mot_de_passe_est_obligatoire_sur_un_disque() {
        assert!(mot_de_passe_manque(false, false, None) && mot_de_passe_manque(false, false, Some("")));
        assert!(!mot_de_passe_manque(false, false, Some("un-essai")));
        assert!(!mot_de_passe_manque(true, false, None), "l'installateur l'a déjà posé");
        assert!(!mot_de_passe_manque(false, true, None), "sur la clé, c'est un choix");
    }

    #[test]
    fn un_nom_affiche_ne_peut_rien_injecter() {
        assert_eq!(nom_affiche_sur("Léa Martin"), "Léa Martin");
        assert_eq!(nom_affiche_sur("Léa\nlogin=root"), "Léaloginroot");
        assert_eq!(nom_affiche_sur("  a:b,c  <script>  "), "abc script");
        assert_eq!(nom_affiche_sur(&"x".repeat(200)).chars().count(), 64);
    }

    use super::*;

    #[test]
    fn le_pilote_nvidia_se_propose_sur_un_systeme_installe() {
        let r = std::env::temp_dir().join(format!("grenos-pilote-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&r);
        let carte = |nom: &str, vendeur: &str, classe: &str, id: &str| {
            let d = r.join("bus/pci/devices").join(nom);
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("vendor"), format!("{vendeur}\n")).unwrap();
            std::fs::write(d.join("class"), format!("{classe}\n")).unwrap();
            std::fs::write(d.join("device"), format!("{id}\n")).unwrap();
        };
        carte("intel", "0x8086", "0x030000", "0x3e92");
        assert!(!pilote_nvidia_a_proposer(&r, "quiet splash"), "Intel seule : rien");
        carte("nvidia", "0x10de", "0x030000", "0x2d05");
        assert!(pilote_nvidia_a_proposer(&r, "BOOT_IMAGE=/vmlinuz quiet"), "NVIDIA installee : propose");
        assert!(!pilote_nvidia_a_proposer(&r, "boot=live components quiet"), "sur la cle : jamais");
        let _ = std::fs::remove_dir_all(&r);
    }

    /// 26 novembre, la GT 1030 de Grenofar : le module « open » ne la
    /// connaît pas. Mêmes cas que linux/tools/essai-cartes-graphiques.sh.
    #[test]
    fn la_variante_du_pilote_suit_la_carte() {
        let r = std::env::temp_dir().join(format!("grenos-variante-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&r);
        let carte = |nom: &str, vendeur: &str, classe: &str, id: &str| {
            let d = r.join("bus/pci/devices").join(nom);
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("vendor"), format!("{vendeur}\n")).unwrap();
            std::fs::write(d.join("class"), format!("{classe}\n")).unwrap();
            std::fs::write(d.join("device"), format!("{id}\n")).unwrap();
        };
        let retirer = |nom: &str| { let _ = std::fs::remove_dir_all(r.join("bus/pci/devices").join(nom)); };
        carte("son", "0x10de", "0x040300", "0x0fb9");
        assert_eq!(variante_nvidia(&r), None, "la sortie son d'une carte n'est pas une carte");
        carte("a", "0x10de", "0x030000", "0x1d01");
        assert_eq!(paquet_nvidia(&r).as_deref(), Some("nvidia-driver-580"), "GT 1030 (Pascal) : le module fermé");
        carte("a", "0x10de", "0x030000", "0x1340");
        assert_eq!(variante_nvidia(&r), Some("580"), "première Maxwell");
        carte("a", "0x10de", "0x030000", "0x1dff");
        assert_eq!(variante_nvidia(&r), Some("580"), "dernière Volta");
        carte("a", "0x10de", "0x030000", "0x1e02");
        assert_eq!(variante_nvidia(&r), Some("620-open"), "première Turing");
        carte("a", "0x10de", "0x030000", "0x2d05");
        assert_eq!(paquet_nvidia(&r).as_deref(), Some("nvidia-driver-620-open"), "RTX 5060 : open");
        carte("b", "0x10de", "0x030200", "0x1b80");
        assert_eq!(variante_nvidia(&r), Some("580"), "RTX 5060 + GTX 1080 : le fermé prend les deux");
        retirer("b");
        carte("a", "0x10de", "0x030000", "0x1287");
        assert_eq!(variante_nvidia(&r), None, "GT 730 (Kepler) : plus de pilote de NVIDIA");
        assert!(!pilote_nvidia_a_proposer(&r, "quiet"), "Kepler : aucun bouton");
        carte("b", "0x10de", "0x030000", "0x1e84");
        assert_eq!(variante_nvidia(&r), Some("620-open"), "Kepler + RTX 2070 : open pour la RTX");
        let _ = std::fs::remove_dir_all(&r);
    }

    #[test]
    fn noms() {
        assert_eq!(en_login("Léa Martin"), "lea-martin");
        assert_eq!(en_login("  Zoë  "), "zoe");
        assert_eq!(en_login("Œdipe"), "oedipe");
        assert_eq!(en_login("--a--"), "a");
        assert_eq!(en_login("😀"), "");
        assert_eq!(en_login(&"a".repeat(50)).len(), 31);
    }

    #[test]
    fn problemes() {
        assert!(probleme("").is_some());
        assert!(probleme("1abc").is_some());
        assert!(probleme("root").is_some());
        assert!(probleme_de_forme("root").is_some());
        assert!(probleme_de_forme("camille").is_none());
        let p = preinstallation_de("# note\nlogin=camille\nnom=Camille D\nclavier=ca\nvariante=eng\nfuseau=America/Montreal\n").unwrap();
        assert_eq!((p.login.as_str(), p.nom.as_str(), p.variante.as_str()), ("camille", "Camille D", "eng"));
        assert!(preinstallation_de("").is_none());
        assert!(preinstallation_de("login=../root\n").is_none());
    }

    #[test]
    fn donnees_partagees() {
        let d = donnees();
        assert_eq!(d.ecrans.first().unwrap().cle, "bienvenue");
        assert_eq!(d.ecrans.last().unwrap().cle, "final");
        assert_eq!(d.claviers.len(), 16);
        assert!(d.usages.iter().any(|u| u.cle == "developpement"));
    }

    #[test]
    fn nmcli_echappe() {
        assert_eq!(decouper(r"*:Box\:5G:80:WPA2"), vec!["*", "Box:5G", "80", "WPA2"]);
    }

    #[test]
    fn secure_boot_absent() {
        assert_eq!(secure_boot("/nulle/part"), "pas en UEFI");
    }
}
