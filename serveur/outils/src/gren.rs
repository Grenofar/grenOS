//! `gren` sur un serveur : la machine, en une commande. Les mêmes noms que
//! sur un grenOS ordinaire, sans ce qui demande un écran (thème, fenêtres).

use crate::commun::{c, jauge, lancer, lire, ligne, ljust, non, ok, t, taille, titre, BLANC, BLEU, GRIS, ROUGE, VERT, VIOLET};
use crate::etat;

const LOGO: [&str; 6] = ["      ▄▄      ", "   ▄████  ▄▄  ", "   ██████████ ", "    ▀███████▀ ", "       ██     ", "       ██     "];

fn info() -> i32 {
    let (mt, mu, ..) = (etat::memoire().0, etat::memoire().1);
    let (cpu, coeurs) = etat::processeur();
    let s = etat::allume();
    let adresses: Vec<String> = crate::appairage::adresses_locales().iter().map(|(a, _)| a.to_string()).collect();
    let e = |en: &str, fr: &str| c(GRIS, &ljust(t(en, fr), 11));
    let mut l = vec![
        c(BLEU, &crate::commun::nom_machine()),
        c(GRIS, &"─".repeat(30)),
        format!("{} {}", e("System", "Système"), etat::nom_os()),
        format!("{} {}", e("Kernel", "Noyau"), etat::noyau()),
        format!("{} {} ({coeurs})", e("CPU", "Processeur"), if cpu.is_empty() { "?" } else { &cpu }),
        format!("{} {} / {}", e("Memory", "Mémoire"), taille(mu), taille(mt)),
    ];
    if let Some((_, total, u)) = etat::disques().first() {
        l.push(format!("{} {} / {}", e("Disk", "Disque"), taille(*u), taille(*total)));
    }
    l.push(format!("{} {} {} h {:02}", e("Uptime", "Allumé"), s / 86400, t("d", "j"), s % 86400 / 3600));
    l.push(format!("{} {}", e("Address", "Adresse"), if adresses.is_empty() { "—".into() } else { adresses.join(", ") }));
    for i in 0..LOGO.len().max(l.len()) {
        let g = LOGO.get(i).map(|x| x.to_string()).unwrap_or_else(|| " ".repeat(14));
        println!(" {}  {}", c(if i >= 4 { VERT } else if i < 2 { BLEU } else { VIOLET }, &g), l.get(i).map(String::as_str).unwrap_or(""));
    }
    0
}

fn memoire() -> i32 {
    let (total, u, et, eu) = etat::memoire();
    titre(t("Memory", "Mémoire"));
    ligne(t("Used", "Utilisée"), &format!("{}  {} / {}", jauge(u as f64 / total.max(1) as f64), taille(u), taille(total)));
    if et > 0 {
        ligne(t("Swap", "Échange"), &format!("{}  {} / {}", jauge(eu as f64 / et as f64), taille(eu), taille(et)));
    }
    println!();
    titre(t("The hungriest", "Les plus gourmands"));
    for (nom, o) in etat::gourmands(8) {
        ligne(&nom, &taille(o));
    }
    0
}

fn disque() -> i32 {
    titre(t("Disks", "Disques"));
    for (p, total, u) in etat::disques() {
        ligne(&p, &format!("{}  {} / {}", jauge(u as f64 / total as f64), taille(u), taille(total)));
    }
    ligne(t("Storage", "Stockage"), &crate::stockage::racine().display().to_string());
    0
}

fn reseau() -> i32 {
    titre(t("Network", "Réseau"));
    let v = crate::appairage::adresses_locales();
    if v.is_empty() {
        ligne("—", t("no address: is the cable plugged in?", "aucune adresse : le câble est-il branché ?"));
    }
    for (a, p) in v {
        ligne(t("Address", "Adresse"), &format!("{} {a}/{p}", c(VERT, "●")));
    }
    let dns: Vec<String> = lire("/etc/resolv.conf").lines().filter_map(|l| l.strip_prefix("nameserver ")).map(|x| x.trim().to_string()).collect();
    ligne("DNS", &dns.join(", "));
    ligne("SSH", &format!("port {}", crate::hote::port_ssh()));
    0
}

fn services() -> i32 {
    let v = match crate::services::liste() {
        Ok(v) => v,
        Err(e) => {
            non(&e);
            return 1;
        }
    };
    titre("Services");
    for s in v.as_array().into_iter().flatten().filter(|s| s["systeme"] == false || s["panne"] == true) {
        let (nom, d) = (s["nom"].as_str().unwrap_or(""), s["description"].as_str().unwrap_or(""));
        let puce = if s["panne"] == true { c(ROUGE, "✗") } else if s["actif"] == true { c(VERT, "●") } else { c(GRIS, "○") };
        println!("  {puce} {} {}", c(BLEU, &ljust(nom, 24)), c(GRIS, d));
    }
    println!("{}", c(GRIS, t("\n  gren start|stop|restart NAME · gren log NAME", "\n  gren lancer|arreter|relancer NOM · gren journal NOM")));
    0
}

