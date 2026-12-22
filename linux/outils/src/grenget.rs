//! grenget — installer des applications depuis le terminal (porté du Python
//! le 9 décembre). Le GrenPlace de la ligne de commande : le MÊME catalogue
//! (en ligne, puis le dernier connu, puis celui de l'image), les mêmes règles
//! de sûreté. Le catalogue dit QUOI installer, jamais COMMENT : la commande
//! est construite ici, et un identifiant qui ne ressemble pas à un
//! identifiant est refusé.

use crate::commun::maison;
use crate::gren::{ljust, Sortie, BLANC, BLEU, GRIS, ROUGE, VERT, VIOLET};
use serde_json::Value;
use std::process::{Command, Stdio};

pub const CATALOGUE_EN_LIGNE: &str = "https://github.com/Grenofar/grenOS/releases/download/depot-apt/magasin.json";
pub const CATALOGUE_LIVRE: &str = "/usr/share/grenos/catalogue.json";
pub const PAGE: &str = "https://grenos.vercel.app/grenget";

/// L'anglais par défaut ; le français si ~/.config/grenos/langue le dit, ou $LANG.
fn langue_fr() -> bool {
    match crate::commun::lire(maison().join(".config/grenos/langue")).trim() {
        "fr" => true,
        "en" => false,
        _ => std::env::var("LANG").unwrap_or_default().starts_with("fr"),
    }
}

/// « org.exemple.App » : un identifiant Flathub complet (trois parties au moins).
pub fn id_flathub(nom: &str) -> bool {
    let p: Vec<&str> = nom.split('.').collect();
    p.len() >= 3 && p.iter().all(|x| !x.is_empty() && x.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'))
}

/// Minuscules, sans accents ni espaces : « Écran » trouve « ecran ».
pub fn simplifier(texte: &str) -> String {
    texte.to_lowercase().chars().filter_map(|c| {
        let c = match c {
            'à' | 'â' | 'ä' => 'a', 'é' | 'è' | 'ê' | 'ë' => 'e', 'î' | 'ï' => 'i', 'ô' | 'ö' | 'œ' => 'o',
            'ù' | 'û' | 'ü' => 'u', 'ç' => 'c', x => x,
        };
        (!(c.is_whitespace() || c == '_' || c == '-')).then_some(c)
    }).collect()
}

/// Le mot cherché ouvre-t-il ce texte (ou s'y trouve-t-il, `partout`), à une
/// faute près (deux s'il est long) ? Une lettre de trop, oubliée, changée, ou
/// deux lettres inversées : « serveer », « discrod ».
fn presque(cherche: &str, texte: &str, partout: bool) -> bool {
    let (c, m): (Vec<char>, Vec<char>) = (cherche.chars().collect(), texte.chars().collect());
    let permis = if c.len() >= 10 { 2 } else { 1 };
    let mut l: Vec<Vec<usize>> = vec![(0..=m.len()).map(|i| if partout { 0 } else { i }).collect()];
    for i in 1..=c.len() {
        let mut ligne = vec![i];
        for j in 1..=m.len() {
            let mut d = (l[i - 1][j] + 1).min(ligne[j - 1] + 1).min(l[i - 1][j - 1] + usize::from(c[i - 1] != m[j - 1]));
            if i > 1 && j > 1 && c[i - 1] == m[j - 2] && c[i - 2] == m[j - 1] {
                d = d.min(l[i - 2][j - 2] + 1);
            }
            ligne.push(d);
        }
        l.push(ligne);
    }
    l[c.len()].iter().min().is_some_and(|d| *d <= permis)
}

/// La place d'une fiche dans une recherche, comme GrenPlace (grenplace.js) :
/// 0 dans son nom, 1 sa description en parle, 2 presque son nom, 3 presque sa
/// description.
fn rang(a: &Value, mot: &str) -> Option<u8> {
    let contient = |cles: &[&str]| cles.iter().any(|k| simplifier(champ(a, k)).contains(mot));
    if contient(&["nom", "slug"]) {
        Some(0)
    } else if contient(&["description", "rayon", "editeur"]) {
        Some(1)
    } else if mot.chars().count() < 5 {
        None
    } else if presque(mot, &simplifier(champ(a, "nom")), true) {
        Some(2)
    } else {
        champ(a, "description").split(|x: char| !x.is_alphanumeric()).map(simplifier)
            .any(|m| m.chars().count() > 3 && presque(mot, &m, false)).then_some(3)
    }
}

fn champ<'a>(a: &'a Value, k: &str) -> &'a str {
    a.get(k).and_then(Value::as_str).unwrap_or("")
}

