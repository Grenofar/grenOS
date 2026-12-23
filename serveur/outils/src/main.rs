//! `grenserveur`, et sur grenOS Serveur `gren` et `grenget` : un seul
//! programme, qui regarde sous quel nom on l'appelle.

use grenserveur::commun::{c, jauge, ljust, non, ok, t, taille, titre, BLEU, GRIS, ROUGE, VERT};
use grenserveur::gestion::{self, Serveur};
use serde_json::json;
use std::io::Write;

fn rate(e: String) -> i32 {
    non(&e);
    1
}

fn dit(r: Result<(), String>, bien: &str) -> i32 {
    match r {
        Ok(()) => {
            ok(bien);
            0
        }
        Err(e) => rate(e),
    }
}

fn de_hexa(s: &str) -> Option<String> {
    let o: Option<Vec<u8>> = (0..s.len() / 2).map(|i| u8::from_str_radix(s.get(2 * i..2 * i + 2)?, 16).ok()).collect();
    String::from_utf8(o?).ok()
}

// ---- Le PC qui gère ---------------------------------------------------------------

/// L'état de chaque serveur, tous demandés en même temps : un serveur éteint
/// ne retarde pas les autres.
fn etats(v: Vec<Serveur>) -> i32 {
    if v.is_empty() {
        println!("{}", t("No server yet. On the server: grenserveur link, then here: grenserveur add CODE", "Aucun serveur pour l'instant. Sur le serveur : grenserveur relier, puis ici : grenserveur ajouter CODE"));
        return 0;
    }
    let fils: Vec<_> = v.into_iter().map(|s| std::thread::spawn(move || {
        let r = gestion::Lien::ouvrir(&s).and_then(|l| {
            let e = l.demander("etat", json!({}));
            l.fermer();
            e
        });
        (s, r)
    })).collect();
    let mut code = 0;
    for f in fils {
        let Ok((s, r)) = f.join() else { continue };
        match r {
            Ok(e) => {
                let part = |a: &serde_json::Value| (a[0].as_f64().unwrap_or(0.0), a[1].as_f64().unwrap_or(1.0).max(1.0));
                let (mu, mt) = part(&e["memoire"]);
                println!("{} {} {}", c(VERT, "●"), c(BLEU, &ljust(&s.nom, 18)), c(GRIS, &format!("{} · {}", s.adresse, e["systeme"].as_str().unwrap_or(""))));
                println!("    {} {} {:>3.0} %", ljust("CPU", 8), jauge(e["cpu"].as_f64().unwrap_or(0.0)), e["cpu"].as_f64().unwrap_or(0.0) * 100.0);
                println!("    {} {} {} / {}", ljust(t("Memory", "Mémoire"), 8), jauge(mu / mt), taille(mu as u64), taille(mt as u64));
                if let Some(d) = e["disques"].get(0) {
                    let (u, tt) = (d["utilise"].as_u64().unwrap_or(0), d["total"].as_u64().unwrap_or(1).max(1));
                    println!("    {} {} {} / {}", ljust(t("Disk", "Disque"), 8), jauge(u as f64 / tt as f64), taille(u), taille(tt));
                }
            }
            Err(e) => {
                code = 1;
                println!("{} {} {}", c(ROUGE, "○"), c(BLEU, &ljust(&s.nom, 18)), c(GRIS, &e));
            }
        }
    }
    code
}

fn lancer(args: &[String]) -> i32 {
    let tous = args.first().is_some_and(|a| a == "--tous" || a == "--all");
    let coupe = args.iter().position(|a| a == "--").unwrap_or(1);
    let texte = args.get(if args.get(coupe).is_some_and(|a| a == "--") { coupe + 1 } else { coupe }..).unwrap_or(&[]).join(" ");
    if args.is_empty() || texte.is_empty() {
        non(t("Usage: grenserveur run NAME|--all -- command", "Usage : grenserveur lancer NOM|--tous -- commande"));
        return 2;
    }
    let cibles = if tous { gestion::liste() } else {
        match gestion::trouver(&args[0]) {
            Ok(s) => vec![s],
            Err(e) => return rate(e),
        }
    };
    let mut pire = 0;
    for s in cibles {
        if tous {
            titre(&s.nom);
        }
        let r = gestion::Lien::ouvrir(&s).and_then(|l| {
            let r = l.suivre("commande", json!({"texte": texte}), |_| {}, |x| {
                print!("{x}");
                let _ = std::io::stdout().flush();
            });
            l.fermer();
            r
        });
        match r {
            Ok((code, _)) => pire = pire.max(code),
            Err(e) => pire = pire.max(rate(e)),
        }
    }
    pire
}