fn agir(action: &str, args: &[String]) -> i32 {
    let Some(nom) = args.first() else {
        non(t("Which service? gren services lists them.", "Quel service ? gren services les montre."));
        return 2;
    };
    match crate::services::agir(nom, action) {
        Ok(_) => {
            ok(nom);
            0
        }
        Err(e) => {
            non(&e);
            1
        }
    }
}

pub fn script(action: &str, paquets: &[String]) -> i32 {
    if !crate::commun::racine() {
        non(t("This needs root (sudo).", "Il faut être administrateur (sudo)."));
        return 1;
    }
    match crate::applis::script(action, paquets) {
        Ok(s) => lancer("bash", &["-c", &s]),
        Err(e) => {
            non(&e);
            2
        }
    }
}

pub fn maj() -> i32 {
    titre(t("Updating this server", "Mise à jour de ce serveur"));
    let code = script("maj", &[]);
    if code != 0 {
        non(t("The update stopped. Nothing is broken: run it again.", "La mise à jour s'est arrêtée. Rien n'est cassé : relance-la."));
        return code;
    }
    ok(t("Up to date.", "À jour."));
    if etat::redemarrer() {
        println!("  {}", c(BLEU, t("A new kernel is waiting: gren reboot", "Un nouveau noyau attend : gren redemarrer")));
    }
    0
}

const COMMANDES: [(&str, &str, &str, &str); 14] = [
    ("info", "info", "what this machine is", "ce qu'est cette machine"),
    ("memoire", "memory", "memory, and who takes it", "la mémoire, et qui la prend"),
    ("disque", "disk", "the space left", "la place qui reste"),
    ("reseau", "network", "its addresses", "ses adresses"),
    ("services", "services", "what's running", "ce qui tourne"),
    ("lancer", "start", "start a service", "lancer un service"),
    ("arreter", "stop", "stop a service", "arrêter un service"),
    ("relancer", "restart", "restart a service", "relancer un service"),
    ("journal", "log", "the last lines of a service", "les dernières lignes d'un service"),
    ("maj", "update", "update everything", "tout mettre à jour"),
    ("relier", "link", "link this server to your PC", "relier ce serveur à ton PC"),
    ("redemarrer", "reboot", "restart the machine", "redémarrer la machine"),
    ("eteindre", "shutdown", "switch it off", "l'éteindre"),
    ("version", "version", "grenOS Server's version", "la version de grenOS Serveur"),
];

fn aide() -> i32 {
    titre(t("gren — this server", "gren — ce serveur"));
    for (fr, en, de, df) in COMMANDES {
        println!("  {} {}", c(BLEU, &ljust(&format!("gren {}", t(en, fr)), 18)), t(de, df));
    }
    println!();
    titre(t("grenget — its applications", "grenget — ses applications"));
    println!("  {}", c(BLEU, t("grenget search · install · remove · list", "grenget chercher · installer · enlever · liste")));
    println!("{}", c(GRIS, t("\n  French and English names both work. Everything else is bash.", "\n  Les noms français et anglais marchent tous les deux. Tout le reste est du bash.")));
    0
}

pub fn principal(args: &[String]) -> i32 {
    let Some(premier) = args.first() else { return aide() };
    let Some((nom, ..)) = COMMANDES.iter().find(|(fr, en, ..)| premier == fr || premier == en) else {
        if !["aide", "help", "-h", "--help"].contains(&premier.as_str()) {
            non(&format!("« {premier} » : {}", t("unknown command", "commande inconnue")));
            aide();
            return 2;
        }
        return aide();
    };
    let reste = &args[1..];
    match *nom {
        "info" => info(),
        "memoire" => memoire(),
        "disque" => disque(),
        "reseau" => reseau(),
        "services" => services(),
        "lancer" | "arreter" | "relancer" => agir(nom, reste),
        "journal" => match crate::services::journal(reste.first().map(String::as_str).unwrap_or("")) {
            Ok(j) => {
                println!("{}", j.as_str().unwrap_or("").trim_end());
                0
            }
            Err(e) => {
                non(&e);
                1
            }
        },
        "maj" => maj(),
        "relier" => crate::appairage::commande_relier(reste),
        "redemarrer" => lancer("systemctl", &["reboot"]),
        "eteindre" => lancer("systemctl", &["poweroff"]),
        _ => {
            println!("{} {}", c(BLANC, "grenOS Serveur"), crate::VERSION);
            0
        }
    }
}
