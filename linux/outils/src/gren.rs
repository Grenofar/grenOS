//! gren — le système grenOS, depuis le terminal (porté du Python le
//! 9 décembre). Le pendant en ligne de commande des fenêtres : grenPerf, les
//! Réglages et Mises à jour, en une commande. Chaque sous-commande a sa
//! forme Verbe-Nom dans grensh (`Afficher-Systeme` = `gren info`). Anglais
//! par défaut, français si grenOS l'est (la même règle que grenget).

use crate::commun::{lire as lire_brut, maison};
use std::path::PathBuf;
use std::process::{Command, Stdio};

pub struct Sortie {
    pub fr: bool,
    pub couleur: bool,
}

pub const BLEU: &str = "96;165;250";
pub const VIOLET: &str = "167;139;250";
pub const GRIS: &str = "148;161;186";
pub const VERT: &str = "43;196;138";
pub const ROUGE: &str = "239;77;94";
pub const BLANC: &str = "238;242;250";
const ACCENTS: [&str; 6] = ["bleu", "violet", "vert", "orange", "rose", "cyan"];

pub fn config() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| maison().join(".config")).join("grenos")
}

/// Le réglage de grenOS d'abord, puis $LANG, puis l'anglais.
pub fn langue_fr() -> bool {
    match lire_brut(config().join("langue")).trim() {
        "fr" => true,
        "en" => false,
        _ => std::env::var("LANG").unwrap_or_default().starts_with("fr"),
    }
}

pub fn couleur_permise() -> bool {
    // SAFETY: isatty ne fait que lire.
    let terminal = unsafe { libc::isatty(1) == 1 };
    terminal && std::env::var_os("NO_COLOR").is_none()
}

fn lire(chemin: impl AsRef<std::path::Path>) -> String {
    lire_brut(chemin).trim().to_string()
}

/// Le texte complété à droite jusqu'à `n` signes (comme ljust).
pub fn ljust(t: &str, n: usize) -> String {
    let l = t.chars().count();
    if l >= n { t.to_string() } else { format!("{t}{}", " ".repeat(n - l)) }
}

impl Sortie {
    pub fn t(&self, en: &str, fr: &str) -> String {
        if self.fr { fr.into() } else { en.into() }
    }

    pub fn c(&self, rvb: &str, texte: &str) -> String {
        if self.couleur { format!("\x1b[38;2;{rvb}m{texte}\x1b[0m") } else { texte.into() }
    }

    pub fn g(&self, rvb: &str, texte: &str) -> String {
        if self.couleur { format!("\x1b[1;38;2;{rvb}m{texte}\x1b[0m") } else { texte.into() }
    }

    fn titre(&self, texte: &str) {
        println!("{}{}", self.c(VIOLET, "● "), self.g(BLANC, texte));
    }

    fn ligne(&self, etiquette: &str, valeur: &str) {
        println!("  {} {valeur}", self.c(GRIS, &ljust(etiquette, 13)));
    }

    fn jauge(&self, part: f64) -> String {
        let part = part.clamp(0.0, 1.0);
        let plein = (part * 24.0).round_ties_even() as usize;
        let couleur = if part > 0.88 { ROUGE } else { BLEU };
        format!("{}{}", self.c(couleur, &"━".repeat(plein)), self.c("44;61;96", &"━".repeat(24 - plein)))
    }

    /// « 1,5 Go » en français, « 1.5 GB » en anglais.
    fn go(&self, x: f64) -> String {
        if self.fr { format!("{} Go", format!("{x:.1}").replace('.', ",")) } else { format!("{x:.1} GB") }
    }
}

fn reglage(nom: &str, defaut: &str) -> String {
    let v = lire(config().join(nom));
    if v.is_empty() { defaut.into() } else { v }
}

/// /proc/meminfo, en Go.
fn meminfo() -> std::collections::HashMap<String, f64> {
    lire_brut("/proc/meminfo").lines().filter_map(|l| {
        let (c, r) = l.split_once(':')?;
        Some((c.to_string(), r.split_whitespace().next()?.parse::<f64>().ok()? / 1048576.0))
    }).collect()
}

const LOGO: [&str; 6] = ["      ▄▄      ", "   ▄████  ▄▄  ", "   ██████████ ", "    ▀███████▀ ", "       ██     ", "       ██     "];