fn ajouter(args: &[String]) -> i32 {
    let (mut code, mut adresse, mut port, mut lien) = (None, None, None, None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--port" => port = it.next().and_then(|p| p.parse().ok()),
            "--lien" | "--link" => lien = it.next().cloned(),
            _ if code.is_none() && lien.is_none() => code = Some(a.clone()),
            _ => adresse = Some(a.clone()),
        }
    }
    let r = match (lien, code) {
        (Some(l), c) => gestion::ajouter_par_lien(&l, adresse.or(c).as_deref().unwrap_or(""), port),
        (None, Some(c)) => {
            println!("{}", grenserveur::commun::c(GRIS, t("Looking for the server…", "Je cherche le serveur…")));
            gestion::ajouter_par_code(&c, adresse.as_deref(), port)
        }
        _ => {
            non(t("Usage: grenserveur add CODE [address] [--port N]", "Usage : grenserveur ajouter CODE [adresse] [--port N]"));
            return 2;
        }
    };
    match r {
        Ok(s) => {
            ok(&format!("{} {} ({}).", s.nom, t("is linked", "est relié"), s.adresse));
            etats(vec![s])
        }
        Err(e) => rate(e),
    }
}

fn barre() -> impl FnMut(f64) {
    let mut dernier = -1;
    move |p| {
        let n = (p * 100.0) as i32;
        if n != dernier {
            dernier = n;
            eprint!("\r  {} {n:>3} %", jauge(p));
            if n >= 100 {
                eprintln!();
            }
        }
    }
}

fn aide() -> i32 {
    let l = |v: &str, x: &str| println!("  {} {x}", c(BLEU, &ljust(&format!("grenserveur {v}"), 38)));
    titre(t("From the PC that manages", "Depuis le PC qui gère"));
    l(t("add CODE [address]", "ajouter CODE [adresse]"), t("link a server (its code is shown by “link”)", "relier un serveur (son code s'affiche avec « relier »)"));
    l(t("status [NAME]", "etat [NOM]"), t("all your servers at a glance", "tous tes serveurs d'un coup d'œil"));
    l(t("activity", "activite"), t("requests made, space left, time switched on", "les requêtes faites, la place restante, le temps allumé"));
    l(t("ssh NAME", "ssh NOM"), t("a terminal on it", "un terminal dessus"));
    l(t("run NAME|--all -- command", "lancer NOM|--tous -- commande"), t("one command, on one or on all", "une commande, sur un ou sur tous"));
    l(t("send NAME file…", "envoyer NOM fichier…"), t("into its storage", "vers son stockage"));
    l(t("get NAME path", "prendre NOM chemin"), t("from its storage, here", "depuis son stockage, ici"));
    l(t("find NAME", "retrouver NOM"), t("its address changed: look for it", "son adresse a changé : le chercher"));
    l(t("rename NAME NEW", "renommer NOM NOUVEAU"), "");
    l(t("remove NAME", "retirer NOM"), t("stop managing it from here", "ne plus le gérer d'ici"));
    l(t("shared", "commun"), t("one storage over several servers", "un seul stockage, sur plusieurs serveurs"));
    l("mcp json", t("the JSON to paste so an AI drives your servers", "le JSON à coller pour qu'une IA commande tes serveurs"));
    l(t("networks", "reseaux"), t("what this PC sees: box, mesh, passages", "ce que ce PC voit : box, mesh, passages"));
    println!();
    titre(t("On the server", "Sur le serveur"));
    l(t("link", "relier"), t("show a code to link it", "afficher un code pour le relier"));
    l(t("allow 'ssh-ed25519 …'", "autoriser 'ssh-ed25519 …'"), t("without a code (rented server)", "sans code (serveur loué)"));
    l(t("pcs", "pc"), t("the PCs that manage it", "les PC qui le gèrent"));
    l(t("forget [PC]", "oublier [PC]"), t("one of them, or all", "l'un d'eux, ou tous"));
    l(t("host on|off", "hote activer|desactiver"), t("this PC becomes a server, or stops", "ce PC devient un serveur, ou arrête"));
    0
}