/// La fiche désignée par un slug, un nom ou un identifiant exact.
pub fn trouver<'a>(applis: &'a [Value], nom: &str) -> Option<&'a Value> {
    let s = simplifier(nom);
    applis.iter().find(|a| [champ(a, "slug"), champ(a, "nom"), champ(a, "identifiant")].iter().any(|x| simplifier(x) == s))
}

struct G {
    s: Sortie,
}

impl G {
    fn t(&self, en: &str, fr: &str) -> String {
        self.s.t(en, fr)
    }
    fn v(&self, cle: &str) -> String {
        match cle {
            "chercher" => self.t("search", "chercher"),
            "installer" => self.t("install", "installer"),
            "enlever" => self.t("remove", "enlever"),
            "liste" => self.t("list", "liste"),
            "maj" => self.t("update", "maj"),
            "proposer" => self.t("suggest", "proposer"),
            "aide" => self.t("help", "aide"),
            x => x.into(),
        }
    }
    fn ok(&self, texte: &str) {
        println!("{}{texte}", self.s.c(VERT, "✓ "));
    }
    fn non(&self, texte: &str) {
        eprintln!("{}{texte}", self.s.c(ROUGE, "✗ "));
    }
    fn titre(&self, texte: &str) -> String {
        format!("{}{}", self.s.c(VIOLET, "● "), self.s.g(BLANC, texte))
    }

    fn ligne_appli(&self, a: &Value, marque: bool) {
        let puce = if marque { self.s.c(VERT, "●") } else { self.s.c(GRIS, "○") };
        let description: String = champ(a, "description").chars().take(60).collect();
        println!("  {puce} {} {}{}", self.s.g(BLEU, &ljust(champ(a, "slug"), 18)), champ(a, "nom"), self.s.c(GRIS, &format!(" — {description}")));
    }

    /// (applications, origine). Le réseau d'abord, borné à six secondes.
    fn catalogue(&self, en_ligne: bool) -> (Vec<Value>, String) {
        let valables = |d: &Value| -> Vec<Value> { d.get("applications").and_then(Value::as_array).into_iter().flatten().filter(|a| crate::reglages::magasin::fiche_valable(a)).cloned().collect() };
        let garde = maison().join(".cache/grenos/catalogue.json");
        if en_ligne {
            let o = Command::new("curl").args(["-fsSL", "--max-time", "6", "-A", "grenget", CATALOGUE_EN_LIGNE]).stderr(Stdio::null()).output();
            if let Ok(o) = o.ok().filter(|o| o.status.success()).ok_or(()) {
                if let Ok(d) = serde_json::from_slice::<Value>(&o.stdout) {
                    let applis = valables(&d);
                    if !applis.is_empty() {
                        let _ = crate::commun::ecrire(&garde, &d.to_string(), 0o644);
                        return (applis, self.t("online", "en ligne"));
                    }
                }
            }
        }
        for (chemin, origine) in [(garde, self.t("last known", "dernier connu")), (CATALOGUE_LIVRE.into(), self.t("shipped with the image", "livré avec l'image"))] {
            if let Ok(d) = serde_json::from_str::<Value>(&crate::commun::lire(&chemin)) {
                let applis = valables(&d);
                if !applis.is_empty() {
                    return (applis, origine);
                }
            }
        }
        (Vec::new(), self.t("not found", "introuvable"))
    }
}

fn installe(a: &Value) -> bool {
    let id = champ(a, "identifiant");
    if champ(a, "source") == "flatpak" {
        return Command::new("flatpak").args(["info", id]).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    }
    Command::new("dpkg-query").args(["-W", "-f=${Status}", id]).stderr(Stdio::null()).output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("install ok installed"))
}

fn lanceur() -> Vec<String> {
    if Command::new("sudo").args(["-n", "true"]).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success()) {
        vec!["sudo".into(), "-n".into()]
    } else {
        vec!["pkexec".into()]
    }
}

