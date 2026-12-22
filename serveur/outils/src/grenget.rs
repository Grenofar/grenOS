//! `grenget` sur un serveur : les mêmes verbes que sur un grenOS ordinaire,
//! le catalogue des serveurs, et tout Debian derrière. Pas de Flatpak.

use crate::applis::{catalogue, chercher as chercher_debian, installes, paquets_de, Fiche};
use crate::commun::{c, ljust, non, ok, t, titre, BLEU, GRIS, VERT};

/// Minuscules, sans accents : « Médias » trouve « medias ».
fn simplifier(x: &str) -> String {
    x.to_lowercase().chars().filter_map(|c| match c {
        'à' | 'â' | 'ä' => Some('a'),
        'é' | 'è' | 'ê' | 'ë' => Some('e'),
        'î' | 'ï' => Some('i'),
        'ô' | 'ö' => Some('o'),
        'ù' | 'û' | 'ü' => Some('u'),
        'ç' => Some('c'),
        ' ' | '-' | '_' => None,
        x => Some(x),
    }).collect()
}

fn montrer(f: &Fiche, la: bool) {
    println!("  {} {} {}", if la { c(VERT, "●") } else { c(GRIS, "○") }, c(BLEU, &ljust(&f.slug, 16)), format_args!("{} {}", f.nom, c(GRIS, &format!("— {}", f.description))));
}

fn est_la(f: &Fiche, la: &std::collections::HashSet<String>) -> bool {
    f.paquets.first().is_some_and(|p| la.contains(p))
}

fn chercher(args: &[String]) -> i32 {
    let mot = args.join(" ");
    let (s, la) = (simplifier(&mot), installes());
    let v: Vec<Fiche> = catalogue().into_iter().filter(|f| [&f.slug, &f.nom, &f.description, &f.rayon].iter().any(|x| simplifier(x).contains(&s))).collect();
    if mot.is_empty() || !v.is_empty() {
        let mut rayon = String::new();
        for f in &v {
            if f.rayon != rayon {
                titre(&f.rayon);
                rayon = f.rayon.clone();
            }
            montrer(f, est_la(f, &la));
        }
        return 0;
    }
    println!("{}", c(GRIS, t("Not in the catalog. In Debian:", "Pas dans le catalogue. Dans Debian :")));
    let v = chercher_debian(&mot);
    if v.is_empty() {
        println!("  {}", t("no results", "aucun résultat"));
        return 1;
    }
    for (n, d) in v {
        println!("  {} {}", c(BLEU, &ljust(&n, 28)), c(GRIS, &d));
    }
    0
}

fn agir(action: &str, args: &[String]) -> i32 {
    if args.is_empty() {
        non(t("Which application?", "Quelle application ?"));
        return 2;
    }
    let mut code = 0;
    for a in args {
        let Some((nom, paquets, fiche)) = paquets_de(a) else {
            non(&format!("« {a} » : {} grenget {} {a}", t("not found. Try", "introuvable. Essaie"), t("search", "chercher")));
            code = 1;
            continue;
        };
        titre(&nom);
        let r = crate::gren::script(action, &paquets);
        if r != 0 {
            code = r;
            non(&format!("{nom} : {}", t("stopped, see above.", "arrêté, le détail est au-dessus.")));
            continue;
        }
        ok(&format!("{nom} {}", if action == "installer" { t("is installed.", "est installé.") } else { t("is removed.", "est enlevé.") }));
        if let (Some(f), "installer") = (fiche, action) {
            if let (Some(p), Some((ip, _))) = (f.port, crate::appairage::adresses_locales().first()) {
                println!("  {}", c(BLEU, &format!("http://{ip}:{p}")));
            }
            if !f.apres.is_empty() {
                println!("  {}", c(GRIS, &f.apres));
            }
        }
    }
    code
}

fn liste() -> i32 {
    let la = installes();
    let v: Vec<Fiche> = catalogue().into_iter().filter(|f| est_la(f, &la)).collect();
    titre(&format!("{} {}", v.len(), t("catalog application(s) installed", "application(s) du catalogue installée(s)")));
    v.iter().for_each(|f| montrer(f, true));
    0
}

fn info(args: &[String]) -> i32 {
    let Some((nom, paquets, fiche)) = args.first().and_then(|a| paquets_de(a)) else {
        non(t("Which application?", "Quelle application ?"));
        return 2;
    };
    titre(&nom);
    if let Some(f) = fiche {
        println!("  {}\n  {}", f.description, c(GRIS, &f.site));
    }
    println!("  {} {}", c(GRIS, t("Packages", "Paquets")), paquets.join(", "));
    0
}

fn aide() -> i32 {
    titre(t("grenget — this server's applications", "grenget — les applications de ce serveur"));
    for (v, x) in [
        (t("search [word]", "chercher [mot]"), t("the catalog, then all of Debian", "le catalogue, puis tout Debian")),
        (t("install NAME", "installer NOM"), t("install it", "l'installer")),
        (t("remove NAME", "enlever NOM"), t("remove it", "l'enlever")),
        (t("list", "liste"), t("what's installed", "ce qui est installé")),
        (t("info NAME", "info NOM"), t("its page", "sa fiche")),
        (t("update", "maj"), t("update everything", "tout mettre à jour")),
    ] {
        println!("  {} {x}", c(BLEU, &ljust(&format!("grenget {v}"), 26)));
    }
    0
}

pub fn principal(args: &[String]) -> i32 {
    let reste = args.get(1..).unwrap_or(&[]);
    match args.first().map(String::as_str).unwrap_or("aide") {
        "search" | "chercher" => chercher(reste),
        "install" | "installer" => agir("installer", reste),
        "remove" | "uninstall" | "enlever" => agir("enlever", reste),
        "list" | "liste" => liste(),
        "info" | "show" => info(reste),
        "update" | "upgrade" | "maj" => crate::gren::maj(),
        "help" | "aide" | "-h" | "--help" => aide(),
        x => {
            non(&format!("« {x} » : {}", t("unknown command", "commande inconnue")));
            aide();
            2
        }
    }
}