fn info(s: &Sortie) -> i32 {
    let os_nom = lire_brut("/etc/os-release").lines().filter_map(|l| l.strip_prefix("PRETTY_NAME=")).last().map(|v| v.trim_matches('"').to_string()).unwrap_or_else(|| "grenOS".into());
    let construction = lire("/usr/share/grenos/version");
    let noyau = lire("/proc/sys/kernel/osrelease");
    let modele = lire_brut("/proc/cpuinfo").lines().find(|l| l.starts_with("model name"))
        .and_then(|l| l.split_once(':')).map(|(_, m)| m.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default();
    let (coeurs, _) = crate::materiel::coeurs();
    let m = meminfo();
    let (total, dispo) = (*m.get("MemTotal").unwrap_or(&0.0), *m.get("MemAvailable").unwrap_or(&0.0));
    let (disque_total, disque_utilise) = disque(&maison());
    let secondes: f64 = lire("/proc/uptime").split_whitespace().next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
    let (heures, minutes) = ((secondes / 3600.0) as u64, (secondes % 3600.0 / 60.0) as u64);
    let identite: std::collections::HashMap<String, String> = lire_brut("/etc/grenos/identite").lines()
        .filter_map(|l| l.split_once('=').map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))).collect();
    let machine = identite.get("machine").cloned().unwrap_or_else(|| lire("/proc/sys/kernel/hostname"));
    let utilisateur = std::env::var("USER").unwrap_or_else(|_| "?".into());
    let bash = std::env::var("BASH_VERSION").unwrap_or_default();
    let bash = bash.split('(').next().unwrap_or("");
    let e = |en: &str, fr: &str| s.c(GRIS, &ljust(&s.t(en, fr), 11));
    let lignes = vec![
        format!("{}{}{}", s.g(BLEU, &utilisateur), s.c(GRIS, "@"), s.g(VIOLET, &machine)),
        s.c(GRIS, &"─".repeat(30)),
        format!("{} {os_nom}{}", e("System", "Système"), if construction.is_empty() { String::new() } else { s.c(GRIS, &format!(" · {construction}")) }),
        format!("{} {noyau}", e("Kernel", "Noyau")),
        format!("{} {} ({coeurs} {})", e("CPU", "Processeur"), if modele.is_empty() { "?" } else { &modele }, s.t("cores", "cœurs")),
        format!("{} {} / {}", e("Memory", "Mémoire"), s.go(total - dispo), s.go(total)),
        format!("{} {} / {}", e("Disk", "Disque"), s.go(disque_utilise / 1073741824.0), s.go(disque_total / 1073741824.0)),
        format!("{} {heures} h {minutes:02}", e("Uptime", "Allumé")),
        format!("{} {}, accent {}", e("Look", "Apparence"), reglage("theme", "nuit"), reglage("accent", "bleu")),
        format!("{} grensh {} (bash {})", s.c(GRIS, &ljust("Terminal", 11)), std::env::var("GRENSH_VERSION").unwrap_or_else(|_| "1".into()), if bash.is_empty() { "?" } else { bash }),
    ];
    for i in 0..LOGO.len().max(lignes.len()) {
        let gauche = LOGO.get(i).map(|l| l.to_string()).unwrap_or_else(|| " ".repeat(LOGO[0].chars().count()));
        let teinte = if i >= 4 { VERT } else if i < 2 { BLEU } else { VIOLET };
        println!(" {}  {}", s.c(teinte, &gauche), lignes.get(i).map(String::as_str).unwrap_or(""));
    }
    0
}

/// (total, utilisé) en octets, comme shutil.disk_usage.
fn disque(chemin: &std::path::Path) -> (f64, f64) {
    let Ok(c) = std::ffi::CString::new(chemin.to_string_lossy().as_bytes()) else { return (0.0, 0.0) };
    // SAFETY: statvfs n'écrit que dans `v`.
    unsafe {
        let mut v: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(c.as_ptr(), &mut v) != 0 {
            return (0.0, 0.0);
        }
        let f = v.f_frsize as f64;
        (v.f_blocks as f64 * f, (v.f_blocks - v.f_bfree) as f64 * f)
    }
}

