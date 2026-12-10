//! grenos-epic-connexion : se connecter à Epic Games (Heroic) dans le
//! NAVIGATEUR PRINCIPAL (24 novembre, en Rust le 9 décembre). Ici, ce qui
//! n'a pas de fenêtre ; les fenêtres sont dans linux/natif (bin/epic.rs).
//!
//! La connexion d'Epic dans Heroic ouvre sa propre fenêtre, vierge — les
//! comptes Google de Grenofar sont dans son navigateur principal. L'outil
//! Epic qu'embarque Heroic (legendary) accepte un « code d'autorisation »
//! obtenu dans n'importe quel navigateur : la page d'Epic s'ouvre dans le
//! navigateur principal, grenOS reconnaît l'onglet du code à son titre, le
//! copie lui-même (xdotool : Ctrl+A, Ctrl+C), lit le code dans le
//! presse-papier, le donne au legendary de Heroic, et relance Heroic.
//! Le code ne quitte jamais la machine.

use std::process::{Command, Stdio};

pub const HEROIC: &str = "com.heroicgameslauncher.hgl";
pub const LEGENDARY: &str = "/app/bin/heroic/resources/app.asar.unpacked/build/bin/x64/linux/legendary";
/// L'identifiant client que Heroic et legendary utilisent pour Epic : la
/// page finale affiche le code d'autorisation au lieu de rediriger.
pub const CLIENT: &str = "34a02cf8f4414e29b15921876da36f9a";
/// Le titre de l'onglet de la page du code : son adresse, faute de <title>.
pub const TITRE_PAGE: &str = "id/api/redirect";

pub fn page() -> String {
    format!("https://www.epicgames.com/id/login?redirectUrl=https%3A%2F%2Fwww.epicgames.com%2Fid%2Fapi%2Fredirect%3FclientId%3D{CLIENT}%26responseType%3Dcode")
}

/// Où HEROIC range le compte Epic, pas le dossier de legendary seul.
pub fn dossier() -> std::path::PathBuf {
    crate::commun::maison().join(format!(".var/app/{HEROIC}/config/heroic/legendaryConfig/legendary"))
}

fn hex(c: char) -> bool {
    c.is_ascii_digit() || ('a'..='f').contains(&c)
}

/// Le code d'autorisation dans ce texte (la page entière — le JSON brut de
/// Chromium ou la vue de Firefox —, ou le code seul), ou "".
pub fn code_de(texte: &str) -> String {
    let mut depart = 0;
    while let Some(i) = texte[depart..].find("authorizationCode") {
        let apres: Vec<char> = texte[depart + i + "authorizationCode".len()..].chars().take(8 + 32).collect();
        let saut = apres.iter().take_while(|c| !hex(**c)).count();
        if saut <= 8 && apres.len() >= saut + 32 && apres[saut..saut + 32].iter().all(|c| hex(*c)) {
            return apres[saut..saut + 32].iter().collect();
        }
        depart += i + 1;
    }
    let seul = texte.trim();
    if seul.chars().count() == 32 && seul.chars().all(hex) {
        return seul.to_string();
    }
    String::new()
}

/// Une fenêtre de connexion qu'ouvre Heroic (Epic, et Google / Apple /
/// Facebook ouverts depuis la page d'Epic) ; pas sa fenêtre principale.
pub fn titre_de_connexion(titre: &str) -> bool {
    let t = titre.to_lowercase();
    !t.contains("heroic")
        && ["connexion", "sign in", "log in", "login", "comptes google", "google accounts", "epic games", "apple", "facebook"]
            .iter().any(|m| t.contains(m))
}