fn lancer(c: &[String]) -> i32 {
    Command::new(&c[0]).args(&c[1..]).status().map(|s| s.code().unwrap_or(1)).unwrap_or(127)
}

fn flathub(nom: &str) -> Value {
    serde_json::json!({"slug": nom, "nom": nom, "source": "flatpak", "identifiant": nom})
}

fn chercher(g: &G, args: &[String]) -> i32 {
    if args.is_empty() {
        g.non(&g.t("Usage: grenget search <word>", "Usage : grenget chercher <mot>"));
        return 2;
    }
    let brut = args.join(" ");
    let mot = simplifier(&brut);
    let (applis, origine) = g.catalogue(true);
    let mut classees: Vec<(u8, &Value)> = applis.iter().filter_map(|a| rang(a, &mot).map(|r| (r, a))).collect();
    classees.sort_by_key(|x| x.0);
    let trouvees: Vec<&Value> = classees.into_iter().map(|x| x.1).collect();
    if !trouvees.is_empty() {
        println!("{}", g.s.c(GRIS, &g.t(&format!("{} app(s) · {origine} catalog", trouvees.len()), &format!("{} application(s) · catalogue {origine}", trouvees.len()))));
        for a in trouvees.iter().take(40) {
            g.ligne_appli(a, false);
        }
        println!("{}{}", g.s.c(GRIS, &g.t("\nTo install: ", "\nPour installer : ")), g.s.c(BLEU, &format!("grenget {} {}", g.v("installer"), champ(trouvees[0], "slug"))));
        return 0;
    }
    println!("{}", g.s.c(GRIS, &g.t(&format!("Nothing in the grenOS catalog for “{brut}”. On Flathub:"), &format!("Rien dans le catalogue grenOS pour « {brut} ». Sur Flathub :"))));
    let r = Command::new("flatpak").args(["search", &brut]).stderr(Stdio::null()).output();
    let (code, sortie) = r.map(|o| (o.status.success(), String::from_utf8_lossy(&o.stdout).trim().to_string())).unwrap_or((false, String::new()));
    if code && !sortie.is_empty() && !sortie.contains("No matches") {
        println!("{sortie}");
        println!("{}{}", g.s.c(GRIS, &g.t("\nAn ID from the “Application ID” column installs too: ", "\nUn identifiant de la colonne « Application ID » s'installe aussi : ")),
                 g.s.c(BLEU, &format!("grenget {} org.example.App", g.v("installer"))));
    } else {
        println!("{}{}{}", g.s.c(GRIS, &g.t("  no results. ", "  aucun résultat. ")), g.s.c(BLEU, &format!("grenget {}", g.v("proposer"))), g.s.c(GRIS, &g.t(" to ask for it.", " pour la demander.")));
    }
    0
}