fn memoire(s: &Sortie) -> i32 {
    let m = meminfo();
    let g = |k: &str| *m.get(k).unwrap_or(&0.0);
    let (total, dispo) = (g("MemTotal"), g("MemAvailable"));
    s.titre(&s.t("Memory", "Mémoire"));
    s.ligne(&s.t("Used", "Utilisée"), &format!("{}  {} / {}", s.jauge((total - dispo) / total.max(0.01)), s.go(total - dispo), s.go(total)));
    s.ligne("Cache", &format!("{} {}", s.go(g("Cached") + g("Buffers")), s.t("(given back as soon as an app needs it)", "(rendu dès qu'une application en a besoin)")));
    let (et, el) = (g("SwapTotal"), g("SwapFree"));
    if et > 0.0 {
        s.ligne(&s.t("Swap", "Échange"), &format!("{}  {} / {}", s.jauge((et - el) / et), s.go(et - el), s.go(et)));
    }
    let mut lourds: Vec<(u64, String)> = std::fs::read_dir("/proc").into_iter().flatten().flatten().filter_map(|e| {
        let pid = e.file_name().to_string_lossy().into_owned();
        if !pid.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let statut = lire_brut(format!("/proc/{pid}/status"));
        let nom = statut.lines().find_map(|l| l.strip_prefix("Name:")).map(|n| n.split_whitespace().next().unwrap_or("").to_string()).unwrap_or_default();
        let rss: u64 = statut.lines().find_map(|l| l.strip_prefix("VmRSS:")).and_then(|r| r.split_whitespace().next()?.parse().ok()).unwrap_or(0);
        (rss > 0).then_some((rss, nom))
    }).collect();
    if !lourds.is_empty() {
        println!();
        s.titre(&s.t("The hungriest", "Les plus gourmands"));
        lourds.sort_by(|a, b| b.cmp(a));
        for (rss, nom) in lourds.iter().take(5) {
            s.ligne(&nom.chars().take(13).collect::<String>(), &format!("{:.0} {}", *rss as f64 / 1024.0, s.t("MB", "Mo")));
        }
    }
    0
}

fn lanceur() -> Vec<&'static str> {
    if Command::new("sudo").args(["-n", "true"]).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|x| x.success()) { vec!["sudo", "-n"] } else { vec!["pkexec"] }
}

fn liberer(s: &Sortie) -> i32 {
    let avant = *meminfo().get("MemAvailable").unwrap_or(&0.0);
    let l = lanceur();
    let code = Command::new(l[0]).args(&l[1..]).arg("/usr/lib/grenos/grenos-perf-liberer").status().map(|x| x.code().unwrap_or(1)).unwrap_or(127);
    let apres = *meminfo().get("MemAvailable").unwrap_or(&0.0);
    if code == 0 {
        let (rendu, dispo) = (s.go((apres - avant).max(0.0)), s.go(apres));
        println!("{}{}", s.c(VERT, "✓ "), s.t(&format!("Memory freed: {rendu} given back ({dispo} available)."), &format!("Mémoire libérée : {rendu} rendus ({dispo} disponibles).")));
    } else {
        println!("{}{}", s.c(ROUGE, "✗ "), s.t("Nothing was done (permission refused).", "Rien n'a été fait (autorisation refusée)."));
    }
    code
}

fn reseau(s: &Sortie) -> i32 {
    s.titre(&s.t("Network", "Réseau"));
    let sortie = Command::new("ip").args(["-brief", "address"]).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    for l in sortie.lines() {
        let champs: Vec<&str> = l.split_whitespace().collect();
        if champs.is_empty() || champs[0] == "lo" {
            continue;
        }
        let etat = champs.get(1).copied().unwrap_or("?");
        let adresses: Vec<&str> = champs.iter().skip(2).copied().filter(|a| a.contains('.')).collect();
        let adresses = if adresses.is_empty() { s.t("no address", "aucune adresse") } else { adresses.join(" ") };
        let e = if etat == "UP" { s.c(VERT, &s.t("● connected", "● relié")) } else { s.c(GRIS, &format!("○ {}", etat.to_lowercase())) };
        s.ligne(champs[0], &format!("{e}  {adresses}"));
    }
    0
}

fn theme_de(a: &str) -> Option<&'static str> {
    match a {
        "night" | "dark" | "nuit" => Some("nuit"),
        "day" | "light" | "jour" => Some("jour"),
        _ => None,
    }
}