pub fn dire(texte: &str) {
    let _ = Command::new("grenos-dire").arg(format!("epic : {texte}")).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

pub fn prevenir(titre: &str, texte: &str) {
    let _ = Command::new("notify-send").args(["--app-name=grenOS", &format!("--icon={HEROIC}"), titre, texte])
        .stdout(Stdio::null()).stderr(Stdio::null()).status();
}

pub fn heroic_installe() -> bool {
    Command::new("flatpak").args(["info", HEROIC]).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// Le nom du compte Epic que legendary garde déjà, ou "".
pub fn compte_enregistre() -> String {
    serde_json::from_str::<serde_json::Value>(&crate::commun::lire(dossier().join("user.json"))).ok()
        .and_then(|v| v.get("displayName").and_then(|n| n.as_str()).map(String::from)).unwrap_or_default()
}

/// Ce que legendary a répondu → (raison du refus, ou "" ; nom du compte).
pub fn lire_reponse(reussi: bool, sortie: &str) -> (String, String) {
    if reussi && sortie.contains("Successfully logged in") {
        let nom = sortie.split("Successfully logged in as \"").nth(1).and_then(|r| r.split('"').next()).unwrap_or("");
        return (String::new(), nom.to_string());
    }
    // Déjà connecté (legendary garde son compte) : ce n'est pas un échec.
    if sortie.contains("credentials are still valid") {
        return (String::new(), compte_enregistre());
    }
    let bas = sortie.to_lowercase();
    if bas.contains("expired") || bas.contains("invalid") {
        return ("Ce code a déjà servi ou a expiré (il ne vaut que quelques minutes) : rouvre la page et recopie-la.".into(), String::new());
    }
    let derniere = sortie.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("La connexion a échoué.");
    (derniere.to_string(), String::new())
}

/// Donne le code au legendary de Heroic.
pub fn connecter(code: &str) -> (String, String) {
    let o = Command::new("flatpak")
        .args(["run", &format!("--command={LEGENDARY}"), &format!("--env=LEGENDARY_CONFIG_PATH={}", dossier().display()), HEROIC, "auth", "--code", code])
        .stdin(Stdio::null()).output();
    match o {
        Ok(o) => lire_reponse(o.status.success(), &format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))),
        Err(e) => (format!("legendary n'a pas pu démarrer : {e}"), String::new()),
    }
}

fn xdotool(arguments: &[&str]) -> String {
    Command::new("xdotool").args(arguments).stderr(Stdio::null()).output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}

/// Les fenêtres du navigateur qui montrent la page du code.
pub fn onglets_du_code() -> Vec<String> {
    xdotool(&["search", "--onlyvisible", "--name", TITRE_PAGE]).split_whitespace().map(String::from).collect()
}

/// Ctrl+A, Ctrl+C dans cette fenêtre : la page arrive au presse-papier.
pub fn copier_onglet(xid: &str) {
    xdotool(&["windowactivate", "--sync", xid, "key", "--clearmodifiers", "ctrl+a", "ctrl+c"]);
}

/// Ferme l'onglet du code, s'il est toujours celui qu'on voit.
pub fn fermer_onglet(xid: &str) {
    if xdotool(&["getwindowname", xid]).contains(TITRE_PAGE) {
        xdotool(&["windowactivate", "--sync", xid, "key", "--clearmodifiers", "ctrl+w"]);
    }
}

pub fn relancer_heroic() {
    let _ = Command::new("flatpak").args(["kill", HEROIC]).stdout(Stdio::null()).stderr(Stdio::null()).status();
    std::thread::sleep(std::time::Duration::from_millis(1500));
    let _ = Command::new("setsid").args(["flatpak", "run", HEROIC]).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
}

/// {xid: titre} des fenêtres de Heroic.
pub fn fenetres_heroic() -> Vec<(String, String)> {
    xdotool(&["search", "--class", HEROIC]).split_whitespace().filter_map(|xid| {
        let t = xdotool(&["getwindowname", xid]).trim().to_string();
        (!t.is_empty()).then(|| (xid.to_string(), t))
    }).collect()
}

pub fn fermer_fenetre(xid: &str) {
    xdotool(&["windowclose", xid]);
}

#[cfg(test)]
mod essais {
    use super::*;

    const CODE: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn le_code_se_trouve() {
        // Le JSON brut (Chromium, Opera) et la vue de Firefox.
        assert_eq!(code_de(&format!("{{\"warning\":\"Do not share\",\"redirectUrl\":\"x\",\"authorizationCode\":\"{CODE}\",\"sid\":null}}")), CODE);
        assert_eq!(code_de(&format!("redirectUrl\t\"x\"\nauthorizationCode\t\"{CODE}\"\nsid\tnull")), CODE);
        assert_eq!(code_de(&format!("  {CODE}\n")), CODE, "le code seul, collé");
        assert_eq!(code_de("authorizationCode\": null"), "");
        assert_eq!(code_de(&CODE.to_uppercase()), "", "un code d'Epic est en minuscules");
        assert_eq!(code_de(""), "");
    }

    #[test]
    fn les_fenetres_de_connexion_de_heroic() {
        for t in ["Connexion : comptes Google", "Sign in - Google Accounts", "Epic Games | Log in", "Apple ID"] {
            assert!(titre_de_connexion(t), "{t}");
        }
        for t in ["Heroic Games Launcher", "Bibliothèque", ""] {
            assert!(!titre_de_connexion(t), "{t}");
        }
    }

    #[test]
    fn ce_que_legendary_repond() {
        assert_eq!(lire_reponse(true, "[cli] INFO: Successfully logged in as \"Lea\"\n"), (String::new(), "Lea".into()));
        assert!(lire_reponse(false, "ERROR: Login attempt failed, the code has expired").0.contains("expiré"));
        assert_eq!(lire_reponse(false, "a\nERREUR finale\n\n").0, "ERREUR finale");
    }
}