fn installer(g: &G, args: &[String]) -> i32 {
    if args.is_empty() {
        g.non(&g.t("Usage: grenget install <app> [<app>…]", "Usage : grenget installer <application> [<application>…]"));
        return 2;
    }
    let (applis, _) = g.catalogue(true);
    let mut code_final = 0;
    for nom in args {
        let a = match trouver(&applis, nom) {
            Some(a) => a.clone(),
            None if id_flathub(nom) => flathub(nom),
            None => {
                g.non(&format!("{}{}{}", g.t(&format!("“{nom}” isn't in the catalog. "), &format!("« {nom} » n'est pas dans le catalogue. ")),
                               g.s.c(GRIS, &g.t("Search: ", "Cherche : ")), g.s.c(BLEU, &format!("grenget {} {nom}", g.v("chercher")))));
                code_final = 1;
                continue;
            }
        };
        let (n, id, source, slug) = (champ(&a, "nom"), champ(&a, "identifiant"), champ(&a, "source"), champ(&a, "slug"));
        if installe(&a) {
            g.ok(&g.t(&format!("{n} is already installed."), &format!("{n} est déjà installé.")));
            continue;
        }
        println!("{}{}", g.titre(&g.t(&format!("Installing {n}"), &format!("Installation de {n}"))), g.s.c(GRIS, &format!(" ({source} · {id})")));
        let code = if source == "flatpak" {
            let _ = Command::new("flatpak").args(["remote-add", "--if-not-exists", "flathub", "https://dl.flathub.org/repo/flathub.flatpakrepo"]).stdout(Stdio::null()).stderr(Stdio::null()).status();
            lancer(&["flatpak", "install", "-y", "--noninteractive", "flathub", id].map(String::from))
        } else {
            // Le dépôt de l'éditeur (Claude Desktop…), branché seulement ici.
            let editeur = ["list", "deb"].iter().any(|e| std::path::Path::new(&format!("/usr/share/grenos/depots/{id}.{e}")).is_file());
            let mut code = 0;
            if editeur {
                let mut c = lanceur();
                c.extend(["/usr/lib/grenos/grenos-depot-editeur".to_string(), id.to_string()]);
                code = lancer(&c);
            }
            if code == 0 {
                let mut maj = lanceur();
                maj.extend(["apt-get", "update", "-qq"].map(String::from));
                lancer(&maj);
                let mut c = lanceur();
                c.extend(["apt-get", "install", "-y"].map(String::from));
                if editeur {
                    c.push("--install-recommends".into());
                }
                c.push(id.into());
                code = lancer(&c);
            }
            code
        };
        if code == 0 {
            g.ok(&format!("{}{}", g.t(&format!("{n} is installed. It's in the menu, and opens with "), &format!("{n} est installé. Il est dans le menu, et s'ouvre par ")),
                          g.s.c(BLEU, &g.t(&format!("gren open {slug}"), &format!("gren ouvrir {slug}")))));
        } else {
            g.non(&g.t(&format!("Installing {n} stopped (code {code})."), &format!("L'installation de {n} s'est arrêtée (code {code}).")));
            code_final = code;
        }
    }
    code_final
}

fn enlever(g: &G, args: &[String]) -> i32 {
    if args.is_empty() {
        g.non(&g.t("Usage: grenget remove <app>", "Usage : grenget enlever <application>"));
        return 2;
    }
    let (applis, _) = g.catalogue(false);
    let mut code_final = 0;
    for nom in args {
        let a = trouver(&applis, nom).cloned().or_else(|| id_flathub(nom).then(|| flathub(nom)));
        let Some(a) = a.filter(installe) else {
            g.non(&g.t(&format!("“{nom}” isn't installed."), &format!("« {nom} » n'est pas installé.")));
            code_final = 1;
            continue;
        };
        let (n, id) = (champ(&a, "nom"), champ(&a, "identifiant"));
        let code = if champ(&a, "source") == "flatpak" {
            lancer(&["flatpak", "uninstall", "-y", "--noninteractive", id].map(String::from))
        } else {
            let mut c = lanceur();
            c.extend(["apt-get", "remove", "-y", id].map(String::from));
            lancer(&c)
        };
        if code == 0 {
            g.ok(&g.t(&format!("{n} is uninstalled. Your own files weren't touched."), &format!("{n} est désinstallé. Tes fichiers à toi n'ont pas été touchés.")));
        } else {
            g.non(&g.t(&format!("Uninstalling {n} stopped (code {code})."), &format!("La désinstallation de {n} s'est arrêtée (code {code}).")));
            code_final = code;
        }
    }
    code_final
}

fn liste(g: &G) -> i32 {
    let (applis, _) = g.catalogue(false);
    let flatpaks: std::collections::BTreeSet<String> = Command::new("flatpak").args(["list", "--app", "--columns=application"]).stderr(Stdio::null()).output()
        .map(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().map(String::from).collect()).unwrap_or_default();
    let connues: Vec<&Value> = applis.iter().filter(|a| (champ(a, "source") == "flatpak" && flatpaks.contains(champ(a, "identifiant"))) || (champ(a, "source") == "apt" && installe(a))).collect();
    println!("{}", g.titre(&g.t(&format!("{} catalog app(s) installed", connues.len()), &format!("{} application(s) du catalogue installée(s)", connues.len()))));
    for a in &connues {
        g.ligne_appli(a, true);
    }
    let autres: Vec<&String> = flatpaks.iter().filter(|f| !applis.iter().any(|a| champ(a, "identifiant") == f.as_str())).collect();
    if !autres.is_empty() {
        let noms = autres.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ");
        println!("{}{noms}", g.s.c(GRIS, &g.t(&format!("\n  and {} other Flatpak(s): ", autres.len()), &format!("\n  et {} autre(s) Flatpak : ", autres.len()))));
    }
    0
}