fn couleur_de(a: &str) -> Option<&'static str> {
    match a {
        "blue" | "bleu" => Some("bleu"),
        "purple" | "violet" => Some("violet"),
        "green" | "vert" => Some("vert"),
        "orange" => Some("orange"),
        "pink" | "rose" => Some("rose"),
        "cyan" => Some("cyan"),
        _ => None,
    }
}

fn theme(s: &Sortie, a: &[String]) -> i32 {
    let voulu = match a.first() {
        Some(x) => match theme_de(x) {
            Some(t) => Some(t),
            None => {
                eprintln!("{}", s.t("Usage: gren theme [night|day]", "Usage : gren theme [nuit|jour]"));
                return 2;
            }
        },
        None => None,
    };
    let code = Command::new("grenos-theme").args(voulu).status().map(|x| x.code().unwrap_or(1)).unwrap_or(127);
    if code == 0 {
        println!("{}{}{}.", s.c(VERT, "✓ "), s.t("Theme: ", "Thème : "), reglage("theme", "nuit"));
    }
    code
}

fn accent(s: &Sortie, a: &[String]) -> i32 {
    let Some(choix) = a.first().and_then(|x| couleur_de(x)) else {
        let noms = if s.fr { ACCENTS.join("|") } else { "blue|purple|green|orange|pink|cyan".into() };
        let actuel = reglage("accent", "bleu");
        eprintln!("{}", s.t(&format!("Usage: gren accent [{noms}]  (current: {actuel})"), &format!("Usage : gren accent [{noms}]  (actuel : {actuel})")));
        return 2;
    };
    let _ = crate::commun::ecrire(config().join("accent"), &format!("{choix}\n"), 0o644);
    // La barre se repeint au signal ; les fenêtres à leur prochaine ouverture.
    let _ = Command::new("pkill").args(["-USR1", "-f", "grenos-shell"]).stdout(Stdio::null()).stderr(Stdio::null()).status();
    println!("{}{}", s.c(VERT, "✓ "), s.t(&format!("Accent: {choix}. The taskbar follows right away, windows the next time they open."),
                                           &format!("Accent : {choix}. La barre suit tout de suite, les fenêtres à leur prochaine ouverture.")));
    0
}

fn maj(s: &Sortie, a: &[String]) -> i32 {
    let (nombre, date) = (lire("/run/grenos/maj"), lire("/run/grenos/maj-date"));
    s.titre(&s.t("Updates", "Mises à jour"));
    match nombre.parse::<u64>() {
        Ok(0) if nombre.chars().all(|c| c.is_ascii_digit()) => s.ligne(&s.t("System", "Système"), &s.c(VERT, &s.t("up to date", "à jour"))),
        Ok(n) if nombre.chars().all(|c| c.is_ascii_digit()) => s.ligne(&s.t("System", "Système"), &s.c(BLEU, &s.t(&format!("{n} package(s) ready"), &format!("{n} paquet(s) prêt(s)")))),
        _ => s.ligne(&s.t("System", "Système"), &s.c(GRIS, &s.t("not checked yet since boot", "pas encore vérifié depuis le démarrage"))),
    }
    if !date.is_empty() {
        s.ligne(&s.t("Checked", "Vérifié"), &s.t(&format!("{date} UTC"), &format!("le {date} UTC")));
    }
    let mode = Some(reglage("maj-mode", "")).filter(|m| !m.is_empty()).unwrap_or_else(|| Some(lire("/etc/grenos/maj-mode")).filter(|m| !m.is_empty()).unwrap_or_else(|| "automatiques".into()));
    s.ligne("Mode", &mode);
    println!();
    println!("{}", s.c(GRIS, &s.t("  The system installs at restart, before the desktop; apps", "  Le système s'installe au redémarrage, avant le bureau ; les applications")));
    println!("{}{}{}{}{}", s.c(GRIS, &s.t("  right away. ", "  tout de suite. ")), s.c(BLEU, &s.t("grenget update", "grenget maj")),
             s.c(GRIS, &s.t(" updates the apps, ", " met les applications à jour, ")), s.c(BLEU, &s.t("gren update --window", "gren maj --fenetre")),
             s.c(GRIS, &s.t(" opens the window.", " ouvre la fenêtre.")));
    if a.iter().any(|x| x == "--fenetre" || x == "--window") {
        let _ = Command::new("setsid").arg("grenos-maj").stdin(Stdio::null()).spawn();
    }
    0
}