/// Ce que ce PC a demandé à ses serveurs, la place, et le temps allumé.
fn activite() -> i32 {
    let v = grenserveur::activite::vue();
    let n = |x: &serde_json::Value| x.as_u64().unwrap_or(0);
    let temps = |s: u64| match (s / 86400, s / 3600 % 24, s / 60 % 60) {
        (0, 0, m) => format!("{m} min"),
        (0, h, m) => format!("{h} h {m} min"),
        (j, h, _) => format!("{j} {} {h} h", t("d", "j")),
    };
    titre(&format!("{} : {}", t("Requests", "Requêtes"), n(&v["requetes"])));
    println!("  {}", c(GRIS, &format!("{} {}, {} {}, {} {}", n(&v["aujourdhui"]), t("today", "aujourd'hui"), n(&v["ia"]), t("by the AI", "par l'IA"), n(&v["ratees"]), t("failed", "ratées"))));
    for s in gestion::liste() {
        let m = &v["serveurs"][&s.id];
        let (u, tt) = (n(&m["disque"][0]), n(&m["disque"][1]));
        if tt == 0 {
            println!("  {} {}", c(BLEU, &ljust(&s.nom, 18)), c(GRIS, t("not seen yet", "pas encore vu")));
            continue;
        }
        println!("  {} {} {} {}, {} {} · {} {} · {} {}", c(BLEU, &ljust(&s.nom, 18)), jauge(u as f64 / tt as f64), taille(u), t("used", "utilisés"), taille(tt.saturating_sub(u)), t("left", "restants"),
            t("on for", "allumé"), temps(n(&m["allume"])), n(&m["requetes"]), t("requests", "requêtes"));
    }
    0
}