fn info(g: &G, args: &[String]) -> i32 {
    if args.is_empty() {
        g.non(&g.t("Usage: grenget info <app>", "Usage : grenget info <application>"));
        return 2;
    }
    let (applis, _) = g.catalogue(true);
    let voulu = args.join(" ");
    let Some(a) = trouver(&applis, &voulu) else {
        g.non(&g.t(&format!("“{voulu}” isn't in the catalog."), &format!("« {voulu} » n'est pas dans le catalogue.")));
        return 1;
    };
    println!("{}{}", g.titre(champ(a, "nom")), g.s.c(GRIS, &format!(" — {}", champ(a, "editeur"))));
    let installee = if installe(a) { g.t("yes", "oui") } else { g.t("no", "non") };
    for (e, v) in [(g.t("Category", "Rayon"), champ(a, "rayon").to_string()), ("Source".into(), format!("{} · {}", champ(a, "source"), champ(a, "identifiant"))),
                   (g.t("Website", "Site"), champ(a, "site").to_string()), (g.t("Installed", "Installée"), installee)] {
        println!("  {} {v}", g.s.c(GRIS, &ljust(&e, 10)));
    }
    println!("\n  {}", champ(a, "description"));
    0
}

fn maj(g: &G) -> i32 {
    println!("{}", g.titre(&g.t("Updating apps", "Mise à jour des applications")));
    let code = lancer(&["flatpak", "update", "-y", "--noninteractive"].map(String::from));
    if code == 0 {
        g.ok(&format!("{}{}", g.t("Apps up to date. The system itself installs at the next restart: ", "Applications à jour. Le système, lui, s'installe au prochain redémarrage : "), g.s.c(BLEU, "gren maj")));
    }
    code
}