fn ouvrir(s: &Sortie, a: &[String]) -> i32 {
    if a.is_empty() {
        eprintln!("{}", s.t("Usage: gren open <app>", "Usage : gren ouvrir <application>"));
        return 2;
    }
    let voulu = a.join(" ").to_lowercase();
    let mut trouve: Option<String> = None;
    for dossier in [PathBuf::from("/usr/share/applications"), maison().join(".local/share/applications"), PathBuf::from("/var/lib/flatpak/exports/share/applications")] {
        let Ok(d) = std::fs::read_dir(&dossier) else { continue };
        let mut noms: Vec<String> = d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        noms.sort();
        for nom in noms {
            let Some(base) = nom.strip_suffix(".desktop") else { continue };
            let texte = lire_brut(dossier.join(&nom));
            let noms_vus: Vec<String> = texte.lines().filter(|l| l.starts_with("Name=") || l.starts_with("Name[fr]=") || l.starts_with("Name[en]="))
                .filter_map(|l| l.split_once('=').map(|(_, v)| v.to_lowercase())).collect();
            if voulu == base.to_lowercase() || noms_vus.contains(&voulu) {
                trouve = Some(base.to_string());
                break;
            }
            if trouve.is_none() && noms_vus.iter().any(|n| n.contains(&voulu)) {
                trouve = Some(base.to_string());
            }
        }
        if trouve.is_some() {
            break;
        }
    }
    let Some(t) = trouve else {
        println!("{}{}{}{}", s.c(ROUGE, "✗ "), s.t(&format!("No app called “{voulu}”. "), &format!("Aucune application « {voulu} ». ")),
                 s.c(GRIS, &s.t("Try ", "Essaie ")), s.c(BLEU, &s.t(&format!("grenget search {voulu}"), &format!("grenget chercher {voulu}"))));
        return 1;
    };
    let _ = Command::new("setsid").args(["gtk-launch", &t]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    println!("{}{}", s.c(VERT, "✓ "), s.t(&format!("{t} is opening."), &format!("{t} s'ouvre.")));
    0
}

fn sauvegarde(s: &Sortie, a: &[String]) -> i32 {
    let action = match a.first().map(String::as_str).unwrap_or("etat") {
        "status" => "etat", "on" | "enable" => "activer", "off" | "disable" => "desactiver", "now" => "maintenant", x => x,
    }.to_string();
    let outil = "/usr/lib/grenos/grenos-sauvegarde";
    let systemctl = |a: &[&str]| Command::new("systemctl").arg("--user").args(a).status().map(|x| x.code().unwrap_or(1)).unwrap_or(127);
    match action.as_str() {
        "activer" => {
            let code = systemctl(&["enable", "--now", "grenos-sauvegarde.timer"]);
            if code == 0 {
                println!("{}{}", s.c(VERT, "✓ "), s.t("Backups on: one copy a day as soon as an external disk is plugged in.", "Sauvegardes activées : une copie par jour dès qu'un disque externe est branché."));
            }
            code
        }
        "desactiver" => {
            let code = systemctl(&["disable", "--now", "grenos-sauvegarde.timer"]);
            if code == 0 {
                println!("{}{}", s.c(VERT, "✓ "), s.t("Backups off. The copies already made stay on the disk.", "Sauvegardes coupées. Les copies déjà faites restent sur le disque."));
            }
            code
        }
        "maintenant" => Command::new(outil).arg("--forcer").status().map(|x| x.code().unwrap_or(1)).unwrap_or(127),
        "etat" => {
            let actif = Command::new("systemctl").args(["--user", "is-enabled", "grenos-sauvegarde.timer"]).output()
                .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "enabled");
            s.titre(&s.t("Backups", "Sauvegardes"));
            let v = if actif { s.c(VERT, &s.t("yes, every day", "oui, chaque jour")) } else { format!("{}{}", s.c(GRIS, &s.t("no — ", "non — ")), s.c(BLEU, &s.t("gren backup on", "gren sauvegarde activer"))) };
            s.ligne(&s.t("Automatic", "Automatiques"), &v);
            let etat = Command::new(outil).arg("--etat").output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
            for l in etat.lines() {
                let (cle, valeur) = l.split_once(" : ").unwrap_or((l, ""));
                s.ligne(cle, valeur);
            }
            0
        }
        _ => {
            eprintln!("{}", s.t("Usage: gren backup [status|on|off|now]", "Usage : gren sauvegarde [etat|activer|desactiver|maintenant]"));
            2
        }
    }
}

