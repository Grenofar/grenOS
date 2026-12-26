//! GrenPlace : les applications de grenOS, demandées à grenOS.
//!
//! Repris de `grenplace` (Python) le 18 novembre. Le magasin ne connaît
//! aucune application : il lit le catalogue (en ligne, sinon la copie gardée,
//! sinon celle de l'image — linux/outils, `pont::appeler("magasin_catalogue")`). Aucune application
//! ni aucun logo n'est stocké chez nous : la fiche dit d'où l'application
//! s'installe (Flathub ou Debian) et où est son logo.
//!
//! Ce qui change : « déjà installé ? » se demande UNE fois par source
//! (`flatpak list`, `dpkg-query`), et non une fois par fiche — 233 `flatpak
//! info` à l'ouverture, c'était 233 programmes lancés pour dessiner une liste.

use crate::installer::identifiant_sain;
use crate::pont;
use crate::systeme::{dire, sortie};
use serde_json::{json, Value};
use std::collections::HashSet;

fn flatpaks_installes() -> HashSet<String> {
    sortie("flatpak", &["list", "--app", "--columns=application"])
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

/// Les paquets Debian installés parmi ceux demandés, en un seul dpkg-query.
fn paquets_installes(noms: &[&str]) -> HashSet<String> {
    if noms.is_empty() {
        return HashSet::new();
    }
    let mut arguments = vec!["-W", "-f=${Package} ${Status}\n"];
    arguments.extend(noms.iter().copied());
    paquets_de(&sortie("dpkg-query", &arguments))
}

pub(crate) fn paquets_de(texte: &str) -> HashSet<String> {
    texte
        .lines()
        .filter_map(|l| {
            let (nom, etat) = l.split_once(' ')?;
            etat.starts_with("install ok").then(|| nom.split(':').next().unwrap_or(nom).to_string())
        })
        .collect()
}

#[tauri::command]
pub async fn grenplace_catalogue() -> Result<Value, String> {
    let mut v = pont::appeler("magasin_catalogue", json!({}))?;
    let origine = v["origine"].as_str().unwrap_or("?").to_string();
    let applications = v["applications"].as_array_mut().ok_or("catalogue illisible")?;
    let flatpaks = flatpaks_installes();
    let apt: Vec<String> = applications
        .iter()
        .filter(|a| a["source"] == "apt")
        .filter_map(|a| a["identifiant"].as_str().map(String::from))
        .filter(|i| identifiant_sain(i))
        .collect();
    let paquets = paquets_installes(&apt.iter().map(String::as_str).collect::<Vec<_>>());
    for a in applications.iter_mut() {
        let id = a["identifiant"].as_str().unwrap_or("").to_string();
        let la = if a["source"] == "flatpak" { flatpaks.contains(&id) } else { paquets.contains(&id) };
        a["installe"] = json!(la);
        // D'où il vient VRAIMENT (26 décembre) : la fiche disait « paquet
        // Debian » même pour ceux qui sortent du dépôt de leur éditeur.
        a["editeur_direct"] = json!(a["source"] == "apt" && depot_editeur(&id));
    }
    dire(&format!("grenplace ouvert, {} applications ({origine})", applications.len()));
    Ok(v)
}

/// Lesquelles des applications INSTALLÉES ont une mise à jour (magasin.py :
/// une question par source, puis on croise).
#[tauri::command]
pub async fn grenplace_retards(applications: Vec<Value>) -> Result<Vec<String>, String> {
    let v = pont::appeler("magasin_retards", json!({ "applications": applications }))?;
    let retards: Vec<String> = v["retards"].as_array().map(|l| l.iter().filter_map(|s| s.as_str().map(String::from)).collect()).unwrap_or_default();
    dire(&format!("grenplace : {} application(s) a mettre a jour", retards.len()));
    Ok(retards)
}

#[tauri::command]
pub async fn grenplace_installe(source: String, identifiant: String) -> bool {
    crate::installer::installe(&source, &identifiant)
}

/// Un paquet qui vient du dépôt de son éditeur, pas de Debian (grenos-paquet).
fn depot_editeur(paquet: &str) -> bool {
    identifiant_sain(paquet) && ["list", "deb"].iter().any(|e| std::path::Path::new(&format!("/usr/share/grenos/depots/{paquet}.{e}")).exists())
}

// ---- La fiche complète (26 décembre) --------------------------------------------------

/// Du texte, jamais du HTML : la page n'affiche que des phrases.
pub(crate) fn sans_balises(html: &str) -> String {
    let (mut texte, mut balise, mut dedans) = (String::new(), String::new(), false);
    for c in html.chars() {
        match c {
            '<' => {
                dedans = true;
                balise.clear();
            }
            '>' if dedans => {
                dedans = false;
                match balise.trim().to_lowercase().as_str() {
                    "li" => texte.push_str("\n• "),
                    "/p" | "/ul" | "/ol" | "br" | "br/" | "br /" => texte.push('\n'),
                    _ => {}
                }
            }
            _ if dedans => balise.push(c),
            c if c.is_whitespace() => texte.push(' '),
            c => texte.push(c),
        }
    }
    // « &amp; » en dernier : « &amp;lt; » est le texte « &lt; ».
    let texte = [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#39;", "'"), ("&apos;", "'"), ("&nbsp;", " "), ("&amp;", "&")]
        .iter()
        .fold(texte, |t, (de, vers)| t.replace(de, vers));
    texte.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

/// Ce qu'une application Flatpak peut toucher, en phrases : (texte, large).
/// `large` : elle sort vraiment de son bac à sable. Ce qui est ordinaire
/// (s'afficher, la carte graphique) n'est pas dit : une liste de vingt lignes
/// ne se lit pas.
pub(crate) fn permissions_de(p: &Value) -> Vec<(String, bool)> {
    let liste = |c: &str| -> Vec<&str> { p[c].as_array().map(|l| l.iter().filter_map(Value::as_str).collect()).unwrap_or_default() };
    let mut v: Vec<(String, bool)> = Vec::new();
    let fichiers = liste("filesystems");
    let a = |nom: &str| fichiers.iter().find(|f| f.split(':').next() == Some(nom)).map(|f| if f.ends_with(":ro") { " (lecture seule)" } else { "" });
    if let Some(ro) = a("host") {
        v.push((format!("Tous tes fichiers{ro}"), true));
    } else if let Some(ro) = a("home") {
        v.push((format!("Tout ton dossier personnel{ro}"), true));
    } else {
        for (cle, nom) in [("xdg-documents", "Documents"), ("xdg-download", "Téléchargements"), ("xdg-pictures", "Images"), ("xdg-music", "Musique"), ("xdg-videos", "Vidéos"), ("xdg-desktop", "Bureau")] {
            if let Some(ro) = a(cle) {
                v.push((format!("Ton dossier {nom}{ro}"), false));
            }
        }
        if a("/media").or(a("/run/media")).or(a("/mnt")).is_some() {
            v.push(("Tes autres disques et clés USB".into(), false));
        }
    }
    let bus = p["session-bus"]["talk"].as_array().is_some_and(|l| l.iter().any(|x| x == "org.freedesktop.Flatpak"));
    if bus {
        v.push(("Lancer des programmes hors de son bac à sable".into(), true));
    }
    if liste("shared").contains(&"network") {
        v.push(("Internet et le réseau".into(), false));
    }
    if liste("sockets").contains(&"pulseaudio") {
        v.push(("Le son et le micro".into(), false));
    }
    if liste("devices").contains(&"all") {
        v.push(("Tes appareils branchés : manettes, caméra…".into(), false));
    }
    v
}

/// Les captures, servies par Flathub et par personne d'autre (la page refuse
/// de toute façon une autre adresse) : (petite, grande).
pub(crate) fn captures_de(v: &Value) -> Vec<(String, String)> {
    let vide = Vec::new();
    v.as_array()
        .unwrap_or(&vide)
        .iter()
        .filter_map(|c| {
            let mut t: Vec<(u32, &str)> = c["sizes"].as_array()?.iter()
                .filter(|s| s["scale"].as_str().unwrap_or("1x") == "1x")
                .filter_map(|s| Some((s["width"].as_str()?.parse().ok()?, s["src"].as_str()?)))
                .filter(|(_, s)| s.starts_with("https://dl.flathub.org/"))
                .collect();
            t.sort_unstable();
            // La plus large qui tient dans `max`, sinon la plus petite.
            let pour = |max: u32| t.iter().rev().find(|(l, _)| *l <= max).or(t.first()).map(|(_, s)| s.to_string());
            Some((pour(760)?, pour(1300)?))
        })
        .take(6)
        .collect()
}

fn flathub(chemin: &str) -> Value {
    let url = format!("https://flathub.org/api/v2/{chemin}");
    let t = sortie("curl", &["-fsSL", "--proto", "=https", "--max-time", "12", "--max-filesize", "4000000", "-A", "GrenPlace", &url]);
    serde_json::from_str(&t).unwrap_or(Value::Null)
}

fn fiche_flathub(id: &str) -> Value {
    let resume = format!("summary/{id}");
    let deuxieme = std::thread::spawn(move || flathub(&resume));
    let a = flathub(&format!("appstream/{id}?locale=fr"));
    let r = deuxieme.join().unwrap_or(Value::Null);
    if a.is_null() {
        return json!({ "souci": "Flathub ne répond pas : la fiche complète demande Internet." });
    }
    let taille = |c: &str| r[c].as_u64().map(crate::desinstaller::taille_lisible);
    let lien = a["urls"]["homepage"].as_str().filter(|u| u.starts_with("https://"));
    json!({
        "description": sans_balises(a["description"].as_str().unwrap_or("")),
        "captures": captures_de(&a["screenshots"]).iter().map(|(p, g)| json!({ "petite": p, "grande": g })).collect::<Vec<_>>(),
        "version": a["releases"][0]["version"],
        "licence_libre": a["is_free_license"],
        "verifie": a["metadata"]["flathub::verification::verified"] == true,
        "abandonnee": a["is_eol"] == true,
        "site": lien,
        "telecharger": taille("download_size"),
        "place": taille("installed_size"),
        "permissions": r["metadata"]["permissions"].is_object().then(|| permissions_de(&r["metadata"]["permissions"])
            .into_iter().map(|(t, l)| json!({ "texte": t, "large": l })).collect::<Vec<_>>()),
    })
}

/// `apt-cache show` : le premier paragraphe, et sa description en français si
/// Debian l'a traduite.
pub(crate) fn fiche_apt_de(texte: &str) -> Value {
    let premier = texte.split("\n\n").next().unwrap_or("");
    let champ = |c: &str| premier.lines().find_map(|l| l.strip_prefix(c).and_then(|r| r.strip_prefix(": "))).map(|v| v.trim().to_string());
    let mut description = String::new();
    let mut dedans = false;
    for l in premier.lines() {
        if l.starts_with("Description") && !l.starts_with("Description-md5") {
            dedans = true;
            continue;
        }
        match l.strip_prefix(' ') {
            Some(".") if dedans => description.push('\n'),
            Some(r) if dedans => {
                if !description.is_empty() && !description.ends_with('\n') {
                    description.push(' ');
                }
                description.push_str(r.trim());
            }
            _ => dedans = false,
        }
    }
    let octets = |c: &str, fois: u64| champ(c).and_then(|n| n.parse::<u64>().ok()).map(|n| crate::desinstaller::taille_lisible(n * fois));
    json!({
        "description": description.trim(),
        "captures": [],
        "version": champ("Version"),
        "site": champ("Homepage").filter(|u| u.starts_with("https://")),
        "telecharger": octets("Size", 1),
        "place": octets("Installed-Size", 1024),
    })
}

#[tauri::command]
pub async fn grenplace_details(source: String, identifiant: String) -> Result<Value, String> {
    if !identifiant_sain(&identifiant) {
        return Err("Cette fiche est illisible.".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        if source == "flatpak" { fiche_flathub(&identifiant) } else { fiche_apt_de(&sortie("apt-cache", &["show", "--no-all-versions", &identifiant])) }
    })
    .await
    .map_err(|e| e.to_string())
}

/// Parmi les entrées du menu d'un paquet, celle qui l'ouvre : celle qui porte
/// son nom, sinon la première qui se montre.
fn entree_du_paquet(paquet: &str) -> Option<String> {
    let mut noms: Vec<String> = sortie("dpkg", &["-L", paquet])
        .lines()
        .filter_map(|l| l.strip_prefix("/usr/share/applications/")?.strip_suffix(".desktop").map(String::from))
        .filter(|n| !crate::systeme::lire(&format!("/usr/share/applications/{n}.desktop")).lines().any(|l| l.trim() == "NoDisplay=true"))
        .collect();
    noms.sort_by_key(|n| (n != paquet, n.clone()));
    noms.into_iter().next()
}

#[tauri::command]
pub async fn grenplace_ouvrir(source: String, identifiant: String) -> Result<(), String> {
    if !crate::installer::installe(&source, &identifiant) {
        return Err("Elle n'est plus installée.".into());
    }
    if source == "flatpak" {
        return crate::systeme::detacher("flatpak", &["run", &identifiant]);
    }
    let entree = entree_du_paquet(&identifiant).ok_or("Ouvre-la depuis le menu Démarrer, ou au terminal si elle n'a pas de fenêtre.")?;
    crate::systeme::detacher("gtk-launch", &[&entree])
}

/// Réglages › Applications, sur elle : c'est là qu'on désinstalle, avec ce qui
/// part et ce qui reste. Un seul endroit qui retire, avec ses protections.
#[tauri::command]
pub async fn grenplace_gerer(source: String, identifiant: String) -> Result<(), String> {
    if !identifiant_sain(&identifiant) {
        return Err("Cette fiche est illisible.".into());
    }
    let entree = if source == "flatpak" { Some(identifiant) } else { entree_du_paquet(&identifiant) };
    let page = entree.map(|e| format!("applications:{e}.desktop")).unwrap_or_else(|| "applications".into());
    crate::systeme::detacher("grenos-parametres", &[&page])
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn le_html_devient_du_texte() {
        assert_eq!(sans_balises("<p>GIMP est\n   libre.</p><ul><li>Un</li><li>Deux &amp; trois</li></ul>"), "GIMP est libre.\n• Un\n• Deux & trois");
        assert_eq!(sans_balises("<script>x</script>&lt;b&gt; é"), "x<b> é");
        assert_eq!(sans_balises("a < b"), "a");
        assert_eq!(sans_balises(""), "");
    }

    #[test]
    fn les_permissions() {
        let v = |j: Value| permissions_de(&j).into_iter().map(|(t, l)| format!("{t}{}", if l { " !" } else { "" })).collect::<Vec<_>>();
        assert_eq!(v(json!({"shared": ["ipc", "network"], "sockets": ["pulseaudio", "wayland"], "devices": ["dri"], "filesystems": ["xdg-run/pipewire-0:ro", "xdg-pictures:ro"]})),
                   ["Ton dossier Images (lecture seule)", "Internet et le réseau", "Le son et le micro"]);
        assert_eq!(v(json!({"filesystems": ["host", "xdg-music"], "session-bus": {"talk": ["org.freedesktop.Flatpak"]}})),
                   ["Tous tes fichiers !", "Lancer des programmes hors de son bac à sable !"]);
        assert_eq!(v(json!({"filesystems": ["home:ro"], "devices": ["all"]})), ["Tout ton dossier personnel (lecture seule) !", "Tes appareils branchés : manettes, caméra…"]);
        assert!(v(json!({})).is_empty() && v(Value::Null).is_empty());
    }

    #[test]
    fn les_captures() {
        let t = |l: &str, s: &str| json!({"width": l, "scale": "1x", "src": s});
        let f = "https://dl.flathub.org/a";
        let v = json!([
            {"sizes": [t("1920", &format!("{f}/1920")), t("624", &format!("{f}/624")), t("1248", &format!("{f}/1248")), t("752", &format!("{f}/752"))]},
            {"sizes": [t("800", "https://ailleurs.example/x")]},
            {"sizes": [t("900", &format!("{f}/900"))]},
            {},
        ]);
        assert_eq!(captures_de(&v), [(format!("{f}/752"), format!("{f}/1248")), (format!("{f}/900"), format!("{f}/900"))]);
        assert!(captures_de(&Value::Null).is_empty());
    }

    #[test]
    fn la_fiche_debian() {
        let v = fiche_apt_de("Package: vlc\nVersion: 3.0.21-1\nInstalled-Size: 1000\nSize: 2500000\nHomepage: https://www.videolan.org/vlc/\nDescription-fr: lecteur\n VLC lit tout,\n ou presque.\n .\n Deux.\nDescription-md5: abc\nTag: x\n suite\n\nPackage: vlc\nVersion: 1\n");
        assert_eq!(v["description"], "VLC lit tout, ou presque.\nDeux.");
        assert_eq!((v["version"].as_str(), v["telecharger"].as_str(), v["place"].as_str()), (Some("3.0.21-1"), Some("2,5 Mo"), Some("1,0 Mo")));
        assert!(fiche_apt_de("")["version"].is_null());
    }

    #[test]
    fn dpkg_lu() {
        let p = paquets_de("gimp install ok installed\nvlc deinstall ok config-files\nlibc6:amd64 install ok installed\n");
        assert!(p.contains("gimp") && p.contains("libc6") && !p.contains("vlc"));
    }
}
