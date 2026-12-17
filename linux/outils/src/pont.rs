//! Le pont entre les pages de grenos-ui et ce que la machine sait d'elle-même
//! (9 décembre ; avant, pont.py lancé par python3 à chaque appel).
//!
//! Mêmes fonctions, mêmes réponses JSON au mot près — les pages (hub.js,
//! jeux.js, reglages.js, grenplace.js) et les preuves série de la
//! construction (« reglages son : melangeur ») n'ont rien à changer.
//!
//! RÈGLES DU PONT : seules les fonctions de `appeler` répondent ; une erreur
//! rend Err(phrase), jamais une panique jusqu'à la fenêtre ; une fonction qui
//! rapporte en continu (le diagnostic) passe par `suivre`, la dernière ligne
//! porte `"fin": true`.

use crate::reglages::{composants, heure, magasin, maj, partitions, securite, son};
use crate::{ecran, jeux, materiel, navigateur, sante};
use serde_json::{json, Value};
use std::path::Path;

/// « 3,5 » : un nombre à la française.
fn nombre(valeur: f64, decimales: usize) -> String {
    format!("{valeur:.decimales$}").replace('.', ",")
}

fn chaine(a: &Value, cle: &str) -> Result<String, String> {
    match a.get(cle) {
        Some(Value::String(s)) => Ok(s.clone()),
        Some(Value::Null) | None => Err(format!("TypeError : argument « {cle} » manquant")),
        Some(v) => Ok(v.to_string()),
    }
}

fn chaine_ou(a: &Value, cle: &str, defaut: &str) -> String {
    match a.get(cle) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => defaut.into(),
        Some(v) => v.to_string(),
    }
}

/// La vérité de Python : null, false, 0, "", [] et {} sont faux.
fn vrai(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0) != 0.0,
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}