/// La question à GrenAI, par grenos-ui (les mêmes clés que la fenêtre).
fn grenai(s: &Sortie, question: &str) -> i32 {
    if !std::path::Path::new("/usr/bin/grenos-ui").exists() {
        eprintln!("{}", s.t("GrenAI isn't installed on this machine.", "GrenAI n'est pas installé sur cette machine."));
        return 1;
    }
    println!("{}", s.c(GRIS, &s.t("GrenAI is thinking… (the model, and where your words go, are set in the GrenAI window)", "GrenAI réfléchit… (le modèle et l'endroit où partent les mots se règlent dans la fenêtre GrenAI)")));
    let enfant = Command::new("/usr/bin/grenos-ui").arg("--grenai").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
    let Ok(mut enfant) = enfant else { return 1 };
    if let Some(mut e) = enfant.stdin.take() {
        use std::io::Write;
        let _ = e.write_all(question.as_bytes());
    }
    let Ok(o) = enfant.wait_with_output() else { return 1 };
    if !o.status.success() {
        let e = String::from_utf8_lossy(&o.stderr).trim().to_string();
        eprintln!("{}{}", s.c(ROUGE, "✗ "), if e.is_empty() { s.t("GrenAI didn't answer.", "GrenAI n'a pas répondu.") } else { e });
        return 1;
    }
    println!("{}", String::from_utf8_lossy(&o.stdout).trim_end());
    0
}

fn ia(s: &Sortie, a: &[String]) -> i32 {
    let q = a.join(" ").trim().to_string();
    if q.is_empty() {
        eprintln!("{}", s.t("Usage: gren ai “your question”", "Usage : gren ia « ta question »"));
        return 2;
    }
    grenai(s, &q)
}

/// Corriger une commande qui a échoué : on n'EXÉCUTE rien, on l'affiche.
fn corrige(s: &Sortie, a: &[String]) -> i32 {
    let commande = a.join(" ").trim().to_string();
    if commande.is_empty() {
        eprintln!("{}", s.t("Usage: gren fix “the command”   (in grensh: `fix` takes the last one)", "Usage : gren corrige « la commande »   (dans grensh : `corrige` reprend la dernière)"));
        return 2;
    }
    let q = if !s.fr {
        format!("This Linux command (bash, Debian) failed or doesn't do what I want:\n\n    {commande}\n\nAnswer in English. First line: the corrected command alone, no markup. Then one or two sentences saying what was wrong. If the command can erase or break something, say so clearly.")
    } else {
        format!("Cette commande Linux (bash, Debian) a échoué ou ne fait pas ce qu'on veut :\n\n    {commande}\n\nRéponds en français. Première ligne : la commande corrigée seule, sans balises. Puis une ou deux phrases qui disent ce qui n'allait pas. Si la commande peut effacer ou casser quelque chose, dis-le clairement.")
    };
    grenai(s, &q)
}

/// (nom français, nom anglais, verbe grensh, ce que ça fait EN, FR)
pub const COMMANDES: [(&str, &str, &str, &str, &str); 12] = [
    ("info", "info", "Afficher-Systeme", "what this machine is", "ce qu'est cette machine"),
    ("memoire", "memory", "Afficher-Memoire", "memory, and who takes it", "la mémoire, et qui la prend"),
    ("liberer", "free", "Liberer-Memoire", "give back the cache and bring swap home", "rendre le cache et rapatrier l'échange"),
    ("reseau", "network", "Afficher-Reseau", "connections and their addresses", "les connexions et leurs adresses"),
    ("theme", "theme", "Changer-Theme", "night or day", "nuit ou jour"),
    ("accent", "accent", "Changer-Accent", "the accent color", "la couleur d'accent"),
    ("maj", "update", "Mettre-AJour", "update status", "l'état des mises à jour"),
    ("ouvrir", "open", "Ouvrir-App", "open an app by its name", "ouvrir une application par son nom"),
    ("sauvegarde", "backup", "Sauvegarder-Fichiers", "copies on an external disk: status, on, now", "copies sur disque externe : etat, activer, maintenant"),
    ("ia", "ai", "Demander-IA", "a question for GrenAI", "une question à GrenAI"),
    ("corrige", "fix", "Corriger-Commande", "the command fixed by GrenAI (nothing is run)", "la commande corrigée par GrenAI (rien n'est lancé)"),
    ("version", "version", "", "gren's version", "la version de gren"),
];