fn proposer(g: &G) -> i32 {
    println!("{}", g.titre(&g.t("Suggest an app for the grenOS catalog", "Proposer une application au catalogue grenOS")));
    println!("{}{}", g.s.c(GRIS, &g.t("  A page explains everything and takes your suggestion: ", "  Une page explique tout et prend ta proposition : ")), g.s.c(BLEU, PAGE));
    println!("{}", g.s.c(GRIS, &g.t("  It goes into the queue, an automatic check verifies it,", "  Elle passe en attente, une vérification automatique la contrôle,")));
    println!("{}", g.s.c(GRIS, &g.t("  then it's reviewed before it reaches GrenPlace and grenget.", "  puis elle est relue avant d'arriver dans GrenPlace et dans grenget.")));
    let _ = Command::new("setsid").args(["xdg-open", PAGE]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    0
}

fn temprep(args: &[String]) -> i32 {
    use std::os::unix::process::CommandExt;
    let mut chemin = std::path::PathBuf::from("/usr/lib/grenos/temprep");
    if !chemin.is_file() {
        // Lancé depuis le dépôt : à côté de ce programme.
        if let Ok(soi) = std::env::current_exe() {
            chemin = soi.parent().unwrap_or(std::path::Path::new("/")).join("../lib/grenos/temprep");
        }
    }
    let e = Command::new(&chemin).args(args).exec();
    eprintln!("grenget : temprep ne s'ouvre pas ({e})");
    1
}

fn aide(g: &G) -> i32 {
    println!("{}", g.titre(&g.t("grenget — grenOS apps", "grenget — les applications de grenOS")));
    let (mot, nom) = (g.t("<word>", "<mot>"), g.t("<name>", "<nom>"));
    let lignes = [
        (format!("{} {mot}", g.v("chercher")), g.t("find an app", "trouver une application")),
        (format!("{} {nom}", g.v("installer")), g.t("install it (several at once if you like)", "l'installer (plusieurs à la fois si tu veux)")),
        (format!("{} {nom}", g.v("enlever")), g.t("uninstall it", "la désinstaller")),
        (g.v("liste"), g.t("what's installed", "ce qui est installé")),
        (format!("info {nom}"), g.t("its page", "sa fiche")),
        (g.v("maj"), g.t("update the apps", "mettre les applications à jour")),
        (g.v("proposer"), g.t("suggest an app for the catalog", "proposer une application au catalogue")),
        (g.t("temprep open|send", "temprep ouvrir|envoyer"), g.t("commands sent to another PC on your network", "des commandes envoyées à un autre PC de ton réseau")),
    ];
    for (verbe, texte) in lignes {
        println!("  {} {texte}", g.s.c(BLEU, &ljust(&format!("grenget {verbe}"), 26)));
    }
    println!("{}", g.s.c(GRIS, &g.t(&format!("\n  The catalog is GrenPlace's. How it works: {PAGE}"), &format!("\n  Le catalogue est celui de GrenPlace. Comment ça marche : {PAGE}"))));
    println!("{}", g.s.c(GRIS, &g.t("  The French verbs work too (installer, chercher…).", "  Les verbes anglais marchent aussi (install, search…).")));
    0
}

pub fn principal(args: &[String]) -> i32 {
    let g = G { s: Sortie { fr: langue_fr(), couleur: crate::gren::couleur_permise() } };
    if args.first().map(String::as_str) == Some("--slugs") {
        // Pour la complétion de grensh : rien que les noms, sans réseau.
        let (applis, _) = g.catalogue(false);
        println!("{}", applis.iter().map(|a| champ(a, "slug")).collect::<Vec<_>>().join(" "));
        return 0;
    }
    let Some(premier) = args.first().filter(|a| *a != "-h" && *a != "--help") else { return aide(&g) };
    let commande = match premier.as_str() {
        "search" => "chercher", "install" => "installer", "remove" | "uninstall" => "enlever", "list" => "liste",
        "show" => "info", "upgrade" | "update" => "maj", "help" => "aide", "suggest" => "proposer", x => x,
    };
    let reste = &args[1..];
    match commande {
        "chercher" => chercher(&g, reste),
        "installer" => installer(&g, reste),
        "enlever" => enlever(&g, reste),
        "liste" => liste(&g),
        "info" => info(&g, reste),
        "maj" => maj(&g),
        "proposer" => proposer(&g),
        "aide" => aide(&g),
        "temprep" => temprep(reste),
        _ => {
            g.non(&format!("{}{}{}", g.t(&format!("“{premier}” isn't a grenget command. "), &format!("« {premier} » n'est pas une commande de grenget. ")),
                           g.s.c(GRIS, &g.t("Type ", "Tape ")), g.s.c(BLEU, &format!("grenget {}", g.v("aide")))));
            2
        }
    }
}

#[cfg(test)]
mod essais {
    use super::*;

    /// Sur le VRAI catalogue : ce qu'on tape, et la première fiche affichée.
    #[test]
    fn la_recherche_pardonne() {
        let c: Value = serde_json::from_str(include_str!("../../data/catalogue.json")).unwrap();
        let applis = c["applications"].as_array().unwrap();
        let premiere = |brut: &str| {
            let mot = simplifier(brut);
            applis.iter().filter_map(|a| rang(a, &mot).map(|r| (r, a))).min_by_key(|x| x.0).map(|x| champ(x.1, "slug").to_string()).unwrap_or_default()
        };
        for mot in ["serveur", "serveurs", "server", "servers", "serveer", "grenserver", "gren server", "grenserveur", "GrenServeurs", "grenserveer", "grenservers"] {
            assert_eq!(premiere(mot), "grenserveurs", "« {mot} »");
        }
        assert_eq!(premiere("discrod"), "discord");
        assert_eq!(premiere("steam"), "steam");
        assert_eq!(premiere("zzzzzz"), "");
    }

    #[test]
    fn simplifier_et_trouver() {
        assert_eq!(simplifier("Écran de Veille"), "ecrandeveille");
        assert_eq!(simplifier("OBS-Studio"), "obsstudio");
        assert!(id_flathub("org.exemple.App") && !id_flathub("discord") && !id_flathub("org..App"));
        let applis = vec![serde_json::json!({"slug": "obs", "nom": "OBS Studio", "identifiant": "com.obsproject.Studio"})];
        assert!(trouver(&applis, "obs studio").is_some() && trouver(&applis, "com.obsproject.Studio").is_some() && trouver(&applis, "x").is_none());
    }
}