/// Une réponse, une seule.
pub fn appeler(fonction: &str, a: &Value) -> Result<Value, String> {
    match fonction {
        "hub_etat" => Ok(hub_etat()),
        "magasin_catalogue" => Ok(magasin::catalogue()),
        "magasin_retards" => {
            let apps = a.get("applications").and_then(Value::as_array).cloned().unwrap_or_default();
            Ok(json!({"retards": magasin::retards(&apps)}))
        }
        "jeux_vue" => Ok(jeux_vue()),
        "jeux_paquet_nvidia" => Ok(jeux_paquet_nvidia()),
        "jeux_preparer_rocket" => Ok(json!({"manque": jeux::preparer_rocket_league()})),
        "jeux_poser_fortnite" => Ok(json!({"manque": jeux::poser_fortnite()})),
        "reglages_ecran" => Ok(reglages_ecran(&chaine_ou(a, "nom", ""))),
        "reglages_ecran_appliquer" => reglages_ecran_appliquer(a),
        "reglages_ecran_garder" => {
            ecran::noter(&chaine(a, "nom")?, &chaine(a, "mode")?, &chaine(a, "taux")?);
            ecran::noter_tout();
            Ok(json!({"souci": ""}))
        }
        "reglages_ecran_revenir" => Ok(json!({"souci": ecran::appliquer(&chaine(a, "nom")?, &chaine(a, "taille")?, &chaine(a, "brut")?, false)})),
        "reglages_ecran_proposition" => {
            if ecran::deja_propose() || !virtuelle().is_empty() {
                return Ok(json!({"proposition": null}));
            }
            let p = ecran::meilleure_frequence();
            if let Some(p) = &p {
                ecran::noter_proposition(p);
            }
            Ok(json!({"proposition": p}))
        }
        "reglages_affichage" => Ok(reglages_affichage()),
        "reglages_affichage_reessayer" => Ok(json!({"souci": demarrer_unite("grenos-affichage-reessayer.service")})),
        "reglages_affichage_confirmer" => Ok(json!({"souci": demarrer_unite("grenos-affichage-confirmer.service")})),
        "reglages_composants" => {
            if !composants::present() {
                return Ok(json!({"present": false, "composants": []}));
            }
            Ok(json!({"present": true, "composants": composants::composants()}))
        }
        "reglages_composants_chercher" => {
            if !composants::rafraichir() {
                return Ok(json!({"texte": "La liste des constructeurs n'a pas pu être relue. Vérifie le réseau."}));
            }
            let attendues = composants::mises_a_jour();
            if attendues.is_empty() {
                return Ok(json!({"texte": "Tous les composants sont à jour."}));
            }
            Ok(json!({"texte": attendues.iter().map(|(n, de, vers)| format!("{n} : {de} vers {vers}")).collect::<Vec<_>>().join("\n")}))
        }
        "reglages_securite" => Ok(json!({
            "resume": securite::resume(),
            "present": securite::present(),
            "signatures": securite::signatures().0,
            "majAuto": securite::maj_auto(),
            "parefeu": securite::pare_feu_actif(),
            "dossier": securite::dossier_analyse(),
        })),
        "reglages_son" => Ok(reglages_son()),
        "reglages_son_regler" => {
            let valeur = chaine_ou(a, "valeur", "");
            match chaine(a, "geste")?.as_str() {
                "sortie" => son::choisir_sortie(&valeur),
                "volume" => son::regler_volume(valeur.trim().parse::<f64>().map_err(|e| format!("ValueError : {e}"))?),
                "muet" => son::basculer_muet(),
                _ => {}
            }
            Ok(json!({}))
        }
        "reglages_heure" => {
            let (fuseau, automatique, _) = heure::etat();
            Ok(json!({"fuseau": fuseau, "automatique": automatique, "fuseaux": heure::fuseaux()}))
        }
        "reglages_heure_regler" => reglages_heure_regler(a),
        "reglages_materiel" => Ok(reglages_materiel()),
        "reglages_maj" => Ok(reglages_maj()),
        "reglages_navigateurs" => Ok(json!({"navigateurs": navigateur::liste()})),
        "reglages_navigateur_choisir" => {
            let souci = navigateur::choisir(&chaine(a, "identifiant")?);
            Ok(json!({"souci": souci, "navigateurs": navigateur::liste()}))
        }
        "reglages_partitions" => Ok(partitions::etat()),
        "reglages_partitions_monter" => {
            let chemin = chaine(a, "chemin")?;
            let souci = if a.get("monter").is_none() || vrai(a.get("monter")) { partitions::monter(&chemin) } else { partitions::demonter(&chemin) };
            let mut e = partitions::etat();
            e["souci"] = json!(souci);
            Ok(e)
        }
        _ => Err("fonction inconnue".into()),
    }
}

/// Une fonction qui rapporte au fil de l'eau : chaque ligne, puis la
/// dernière qui porte `"fin": true`.
pub fn suivre(fonction: &str, a: &Value, rappel: &mut dyn FnMut(Value)) -> Result<(), String> {
    match fonction {
        "hub_diagnostic" => {
            let mot = |v: &str| match v { sante::BON => "bon", sante::DOUTE => "a surveiller", _ => "en echec" };
            let resultats = sante::diagnostic(&mut |r| rappel(json!({"nom": r.0, "etat": mot(r.1), "detail": r.2})));
            let (etat, phrase) = sante::verdict(&resultats);
            rappel(json!({"fin": true, "etat": mot(etat), "phrase": phrase, "points": resultats.len()}));
            Ok(())
        }
        autre => appeler(autre, a).map(rappel),
    }
}

// ---- grenHub --------------------------------------------------------------