/// `grenserveur commun …` : le stockage commun à plusieurs serveurs.
fn commun(a: &[String]) -> i32 {
    use grenserveur::reunion::{self, Voulu};
    let un = |i: usize| a.get(i).map(String::as_str).unwrap_or("");
    let liens = gestion::Liens::default();
    let dire = |s: &str, t: &str| println!("  {} {t}", c(BLEU, &ljust(if s.is_empty() { "·" } else { s }, 16)));
    // NOM, NOM=ADRESSE, NOM:PLACE (en Go), ou les deux.
    let voulu = |x: &String| -> Result<Voulu, String> {
        let (x, place) = x.rsplit_once(':').and_then(|(x, p)| p.trim_end_matches(['G', 'o', 'B']).parse::<u64>().ok().map(|p| (x, Some(p * 1_000_000_000)))).unwrap_or((x, None));
        let (nom, adresse) = x.split_once('=').map_or((x, None), |(n, a)| (n, Some(a.to_string())));
        Ok(Voulu { serveur: gestion::trouver(nom)?, adresse, place })
    };
    let r: Result<(), String> = match un(0) {
        "creer" | "create" => {
            let copies = a.iter().position(|x| x == "--copies").and_then(|i| a.get(i + 1)?.parse().ok());
            let noms: Vec<&String> = a[1..].iter().take_while(|x| *x != "--copies").collect();
            noms.iter().map(|x| voulu(x)).collect::<Result<Vec<_>, _>>().and_then(|v| reunion::creer(&liens, &v, copies.unwrap_or(v.len().min(2) as u64), &dire))
        }
        "ajouter" | "add" => a.get(1).ok_or_else(|| t("Which server?", "Quel serveur ?").to_string()).and_then(&voulu).and_then(|v| reunion::ajouter(&liens, &v, &dire)),
        "retirer" | "remove" => {
            let v = reunion::vue(&liens);
            let id = v["commun"]["serveurs"].as_array().into_iter().flatten().find(|s| s["nom"] == un(1)).and_then(|s| s["id"].as_str().map(String::from));
            id.ok_or_else(|| t("This server isn't in it.", "Ce serveur n'en fait pas partie.").to_string()).and_then(|id| reunion::retirer(&liens, &id, &dire))
        }
        "defaire" | "destroy" if un(1) == "--oui" || un(1) == "--yes" => reunion::defaire(&liens, &dire),
        "defaire" | "destroy" => Err(t("This erases every file in it, everywhere. Add --yes.", "Ça efface tous ses fichiers, partout. Ajoute --oui.").into()),
        "liste" | "list" => reunion::porte(&liens).and_then(|s| liens.vers(&s.id)?.demander("stockage", json!({"chemin": un(1), "commun": true}))).map(|v| {
            for f in v.as_array().into_iter().flatten() {
                println!("  {} {}", if f["dossier"] == true { c(BLEU, &ljust("dossier", 10)) } else { c(GRIS, &ljust(&taille(f["taille"].as_u64().unwrap_or(0)), 10)) }, f["nom"].as_str().unwrap_or(""));
            }
        }),
        "envoyer" | "send" => reunion::porte(&liens).and_then(|s| a[1..].iter().try_for_each(|f| {
            let nom = std::path::Path::new(f).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            gestion::deposer(&s, f.as_ref(), &nom, true, &mut barre())
        })),
        "prendre" | "get" => reunion::porte(&liens).and_then(|s| gestion::prendre(&s, un(1), ".".as_ref(), true, &mut barre())).map(|_| ()),
        "ou" | "where" => reunion::ou(&liens, un(1)).map(|v| {
            for s in v["sur"].as_array().into_iter().flatten() {
                println!("  {} {} / {}", c(BLEU, &ljust(s["nom"].as_str().unwrap_or(""), 16)), s["morceaux"], v["morceaux"]);
            }
        }),
        "cle" | "key" if !un(1).is_empty() => reunion::porte(&liens).and_then(|s| liens.vers(&s.id)?.demander("commun", json!({"action": "cle_creer", "nom": un(1), "ecrire": !a.iter().any(|x| x == "--lecture")}))).map(|k| println!("{}", serde_json::to_string_pretty(&k).unwrap_or_default())),
        "" | "etat" | "status" => {
            let v = reunion::vue(&liens);
            if v["commun"].is_null() {
                println!("{}", t("No shared storage yet: grenserveur shared create NAME NAME …", "Pas encore de stockage commun : grenserveur commun creer NOM NOM …"));
            } else {
                println!("{}", serde_json::to_string_pretty(&v["commun"]).unwrap_or_default());
            }
            liens.fermer_tout();
            return 0;
        }
        _ => Err(t("create, add, remove, status, list, send, get, where, key, destroy", "creer, ajouter, retirer, etat, liste, envoyer, prendre, ou, cle, defaire").into()),
    };
    liens.fermer_tout();
    // Une question a déjà sa réponse à l'écran, parfois du JSON pour un programme.
    if r.is_ok() && ["liste", "list", "ou", "where", "cle", "key"].contains(&un(0)) {
        return 0;
    }
    dit(r, t("Done.", "C'est fait."))
}

/// Le bouton d'arrêt de la machine. systemd-logind s'en charge d'habitude,
/// mais il lui faut dbus : cinq mégaoctets à deux pour attendre un bouton.
/// Ceci dort dans le noyau jusqu'à l'appui.
#[cfg(target_os = "linux")]
fn bouton() -> i32 {
    use std::io::Read;
    let texte = grenserveur::commun::lire("/proc/bus/input/devices");
    let chemins: Vec<String> = texte.split("\n\n").filter(|b| b.contains("Power Button"))
        .filter_map(|b| b.split_whitespace().find(|m| m.starts_with("event")).map(|e| format!("/dev/input/{e}"))).collect();
    let fils: Vec<_> = chemins.into_iter().filter_map(|c| std::fs::File::open(c).ok()).map(|mut f| {
        std::thread::Builder::new().stack_size(32 * 1024).spawn(move || {
            // struct input_event : 16 octets d'heure, type, code, valeur.
            let mut e = [0u8; 24];
            while f.read_exact(&mut e).is_ok() {
                let (genre, code, valeur) = (u16::from_ne_bytes([e[16], e[17]]), u16::from_ne_bytes([e[18], e[19]]), i32::from_ne_bytes([e[20], e[21], e[22], e[23]]));
                if (genre, code, valeur) == (1, 116, 1) {
                    grenserveur::commun::reussit("systemctl", &["--no-block", "poweroff"]);
                }
            }
        })
    }).collect();
    for f in fils.into_iter().flatten() {
        let _ = f.join();
    }
    0
}