pub const APPLIS: [(&str, &str, &str, &str, &str); 7] = [
    ("chercher", "search", "Chercher-App", "find an app", "trouver une application"),
    ("installer", "install", "Installer-App", "install an app", "installer une application"),
    ("enlever", "remove", "Desinstaller-App", "uninstall", "désinstaller"),
    ("liste", "list", "Lister-Apps", "what's installed", "ce qui est installé"),
    ("info", "info", "Afficher-App", "an app's page", "la fiche d'une application"),
    ("maj", "update", "", "update the apps", "mettre les applications à jour"),
    ("proposer", "suggest", "Proposer-App", "suggest an app for the catalog", "proposer une application au catalogue"),
];

fn aide(s: &Sortie) -> i32 {
    s.titre(&s.t("gren — the system", "gren — le système"));
    for (fr, en, verbe, de, df) in COMMANDES {
        println!("  {} {} {}", s.c(BLEU, &ljust(&format!("gren {}", s.t(en, fr)), 18)), s.c(VIOLET, &ljust(verbe, 20)), s.t(de, df));
    }
    println!();
    s.titre(&s.t("grenget — apps", "grenget — les applications"));
    for (fr, en, verbe, de, df) in APPLIS {
        println!("  {} {} {}", s.c(BLEU, &ljust(&format!("grenget {}", s.t(en, fr)), 18)), s.c(VIOLET, &ljust(verbe, 20)), s.t(de, df));
    }
    println!();
    println!("{}{}{}{}{}", s.c(GRIS, &s.t("  Both forms do the same thing: ", "  Les deux formes font la même chose : ")), s.c(BLEU, "gren info"), s.c(GRIS, " = "),
             s.c(VIOLET, "Afficher-Systeme"), s.c(GRIS, &s.t(". Tab completes.", ". Tab complète.")));
    println!("{}", s.c(GRIS, &s.t("  English and French command names both work.", "  Les noms de commande anglais et français marchent tous les deux.")));
    println!("{}", s.c(GRIS, &s.t("  Everything else is bash: Linux tutorials work here as is.", "  Tout le reste est du bash : les tutoriels Linux marchent ici tels quels.")));
    0
}

pub fn principal(args: &[String]) -> i32 {
    let s = Sortie { fr: langue_fr(), couleur: couleur_permise() };
    let Some(premier) = args.first() else { return aide(&s) };
    if ["aide", "-h", "--help", "help"].contains(&premier.as_str()) {
        return aide(&s);
    }
    let reste = &args[1..];
    let Some(i) = COMMANDES.iter().position(|(fr, en, ..)| premier == fr || premier == en) else {
        eprintln!("{}{}{}{}", s.c(ROUGE, "✗ "), s.t(&format!("“{premier}” isn't a gren command. "), &format!("« {premier} » n'est pas une commande de gren. ")),
                  s.c(GRIS, &s.t("Type ", "Tape ")), s.c(BLEU, &s.t("gren help", "gren aide")));
        return 2;
    };
    match i {
        0 => info(&s),
        1 => memoire(&s),
        2 => liberer(&s),
        3 => reseau(&s),
        4 => theme(&s, reste),
        5 => accent(&s, reste),
        6 => maj(&s, reste),
        7 => ouvrir(&s, reste),
        8 => sauvegarde(&s, reste),
        9 => ia(&s, reste),
        10 => corrige(&s, reste),
        _ => {
            println!("gren 1 · grensh {}", std::env::var("GRENSH_VERSION").unwrap_or_else(|_| "1".into()));
            0
        }
    }
}

#[cfg(test)]
mod essais {
    #[test]
    fn les_alignements() {
        assert_eq!(super::ljust("Mémoire", 11), "Mémoire    ");
        assert_eq!(super::ljust("trop long ici", 5), "trop long ici");
    }
}