fn hub_etat() -> Value {
    let machine = sante::demarrage();
    let matos = materiel::resume();
    let mut paves: Vec<(String, Vec<(String, String)>)> = vec![
        ("La machine".into(), vec![
            ("Nom".into(), machine.nom_machine.clone()),
            ("Version".into(), machine.version.clone()),
            ("Noyau Linux".into(), machine.noyau.clone()),
            ("Allumée depuis".into(), sante::duree_lisible(machine.debout)),
            ("Genre".into(), if matos.virtuelle.is_empty() { "machine réelle".into() } else { "machine virtuelle".into() }),
        ]),
        ("Processeur et mémoire".into(), vec![
            ("Processeur".into(), matos.processeur.clone()),
            ("Cœurs".into(), matos.coeurs.to_string()),
            ("Mémoire vive".into(), format!("{} Go, dont {} Go libres", nombre(matos.memoire, 1), nombre(matos.memoire_libre, 1))),
        ]),
        ("Affichage".into(), vec![
            ("Carte".into(), if matos.carte.is_empty() { "carte inconnue".into() } else { matos.carte.clone() }),
            ("Pilote".into(), if matos.pilote.is_empty() { "aucun pilote nommé".into() } else { matos.pilote.clone() }),
        ]),
    ];
    let disques: Vec<(String, String)> = matos.disques.iter().map(|d| {
        (d.nom.clone(), format!("{}{}", materiel::genre_du_disque(d), if d.modele.is_empty() { String::new() } else { format!(", {}", d.modele) }))
    }).collect();
    paves.push(("Disques".into(), if disques.is_empty() { vec![("Aucun".into(), "aucun disque vu".into())] } else { disques }));
    let cartes: Vec<(String, String)> = sante::cartes_reseau(Path::new("/sys/class/net")).into_iter().map(|c| {
        (c.nom, format!("{}, {}{}", c.genre, c.etat, if c.adresse.is_empty() { String::new() } else { format!(", {}", c.adresse) }))
    }).collect();
    paves.push(("Réseau".into(), if cartes.is_empty() { vec![("Aucune".into(), "cette machine n'a pas de carte réseau".into())] } else { cartes }));
    let usb = sante::peripheriques_usb(Path::new("/sys/bus/usb/devices"));
    let mut lignes: Vec<(String, String)> = usb.iter().take(8).map(|a| (a.nom.clone(), if a.pilotes.is_empty() { "aucun pilote".into() } else { a.pilotes.join(", ") })).collect();
    if usb.len() > 8 {
        lignes.push(("…".into(), format!("et {} autre(s)", usb.len() - 8)));
    }
    paves.push(("USB".into(), if lignes.is_empty() { vec![("Aucun".into(), "rien de branché".into())] } else { lignes }));
    let chaleurs = sante::temperatures(Path::new("/sys/class/hwmon"), Path::new("/sys/class/thermal"));
    let souffle = sante::ventilateurs(Path::new("/sys/class/hwmon"));
    let mut lignes: Vec<(String, String)> = chaleurs.iter().take(6).map(|(n, d)| (n.clone(), format!("{} °C", nombre(*d, 0)))).collect();
    lignes.extend(souffle.iter().take(4).map(|(n, t)| (n.clone(), format!("{} tr/min", nombre(*t as f64, 0)))));
    if let Some(p) = sante::batterie(Path::new("/sys/class/power_supply")) {
        lignes.push(("Batterie".into(), format!("{} %, {}", p.charge.map(|c| c.to_string()).unwrap_or_else(|| "?".into()), p.etat)));
    }
    paves.push(("Température et énergie".into(), if lignes.is_empty() { vec![("Aucune sonde".into(), "cette machine n'en déclare pas".into())] } else { lignes }));
    let echecs: Vec<(String, String)> = sante::unites_en_echec().into_iter().map(|e| ("En échec".into(), e)).collect();
    paves.push(("Services".into(), if echecs.is_empty() { vec![("Tout va bien".into(), "aucun service en échec".into())] } else { echecs }));
    json!({
        "paves": paves.into_iter().map(|(t, l)| json!({"titre": t, "lignes": l.into_iter().map(|(n, v)| json!([n, v])).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        "sondes": chaleurs.len(),
        "ventilateurs": souffle.len(),
    })
}

// ---- Jeux -------------------------------------------------------------------

fn coupe(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

fn jeux_vue() -> Value {
    let infos = materiel::resume();
    let (marche, detail) = jeux::vulkan();
    let (paquet, conseil) = jeux::pilote_propose();
    let outils: Vec<Value> = jeux::outils().as_array().cloned().unwrap_or_default().into_iter().map(|mut o| {
        let installe = jeux::installe(o["source"].as_str().unwrap_or(""), o["identifiant"].as_str().unwrap_or(""));
        o["installe"] = json!(installe);
        o
    }).collect();
    json!({
        "coeurs": infos.coeurs,
        "memoire": infos.memoire,
        "carte": coupe(&infos.carte, 56),
        "pilote": coupe(&infos.pilote, 56),
        "virtuelle": !jeux::machine_virtuelle().is_empty(),
        "vulkan": marche,
        "vulkan_detail": detail,
        "pilote_paquet": paquet,
        "pilote_conseil": conseil,
        "gamemode_pose": jeux::gamemode_pose(),
        "gamemode_arme": jeux::gamemode_arme(),
        "option_steam": jeux::OPTION_STEAM,
        "outils": outils,
        "jeux": jeux::jeux(),
        "heroic": jeux::HEROIC,
        "epic_rocket": jeux::EPIC_ROCKET,
        "heroic_pose": jeux::heroic_pose(),
        "rocket_prete": jeux::rocket_league_prete(),
        "roblox_pose": jeux::roblox_pose(),
        "fortnite_pose": jeux::fortnite_pose(),
    })
}

/// Le paquet exact du pilote NVIDIA : le signé de Canonical d'abord, puis le
/// dépôt de NVIDIA, puis ce que conseille nvidia-detect.
fn jeux_paquet_nvidia() -> Value {
    if Path::new("/usr/share/grenos/depots/nvidia-driver-580-open.signe").is_file() {
        return json!({"paquet": jeux::variante_nvidia()});
    }
    if Path::new("/usr/share/grenos/depots/nvidia-driver.list").is_file() {
        return json!({"paquet": "nvidia-driver"});
    }
    let sortie = materiel::sortie_bornee("nvidia-detect", &[], std::time::Duration::from_secs(30)).map(|(_, s)| s).unwrap_or_default();
    let trouve = sortie.split(|c: char| c.is_whitespace()).find(|m| m.starts_with("nvidia-") && m["nvidia-".len()..].contains("driver"));
    json!({"paquet": trouve.unwrap_or("nvidia-driver")})
}

// ---- Réglages ---------------------------------------------------------------

/// Le nom de l'hyperviseur (« oracle », « kvm »…), ou "" sur un vrai PC.
fn virtuelle() -> String {
    match materiel::sortie_bornee("systemd-detect-virt", &[], std::time::Duration::from_secs(3)) {
        Some((true, s)) if !matches!(s.trim(), "" | "none") => s.trim().to_string(),
        _ => String::new(),
    }
}

fn reglages_ecran(nom: &str) -> Value {
    let sorties = ecran::sorties();
    let Some(premier) = sorties.iter().find(|s| s.nom == nom).or(sorties.first()) else {
        return json!({"ecran": null, "modes": [], "ecrans": []});
    };
    let mut modes = premier.modes.clone();
    // sorted(reverse=True) de Python est stable : à surface égale, l'ordre reste.
    modes.sort_by_key(|m| std::cmp::Reverse(ecran::surface(&m.taille)));
    let rendu: Vec<Value> = modes.iter().map(|m| json!({
        "taille": m.taille,
        "taux": ecran::frequences_proposees_avec(&m.taux, &[]).into_iter().map(|(a, b, n)| json!({"arrondi": a, "brut": b, "annoncee": n})).collect::<Vec<_>>(),
    })).collect();
    let edids = ecran::edids();
    let identite = |s: &ecran::Sortie| edids.get(&s.nom).and_then(|e| ecran::decrire_edid(e)).map(|d| d.reference).unwrap_or_default();
    let ecrans: Vec<Value> = sorties.iter().map(|s| json!({
        "nom": s.nom, "principal": s.principal, "actuelle": s.actuelle, "taux": s.taux, "allume": s.allume, "reference": identite(s),
    })).collect();
    let bornes = ecran::limites(premier);
    json!({
        "ecran": {"nom": premier.nom, "actuelle": premier.actuelle, "taux": premier.taux, "principal": premier.principal,
                  "reference": identite(premier), "max_definition": bornes.definition, "max_frequence": bornes.frequence},
        "modes": rendu, "virtuelle": virtuelle(), "ecrans": ecrans,
    })
}

/// Essaie une définition SANS la noter ; la page compte 15 s et revient
/// d'elle-même à l'ancienne sans « Garder » (comme Windows).
fn reglages_ecran_appliquer(a: &Value) -> Result<Value, String> {
    let (nom, taille, brut) = (chaine(a, "nom")?, chaine(a, "taille")?, chaine(a, "brut")?);
    let avant = ecran::sorties().into_iter().find(|s| s.nom == nom);
    let precedent = avant.map(|s| json!({"taille": s.actuelle, "brut": s.taux})).unwrap_or(Value::Null);
    let (souci, mode, taux) = if vrai(a.get("annoncee")) {
        (ecran::appliquer(&nom, &taille, &brut, false), taille.clone(), brut.clone())
    } else {
        let (l, h) = taille.split_once('x').ok_or("ValueError : définition illisible")?;
        let v: f64 = brut.parse().map_err(|e| format!("ValueError : {e}"))?;
        let (souci, mode) = ecran::essayer_mode(&nom, l.parse().unwrap_or(0), h.parse().unwrap_or(0), v, false);
        (souci, mode, String::new())
    };
    Ok(json!({"souci": souci, "precedent": precedent, "mode": mode, "taux": taux}))
}

fn etat_affichage(nom: &str) -> String {
    for dossier in ["/run/live/medium/grenos", "/etc/grenos"] {
        let chemin = Path::new(dossier).join(nom);
        if chemin.exists() {
            let t = crate::commun::lire(&chemin).trim().to_string();
            return if t.is_empty() { "oui".into() } else { t };
        }
    }
    String::new()
}

/// Quel affichage tourne (20 novembre) : sur une RTX 50 repliée sur l'image
/// du firmware, la page le dit et permet de réessayer.
fn reglages_affichage() -> Value {
    let l = |p: &Path| crate::commun::lire(p).trim().to_string();
    let (mut rtx50, mut pilotes) = (false, Vec::new());
    let mut appareils: Vec<std::path::PathBuf> = std::fs::read_dir("/sys/bus/pci/devices").into_iter().flatten().flatten().map(|e| e.path()).collect();
    appareils.sort();
    for d in appareils {
        if !l(&d.join("class")).starts_with("0x03") {
            continue;
        }
        let pilote = std::fs::canonicalize(d.join("driver")).ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default();
        pilotes.push(pilote);
        let ident = u32::from_str_radix(l(&d.join("device")).trim_start_matches("0x"), 16).unwrap_or(0);
        if l(&d.join("vendor")) == "0x10de" && (0x2B00..=0x2FFF).contains(&ident) {
            rtx50 = true;
        }
    }
    let cartes_drm = std::fs::read_dir("/sys/class/drm").into_iter().flatten().flatten().any(|e| {
        let n = e.file_name().to_string_lossy().into_owned();
        n.strip_prefix("card").is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit())) && !n.contains('-')
    });
    let mode = if pilotes.iter().any(|p| p == "nvidia") {
        "nvidia"
    } else if pilotes.iter().any(|p| p == "nouveau") {
        "nouveau"
    } else if !cartes_drm && Path::new("/dev/fb0").exists() {
        "firmware"
    } else {
        "autre"
    };
    json!({"mode": mode, "rtx50": rtx50, "choix": etat_affichage("affichage"), "essai": !etat_affichage("affichage-essai").is_empty(),
           "peut_reessayer": rtx50 && mode == "firmware"})
}

fn demarrer_unite(unite: &str) -> String {
    match crate::materiel::sortie_bornee("systemctl", &["start", unite], std::time::Duration::from_secs(30)) {
        Some((true, _)) => String::new(),
        _ => {
            let o = std::process::Command::new("systemctl").args(["is-active", unite]).output();
            if o.is_ok_and(|o| o.status.success()) { String::new() } else { "refusé".into() }
        }
    }
}

/// L'état du son et le diagnostic, en phrases, comme la page d'avant. Les
/// « lignes_serie » sont des preuves exigées par la construction.
fn reglages_son() -> Value {
    let lu = materiel::son_et_video();
    let profils = if lu.profils_alsa > 0 {
        format!("{} profils ALSA trouvés.", lu.profils_alsa)
    } else {
        "Aucun profil ALSA trouvé : sur un portable récent, le son peut rester muet sans eux.".into()
    };
    let carte = if lu.carte.is_empty() {
        "Aucune carte son détectée.".to_string()
    } else {
        format!("Carte son : {}{}.", lu.carte, if lu.module.is_empty() { String::new() } else { format!(", pilotée par {}", lu.module) })
    };
    let decodeur = if lu.decodeur { "Le décodeur vidéo est installé." } else { "Aucun décodeur vidéo installé." };
    let pilotes = if lu.pilotes_video > 0 {
        format!("{} pilote{} de décodage vidéo sur la carte graphique.", lu.pilotes_video, if lu.pilotes_video > 1 { "s" } else { "" })
    } else {
        "Aucun pilote de décodage vidéo sur la carte graphique : les vidéos seront décodées par le processeur.".into()
    };
    let canaux = &lu.melangeur;
    let coupes: Vec<&materiel::Canal> = canaux.iter().filter(|c| c.coupe).collect();
    let bas: Vec<&materiel::Canal> = canaux.iter().filter(|c| !c.coupe && c.niveau.is_some_and(|n| n < 10)).collect();
    let melangeur = if !coupes.is_empty() {
        format!("LE SON EST COUPÉ dans le mélangeur de la carte : {}. C'est la cause la plus probable d'un silence complet. Ouvre le mélangeur ci-dessus et remonte-les.",
                coupes.iter().map(|c| c.nom.as_str()).collect::<Vec<_>>().join(", "))
    } else if !bas.is_empty() {
        format!("Le mélangeur de la carte est très bas : {}.", bas.iter().map(|c| format!("{} à {} %", c.nom, c.niveau.unwrap_or(0))).collect::<Vec<_>>().join(", "))
    } else if !canaux.is_empty() {
        format!("Le mélangeur de la carte est ouvert ({}).", canaux.iter().filter_map(|c| c.niveau.map(|n| format!("{} {n} %", c.nom))).collect::<Vec<_>>().join(", "))
    } else {
        "Aucun canal de mélangeur lisible sur cette carte.".into()
    };
    let priorite = match lu.temps_reel {
        Some(true) => "PipeWire tourne en temps réel : le son tiendra quand la machine peine.",
        Some(false) => "PipeWire ne tourne PAS en temps réel : le son hachera dès que la machine peine.",
        None => "PipeWire ne tourne pas.",
    };
    let (verdict_sortie, _) = son::diagnostic();
    let melange_serie = canaux.iter().map(|c| format!("{} {} {}", c.nom, c.niveau.map(|n| format!("{n}%")).unwrap_or_else(|| "?".into()), if c.coupe { "COUPE" } else { "ouvert" })).collect::<Vec<_>>().join(", ");
    let lignes = vec![
        format!("reglages son : {} profils ALSA, carte {}, decodeur {}, {} pilotes video", lu.profils_alsa,
                if lu.carte.is_empty() { "aucune" } else { &lu.carte }, if lu.decodeur { "present" } else { "absent" }, lu.pilotes_video),
        format!("reglages son : melangeur {}", if melange_serie.is_empty() { "illisible" } else { &melange_serie }),
        format!("reglages son : sortie — {verdict_sortie}"),
    ];
    let diagnostic = [verdict_sortie.as_str(), &melangeur, priorite, &carte, &profils, decodeur, &pilotes].join("\n");
    json!({
        "sorties": son::sorties().into_iter().map(|(n, d)| json!([n, d])).collect::<Vec<_>>(),
        "courante": son::sortie_actuelle(),
        "volume": son::volume(),
        "muet": son::muet(),
        "diagnostic": diagnostic,
        "lignes_serie": lignes,
    })
}

fn reglages_heure_regler(a: &Value) -> Result<Value, String> {
    let geste = chaine(a, "geste")?;
    let valeur = a.get("valeur").cloned().unwrap_or(Value::Null);
    if geste == "fuseau" {
        let v = chaine(a, "valeur")?;
        let souci = heure::choisir_fuseau(&v);
        return Ok(json!({"texte": if souci.is_empty() { format!("Fuseau : {v}.") } else { souci }}));
    }
    if geste == "automatique" {
        let actif = vrai(Some(&valeur));
        let souci = heure::horloge_automatique(actif);
        let texte = if !souci.is_empty() { souci } else if actif { "L'heure se règle toute seule.".into() } else { "L'heure ne se règle plus toute seule.".into() };
        return Ok(json!({"texte": texte}));
    }
    let texte = match &valeur { Value::String(s) => s.trim().to_string(), Value::Null => "None".into(), v => v.to_string() };
    if texte.is_empty() {
        return Ok(json!({"texte": "Écris une date et une heure."}));
    }
    let souci = heure::regler(&texte);
    Ok(json!({"texte": if souci.is_empty() { format!("Heure réglée sur {texte}.") } else { souci }}))
}

fn reglages_materiel() -> Value {
    let i = materiel::resume();
    let mut lignes = vec![
        json!(["Processeur", format!("{} cœurs", i.coeurs)]),
        json!(["Modèle", coupe(&i.processeur, 52)]),
        json!(["Mémoire vive", format!("{} Go ({} Go libres)", nombre(i.memoire, 1), nombre(i.memoire_libre, 1))]),
        json!(["Carte graphique", coupe(&i.carte, 52)]),
        json!(["Pilote", coupe(&i.pilote, 52)]),
        json!(["Système sur", format!("{:.0} Go ({:.0} Go libres)", i.disque, i.disque_libre)]),
    ];
    for (index, d) in i.disques.iter().enumerate() {
        let nom = if d.modele.is_empty() { &d.nom } else { &d.modele };
        let etiquette = if index == 0 && i.disques.len() == 1 { "Disque".to_string() } else { format!("Disque {}", index + 1) };
        lignes.push(json!([etiquette, format!("{} — {} ({})", coupe(nom, 34), materiel::genre_du_disque(d), d.nom)]));
    }
    if i.disques.is_empty() {
        lignes.push(json!(["Disques", "aucun disque vu : rien à installer dessus"]));
    }
    let mut explication = String::from("grenOS utilise d'office tout ce que la machine lui donne : tous les cœurs, toute la mémoire, toute la mémoire vidéo. Il n'y a rien à débloquer.");
    if i.disques.len() > 1 {
        explication.push_str("\n\nCette machine a plusieurs disques. L'installateur les propose tous et demande lequel prendre : il n'efface jamais avant que tu aies choisi.");
    }
    if !i.virtuelle.is_empty() {
        explication.push_str(&format!("\n\nCette machine est virtuelle ({}) : c'est l'hôte qui décide de ce qu'elle voit. Pour lui en donner plus, éteins-la et augmente la mémoire, les processeurs et la mémoire vidéo dans les réglages de la machine.", i.virtuelle));
    }
    json!({"lignes": lignes, "explication": explication})
}

fn reglages_maj() -> Value {
    let quand = maj::derniere_verification();
    let resume = match maj::disponibles() {
        None => "Aucune vérification depuis le démarrage, ou pas de réseau.".to_string(),
        Some(0) => format!("Rien à installer. Dernière vérification : {quand} UTC."),
        Some(n) => format!("{n} paquet{} à installer. Vérifié le {quand} UTC.", if n > 1 { "s" } else { "" }),
    };
    let version = crate::commun::lire("/etc/os-release").lines().filter_map(|l| l.strip_prefix("PRETTY_NAME="))
        .last().map(|v| v.trim().trim_matches('"').to_string()).unwrap_or_else(|| "grenOS".into());
    json!({"resume": resume, "version": version})
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn le_pont_refuse_l_inconnu_et_dit_ce_qui_manque() {
        assert_eq!(appeler("os.system", &json!({})), Err("fonction inconnue".into()));
        assert!(appeler("reglages_ecran_revenir", &json!({})).is_err());
        assert_eq!(nombre(3.456, 1), "3,5");
        assert_eq!(nombre(45.0, 0), "45");
        assert!(vrai(Some(&json!(1))) && !vrai(Some(&json!(""))) && !vrai(Some(&json!(null))));
    }

    #[test]
    fn l_heure_sans_valeur() {
        assert_eq!(appeler("reglages_heure_regler", &json!({"geste": "heure", "valeur": "  "})).unwrap()["texte"], "Écris une date et une heure.");
    }
}