fn principal(args: &[String]) -> i32 {
    let un = |i: usize| args.get(i).map(String::as_str).unwrap_or("");
    let reste = args.get(1..).unwrap_or(&[]);
    let serveur = |f: &dyn Fn(Serveur) -> i32| gestion::trouver(un(1)).map(f).unwrap_or_else(rate);
    match un(0) {
        // Appelés par la machine, pas par une personne.
        "api" => grenserveur::api::servir(),
        "recevoir" => match (de_hexa(un(1)), un(2).parse()) {
            (Some(c), Ok(n)) => match if un(3) == "commun" { grenserveur::s3::recevoir } else { grenserveur::stockage::recevoir }(&c, n, &mut std::io::stdin().lock()) {
                Ok(()) => 0,
                Err(e) => {
                    eprintln!("{e}");
                    1
                }
            },
            _ => 2,
        },
        "donner" => match de_hexa(un(1)).ok_or_else(String::new).and_then(|c| if un(2) == "commun" { grenserveur::s3::donner } else { grenserveur::stockage::donner }(&c, &mut std::io::stdout().lock())) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("{e}");
                1
            }
        },
        "commun" | "shared" => commun(reste),
        "mcp" => match un(1) {
            "" => grenserveur::mcp::servir(),
            "json" => {
                println!("{}", grenserveur::mcp::json_a_coller("grenserveur"));
                0
            }
            "tout" | "lecture" | "rien" => dit(grenserveur::mcp::permettre(un(1)), un(1)),
            _ => aide(),
        },
        "reseaux" | "networks" => {
            grenserveur::passage::decrire();
            0
        }
        "passages" => {
            for (a, p) in grenserveur::passage::renouveler() {
                println!("{}:{p}", if a.is_empty() { "?" } else { &a });
            }
            0
        }
        #[cfg(target_os = "linux")]
        "bouton" => bouton(),
        #[cfg(unix)]
        "conteneur" => grenserveur::hote::conteneur(),
        // Le PC qui gère.
        "ajouter" | "add" => ajouter(reste),
        "liste" | "list" => {
            for s in gestion::liste() {
                println!("  {} {}", c(BLEU, &ljust(&s.nom, 18)), c(GRIS, &format!("{}:{}", s.adresse, s.port)));
            }
            0
        }
        "etat" | "status" => if un(1).is_empty() { etats(gestion::liste()) } else { serveur(&|s| etats(vec![s])) },
        "activite" | "activity" => match un(1) {
            "json" => {
                println!("{}", grenserveur::activite::vue());
                0
            }
            "effacer" | "clear" => dit(grenserveur::activite::effacer(), t("The list of requests is empty. The totals remain.", "La liste des requêtes est vide. Les nombres restent.")),
            _ => activite(),
        },
        "ssh" => serveur(&|s| gestion::terminal(&s, args.iter().any(|a| a == "--fenetre"))),
        "lancer" | "run" => lancer(reste),
        "envoyer" | "send" => serveur(&|s| {
            let mut code = 0;
            for f in args.get(2..).unwrap_or(&[]) {
                let nom = std::path::Path::new(f).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                println!("  {nom}");
                if let Err(e) = gestion::deposer(&s, f.as_ref(), &nom, false, &mut barre()) {
                    code = rate(e);
                }
            }
            code
        }),
        "prendre" | "get" => serveur(&|s| match gestion::prendre(&s, un(2), ".".as_ref(), false, &mut barre()) {
            Ok(p) => dit(Ok(()), &p.display().to_string()),
            Err(e) => rate(e),
        }),
        "retrouver" | "find" => serveur(&|s| match gestion::retrouver(&s.id) {
            Ok(s) => dit(Ok(()), &format!("{} : {}", s.nom, s.adresse)),
            Err(e) => rate(e),
        }),
        "renommer" | "rename" => serveur(&|s| dit(gestion::modifier(&s.id, Some(un(2)), None, None).map(|_| ()), un(2))),
        "retirer" | "remove" => serveur(&|s| dit(gestion::retirer(&s.id), t("Removed from this PC. The server itself hasn't changed.", "Retiré de ce PC. Le serveur, lui, n'a pas changé."))),
        // Une fois par jour, par grenos-serveur-maj.timer.
        #[cfg(unix)]
        "verifier" => grenserveur::gren::script("verifier", &[]),
        "cle" | "key" => match gestion::ma_cle() {
            Ok(k) => {
                println!("{k}");
                0
            }
            Err(e) => rate(e),
        },
        // Le serveur.
        "relier" | "link" => grenserveur::appairage::commande_relier(reste),
        "autoriser" | "allow" => {
            let cle = reste.join(" ");
            let nom = cle.split_whitespace().nth(2).unwrap_or("pc").to_string();
            match grenserveur::hote::autoriser(&cle, &nom).and_then(|_| grenserveur::hote::lien()) {
                Ok(l) => {
                    ok(t("Allowed. In GrenServeurs, paste this link and the server's address:", "Autorisé. Dans GrenServeurs, colle ce lien et l'adresse du serveur :"));
                    println!("{l}");
                    0
                }
                Err(e) => rate(e),
            }
        }
        "pc" | "pcs" => {
            for (_, n) in grenserveur::hote::autorises() {
                println!("  {} {n}", c(VERT, "●"));
            }
            0
        }
        "oublier" | "forget" => match grenserveur::hote::oublier(reste.first().map(String::as_str)) {
            Ok(n) => dit(Ok(()), &format!("{n} {}", t("PC(s) removed.", "PC retiré(s)."))),
            Err(e) => rate(e),
        },
        "hote" | "host" => match un(1) {
            "activer" | "on" => dit(grenserveur::hote::activer(), t("This PC is now a server. Link it: grenserveur link", "Ce PC est maintenant un serveur. Relie-le : grenserveur relier")),
            "desactiver" | "off" => dit(grenserveur::hote::desactiver(), t("This PC is no longer a server.", "Ce PC n'est plus un serveur.")),
            "relier" => grenserveur::appairage::relier_pour_la_fenetre(),
            "etat" | "status" => {
                println!("{}", grenserveur::hote::etat());
                0
            }
            _ => aide(),
        },
        "version" | "--version" => {
            println!("grenserveur {}", grenserveur::VERSION);
            0
        }
        "" | "aide" | "help" | "-h" | "--help" => aide(),
        x => {
            non(&format!("« {x} » : {}", t("unknown command", "commande inconnue")));
            aide();
            2
        }
    }
}

fn main() {
    // La fenêtre nous lance par pkexec, avec le « umask » 002 du bureau : le
    // dossier des clés naissait ouvert au groupe, et le serveur SSH refusait
    // alors TOUTES les clés (23 décembre).
    // SAFETY: umask ne touche que nous, avant tout autre fil.
    #[cfg(unix)]
    unsafe {
        libc::umask(0o022);
    }
    let mut a = std::env::args();
    #[allow(unused_variables)]
    let nom = a.next().unwrap_or_default();
    let args: Vec<String> = a.collect();
    #[cfg(unix)]
    {
        // Appelé par SSH sans connexion complète, le PATH n'a pas les dossiers
        // de l'administrateur : dpkg et systemctl les cherchent.
        let p = std::env::var("PATH").unwrap_or_default();
        if !p.contains("/usr/sbin") {
            std::env::set_var("PATH", format!("/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin:{p}"));
        }
        let code = match nom.rsplit('/').next().unwrap_or("") {
            "gren" => grenserveur::gren::principal(&args),
            "grenget" => grenserveur::grenget::principal(&args),
            _ => principal(&args),
        };
        std::process::exit(code);
    }
    #[cfg(windows)]
    std::process::exit(principal(&args));
}
