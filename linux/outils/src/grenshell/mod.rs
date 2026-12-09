//! grenshell — GrenShell, le petit langage du terminal grenOS (28 novembre ;
//! en Rust le 9 décembre, porté ligne pour ligne).
//!
//! Grenofar : « créer une nouvelle langue, comme PowerShell version grenOS,
//! des commandes soit en français soit en anglais, il y a les deux » — puis
//! « ne remplace pas les commandes shell de base, c'est juste un petit bash
//! supplémentaire et accessible à tout le monde, ne remplace rien ».
//!
//! Un programme À PART : on l'ouvre, on le quitte, et bash, ~/.bashrc, ls…
//! restent ce qu'ils étaient. Une commande Linux y marche telle quelle ; un
//! `!` devant la force. Chaque commande a un nom français et un nom anglais,
//! accents et majuscules ne comptent pas. La complétion, comme VS Code : une
//! petite liste sous la ligne (↑ ↓, Tab, clic, Échap, Ctrl+Espace).

pub mod completion;
pub mod difflib;
pub mod saisie;

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use unicode_normalization::UnicodeNormalization;

pub const VERSION: &str = "1";
pub const SITE: &str = "grenos.vercel.app/grenshell";

pub const BLEU: &str = "96;165;250";
pub const VIOLET: &str = "167;139;250";
pub const GRIS: &str = "148;161;186";
pub const VERT: &str = "43;196;138";
pub const ROUGE: &str = "239;77;94";
pub const BLANC: &str = "238;242;250";
pub const JAUNE: &str = "250;204;21";

static FR: AtomicBool = AtomicBool::new(false);
static COULEUR: OnceLock<bool> = OnceLock::new();
static QUITTER: AtomicBool = AtomicBool::new(false);
static PRECEDENT: Mutex<Option<PathBuf>> = Mutex::new(None);
pub static HISTORIQUE: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn maison() -> PathBuf {
    crate::commun::maison()
}

pub fn config() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| maison().join(".config")).join("grenos")
}

fn etat_dir() -> PathBuf {
    std::env::var_os("XDG_STATE_HOME").map(PathBuf::from).unwrap_or_else(|| maison().join(".local/state")).join("grenshell")
}

/// La même règle que gren et grenget : le réglage de grenOS, puis $LANG.
pub fn initialiser() {
    let fr = match crate::commun::lire(config().join("langue")).trim() {
        "fr" => true,
        "en" => false,
        _ => std::env::var("LANG").unwrap_or_default().starts_with("fr"),
    };
    FR.store(fr, Ordering::Relaxed);
    let _ = COULEUR.set(crate::gren::couleur_permise());
}

pub fn fr() -> bool {
    FR.load(Ordering::Relaxed)
}

pub fn regler_langue(fr: bool) {
    FR.store(fr, Ordering::Relaxed);
}

pub fn couleur() -> bool {
    *COULEUR.get_or_init(crate::gren::couleur_permise)
}

pub fn t(en: &str, fr_: &str) -> String {
    if fr() { fr_.into() } else { en.into() }
}

pub fn c(rvb: &str, texte: &str) -> String {
    if couleur() { format!("\x1b[38;2;{rvb}m{texte}\x1b[0m") } else { texte.into() }
}

pub fn g(rvb: &str, texte: &str) -> String {
    if couleur() { format!("\x1b[1;38;2;{rvb}m{texte}\x1b[0m") } else { texte.into() }
}

/// La suite proposée, en gris estompé (et en italique pour un modèle).
pub fn pale(texte: &str, penche: bool) -> String {
    if couleur() { format!("\x1b[2;{}38;2;{GRIS}m{texte}\x1b[0m", if penche { "3;" } else { "" }) } else { texte.into() }
}

pub fn cmd(texte: &str) -> String {
    c(BLEU, texte)
}

pub fn gris(texte: &str) -> String {
    c(GRIS, texte)
}

pub fn ok(message: &str) {
    println!("{}{message}", c(VERT, "✓ "));
    let _ = std::io::stdout().flush();
}

pub fn erreur(message: &str) {
    let _ = std::io::stdout().flush();
    eprintln!("{}{message}", c(ROUGE, "✗ "));
}

pub fn conseil(message: &str) {
    println!("  {}{message}", if couleur() { c(GRIS, "") } else { String::new() });
    let _ = std::io::stdout().flush();
}

pub fn entete(texte: &str) {
    println!("{}{}", c(VIOLET, "● "), g(BLANC, texte));
}

/// Les séquences de couleur et de titre, retirées.
pub fn sans_ansi(texte: &str) -> String {
    let mut sortie = String::new();
    let c: Vec<char> = texte.chars().collect();
    let mut i = 0;
    while i < c.len() {
        if c[i] == '\x1b' && i + 1 < c.len() && c[i + 1] == '[' {
            let mut j = i + 2;
            while j < c.len() && (c[j].is_ascii_digit() || c[j] == ';' || c[j] == '?') {
                j += 1;
            }
            if j < c.len() && c[j].is_ascii_alphabetic() {
                i = j + 1;
                continue;
            }
        }
        if c[i] == '\x1b' && i + 1 < c.len() && c[i + 1] == ']' {
            if let Some(f) = c[i..].iter().position(|&x| x == '\x07') {
                i += f + 1;
                continue;
            }
        }
        sortie.push(c[i]);
        i += 1;
    }
    sortie
}

fn largeur_char(ch: char) -> usize {
    use unicode_width::UnicodeWidthChar;
    if (ch as u32) < 32 || ch as u32 == 127 {
        return 0;
    }
    ch.width().unwrap_or(0)
}

/// La place que prend un texte à l'écran (sans les couleurs).
pub fn largeur(texte: &str) -> usize {
    sans_ansi(texte).chars().map(largeur_char).sum()
}

/// La longueur d'une séquence ANSI qui commence à `i`, s'il y en a une.
fn ansi_en(c: &[char], i: usize) -> Option<usize> {
    if c.get(i) != Some(&'\x1b') {
        return None;
    }
    match c.get(i + 1) {
        Some('[') => {
            let mut j = i + 2;
            while j < c.len() && (c[j].is_ascii_digit() || c[j] == ';' || c[j] == '?') {
                j += 1;
            }
            (j < c.len() && c[j].is_ascii_alphabetic()).then_some(j + 1 - i)
        }
        Some(']') => c[i..].iter().position(|&x| x == '\x07').map(|f| f + 1),
        _ => None,
    }
}

/// Couper un texte coloré pour qu'il tienne sur `place` colonnes.
pub fn tronquer(texte: &str, place: usize) -> String {
    if largeur(texte) <= place {
        return texte.into();
    }
    let c: Vec<char> = texte.chars().collect();
    let (mut sortie, mut n, mut i) = (String::new(), 0, 0);
    while i < c.len() {
        if let Some(l) = ansi_en(&c, i) {
            sortie.extend(&c[i..i + l]);
            i += l;
            continue;
        }
        let w = largeur_char(c[i]);
        if n + w + 1 > place {
            break;
        }
        sortie.push(c[i]);
        n += w;
        i += 1;
    }
    format!("{sortie}{}…", if couleur() { "\x1b[0m" } else { "" })
}

/// Comme str.isprintable de Python : ni contrôle, ni séparateur (sauf
/// l'espace), ni caractère de format.
pub fn imprimable(ch: char) -> bool {
    if ch == ' ' {
        return true;
    }
    !(ch.is_control() || ch.is_whitespace() || matches!(ch as u32, 0xAD | 0x600..=0x605 | 0x61C | 0x6DD | 0x70F | 0x180E | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x2064 | 0x2066..=0x206F | 0xFEFF | 0xFFF9..=0xFFFB | 0xE000..=0xF8FF))
}

/// Un nom affichable : un caractère de contrôle ne pilote pas le terminal.
pub fn propre(nom: &str) -> String {
    nom.chars().map(|ch| if imprimable(ch) { ch } else { '?' }).collect()
}

/// Sans accents ni majuscules : « Téléchargements » = « telechargements ».
pub fn normal(texte: &str) -> String {
    use unicode_normalization::char::is_combining_mark;
    let plie: String = texte.chars().flat_map(|c| if c == 'ß' { "ss".chars().collect::<Vec<_>>() } else { c.to_lowercase().collect() }).collect();
    plie.nfd().filter(|c| !is_combining_mark(*c)).collect()
}

pub fn pluriel(n: usize, en1: &str, enn: &str, fr1: &str, frn: &str) -> String {
    if fr() { format!("{n} {}", if n < 2 { fr1 } else { frn }) } else { format!("{n} {}", if n == 1 { en1 } else { enn }) }
}

pub fn taille(octets: u64) -> String {
    let unites = [("B", "o"), ("KB", "Ko"), ("MB", "Mo"), ("GB", "Go"), ("TB", "To")];
    let (mut x, mut i) = (octets as f64, 0);
    while x >= 1024.0 && i < unites.len() - 1 {
        x /= 1024.0;
        i += 1;
    }
    if i == 0 {
        return format!("{} {}", x as u64, t(unites[0].0, unites[0].1));
    }
    let mut texte = format!("{x:.1}");
    if fr() {
        texte = texte.replace('.', ",");
    }
    format!("{texte} {}", t(unites[i].0, unites[i].1))
}

pub fn date(secondes: i64) -> String {
    // SAFETY: localtime_r n'écrit que dans `tm`.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&secondes, &mut tm);
        tm
    };
    if fr() {
        format!("{:02}/{:02}/{:04} {:02}:{:02}", tm.tm_mday, tm.tm_mon + 1, tm.tm_year + 1900, tm.tm_hour, tm.tm_min)
    } else {
        format!("{:04}-{:02}-{:02} {:02}:{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min)
    }
}

pub fn graphique() -> bool {
    std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty()) || std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
}

pub fn stdin_tty() -> bool {
    // SAFETY: isatty ne fait que lire.
    unsafe { libc::isatty(0) == 1 }
}

pub fn colonnes(defaut: usize) -> usize {
    if let Some(c) = std::env::var("COLUMNS").ok().and_then(|c| c.parse::<usize>().ok()).filter(|c| *c > 0) {
        return c;
    }
    // SAFETY: ioctl remplit `w`, une structure à nous.
    unsafe {
        let mut w: libc::winsize = std::mem::zeroed();
        if libc::ioctl(1, libc::TIOCGWINSZ, &mut w) == 0 && w.ws_col > 0 {
            return w.ws_col as usize;
        }
    }
    defaut
}

/// shutil.which : le programme, trouvé dans le PATH.
pub fn which(nom: &str) -> Option<PathBuf> {
    if nom.contains('/') {
        let p = PathBuf::from(nom);
        return executable(&p).then_some(p);
    }
    std::env::var("PATH").unwrap_or_default().split(':').filter(|d| !d.is_empty()).map(|d| Path::new(d).join(nom)).find(|p| executable(p))
}

pub fn executable(p: &Path) -> bool {
    let Ok(c) = std::ffi::CString::new(p.as_os_str().as_encoded_bytes()) else { return false };
    // SAFETY: access ne fait que lire.
    p.is_file() && unsafe { libc::access(c.as_ptr(), libc::X_OK) } == 0
}

// ---- Les types de `creer` -----------------------------------------------------

const MODELE_HTML: &str = "<!DOCTYPE html>\n<html lang=\"{lang}\">\n<head>\n  <meta charset=\"utf-8\">\n  <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n  <title>{titre}</title>\n</head>\n<body>\n\n</body>\n</html>\n";

#[derive(Clone, Debug, PartialEq)]
pub struct Type {
    pub fr: String,
    pub en: String,
    /// None : un dossier.
    pub ext: Option<String>,
    pub nom_en: String,
    pub nom_fr: String,
    pub modele: &'static str,
    pub alias: &'static [&'static str],
    pub executable: bool,
}

impl Type {
    pub fn noms(&self) -> Vec<String> {
        let mut v = vec![self.fr.clone(), self.en.clone()];
        v.extend(self.alias.iter().map(|s| s.to_string()));
        v
    }
}

fn ty(fr: &str, en: &str, ext: Option<&str>, nom_en: &str, nom_fr: &str, modele: &'static str, alias: &'static [&'static str], executable: bool) -> Type {
    Type { fr: fr.into(), en: en.into(), ext: ext.map(String::from), nom_en: nom_en.into(), nom_fr: nom_fr.into(), modele, alias, executable }
}

/// Le type donne l'extension : `creer python bonjour` fait bonjour.py.
pub fn types() -> Vec<Type> {
    vec![
        ty("fichier", "file", Some(""), "file", "fichier", "", &[], false),
        ty("dossier", "folder", None, "folder", "dossier", "", &["repertoire", "directory", "dir"], false),
        ty("texte", "text", Some(".txt"), "text", "texte", "", &["txt"], false),
        ty("python", "python", Some(".py"), "Python", "Python", "", &["py"], false),
        ty("html", "html", Some(".html"), "HTML page", "page HTML", MODELE_HTML, &["page", "web", "htm"], false),
        ty("css", "css", Some(".css"), "CSS", "CSS", "", &[], false),
        ty("javascript", "javascript", Some(".js"), "JavaScript", "JavaScript", "", &["js"], false),
        ty("typescript", "typescript", Some(".ts"), "TypeScript", "TypeScript", "", &["ts"], false),
        ty("json", "json", Some(".json"), "JSON", "JSON", "{\n}\n", &[], false),
        ty("markdown", "markdown", Some(".md"), "Markdown", "Markdown", "# {titre}\n", &["md"], false),
        ty("bash", "bash", Some(".sh"), "bash script", "script bash", "#!/usr/bin/env bash\n\n", &["script", "sh", "shell"], true),
        ty("c", "c", Some(".c"), "C", "C", "", &[], false),
        ty("cpp", "cpp", Some(".cpp"), "C++", "C++", "", &["c++"], false),
        ty("rust", "rust", Some(".rs"), "Rust", "Rust", "", &["rs"], false),
        ty("java", "java", Some(".java"), "Java", "Java", "", &[], false),
        ty("php", "php", Some(".php"), "PHP", "PHP", "<?php\n\n", &[], false),
        ty("sql", "sql", Some(".sql"), "SQL", "SQL", "", &[], false),
        ty("go", "go", Some(".go"), "Go", "Go", "", &[], false),
        ty("lua", "lua", Some(".lua"), "Lua", "Lua", "", &[], false),
        ty("csv", "csv", Some(".csv"), "CSV table", "tableau CSV", "", &[], false),
        ty("yaml", "yaml", Some(".yaml"), "YAML", "YAML", "", &["yml"], false),
        ty("xml", "xml", Some(".xml"), "XML", "XML", "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n", &[], false),
    ]
}

pub fn trouver_type(mot: &str) -> Option<Type> {
    let n = normal(mot);
    if let Some(t) = types().into_iter().find(|t| t.noms().contains(&n)) {
        return Some(t);
    }
    // `creer .toml config` : n'importe quelle extension, si on met le point.
    let reste = n.strip_prefix('.')?;
    ((1..=10).contains(&reste.chars().count()) && reste.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()))
        .then(|| Type { fr: n.clone(), en: n.clone(), ext: Some(n.clone()), nom_en: format!("{n} file"), nom_fr: format!("fichier {n}"), modele: "", alias: &[], executable: false })
}

/// Les noms à proposer : ceux de la langue choisie, puis (tous) les autres.
pub fn noms_des_types(tous: bool) -> Vec<String> {
    let premiers: Vec<String> = types().iter().map(|t| if fr() { t.fr.clone() } else { t.en.clone() }).collect();
    if !tous {
        return premiers;
    }
    let mut v = premiers.clone();
    for t in types() {
        for n in t.noms() {
            if !premiers.contains(&n) {
                v.push(n);
            }
        }
    }
    v
}

const CODE: [&str; 60] = [
    ".py", ".js", ".mjs", ".cjs", ".jsx", ".ts", ".tsx", ".html", ".htm", ".css", ".scss", ".sass",
    ".json", ".sh", ".bash", ".zsh", ".c", ".h", ".cpp", ".hpp", ".cc", ".rs", ".java", ".kt",
    ".php", ".sql", ".go", ".lua", ".rb", ".pl", ".swift", ".cs", ".xml", ".yaml", ".yml",
    ".toml", ".ini", ".cfg", ".conf", ".md", ".vue", ".svelte", ".dart", ".r", ".ps1", ".bat",
    ".gd", ".glsl", ".vert", ".frag", ".asm", ".s", ".make", ".cmake", ".gradle", ".ipynb", "", "", "", "",
];

fn genres(ext: &str) -> Option<(&'static str, &'static str)> {
    Some(match ext {
        ".png" | ".jpg" | ".jpeg" | ".gif" | ".webp" | ".bmp" => ("image", "image"),
        ".svg" => ("SVG image", "image SVG"),
        ".mp3" | ".flac" | ".m4a" => ("music", "musique"),
        ".ogg" | ".wav" => ("sound", "son"),
        ".mp4" | ".mkv" | ".webm" | ".avi" | ".mov" => ("video", "vidéo"),
        ".pdf" => ("PDF document", "document PDF"),
        ".odt" => ("text document", "document texte"),
        ".docx" => ("Word document", "document Word"),
        ".ods" => ("spreadsheet", "classeur"),
        ".xlsx" => ("Excel spreadsheet", "classeur Excel"),
        ".odp" | ".pptx" => ("presentation", "présentation"),
        ".zip" | ".tar" | ".gz" | ".xz" | ".7z" | ".rar" => ("archive", "archive"),
        ".deb" => ("Debian package", "paquet Debian"),
        ".iso" => ("disk image", "image disque"),
        ".exe" => ("Windows program", "programme Windows"),
        ".appimage" => ("AppImage", "AppImage"),
        _ => return None,
    })
}

/// os.path.splitext : l'extension, point compris (« .tar.gz » → « .gz » ;
/// « .bashrc » n'en a pas).
pub fn extension(chemin: &str) -> String {
    let nom = chemin.rsplit('/').next().unwrap_or(chemin);
    let sans_points = nom.trim_start_matches('.');
    match sans_points.rfind('.') {
        Some(i) => sans_points[i..].to_string(),
        None => String::new(),
    }
}

pub fn racine_sans_ext(nom: &str) -> String {
    let e = extension(nom);
    nom[..nom.len() - e.len()].to_string()
}

pub fn est_code(chemin: &Path) -> bool {
    let ext = extension(&chemin.to_string_lossy()).to_lowercase();
    if !ext.is_empty() {
        return CODE.contains(&ext.as_str());
    }
    std::fs::File::open(chemin).ok().is_some_and(|mut f| {
        let mut deux = [0u8; 2];
        use std::io::Read;
        f.read_exact(&mut deux).is_ok() && &deux == b"#!"
    })
}

pub fn est_binaire(chemin: &Path) -> bool {
    std::fs::File::open(chemin).ok().is_some_and(|mut f| {
        let mut b = vec![0u8; 4096];
        use std::io::Read;
        let n = f.read(&mut b).unwrap_or(0);
        b[..n].contains(&0)
    })
}

pub fn genre_de(chemin: &Path) -> String {
    if chemin.is_symlink() {
        return t("link", "lien");
    }
    if chemin.is_dir() {
        return t("folder", "dossier");
    }
    let ext = extension(&chemin.to_string_lossy()).to_lowercase();
    if !ext.is_empty() {
        if let Some(ty) = types().into_iter().find(|ty| ty.ext.as_deref() == Some(ext.as_str())) {
            return if ext == ".txt" { t("text file", "fichier texte") } else { t(&ty.nom_en, &ty.nom_fr) };
        }
        if let Some((en, fr_)) = genres(&ext) {
            return t(en, fr_);
        }
    }
    if executable(chemin) {
        return t("program", "programme");
    }
    if ext.is_empty() { t("file", "fichier") } else { t(&format!("{ext} file"), &format!("fichier {ext}")) }
}

// ---- Les chemins -----------------------------------------------------------------

pub fn ici() -> PathBuf {
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"))
}

pub fn expanduser(texte: &str) -> String {
    if texte == "~" {
        return maison().to_string_lossy().into_owned();
    }
    match texte.strip_prefix("~/") {
        Some(r) => format!("{}/{r}", maison().display()),
        None => texte.to_string(),
    }
}

/// os.path.normpath.
pub fn normpath(p: &str) -> String {
    let absolu = p.starts_with('/');
    let mut morceaux: Vec<&str> = Vec::new();
    for m in p.split('/') {
        match m {
            "" | "." => {}
            ".." if morceaux.last().is_some_and(|x| *x != "..") => {
                morceaux.pop();
            }
            ".." if absolu => {}
            x => morceaux.push(x),
        }
    }
    let corps = morceaux.join("/");
    if absolu { format!("/{corps}") } else if corps.is_empty() { ".".into() } else { corps }
}

fn existe(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok()
}

fn lister(d: &Path) -> std::io::Result<Vec<String>> {
    Ok(std::fs::read_dir(d)?.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
}

/// Le chemin que désigne `texte`, en pardonnant majuscules et accents. None
/// s'il n'y a rien, ou si deux noms se ressemblent trop pour choisir.
pub fn resoudre(texte: &str, base: Option<&Path>) -> Option<PathBuf> {
    let base = base.map(Path::to_path_buf).unwrap_or_else(ici);
    let texte = expanduser(texte);
    let exact = if texte.starts_with('/') { PathBuf::from(&texte) } else { base.join(&texte) };
    if existe(&exact) {
        return Some(PathBuf::from(normpath(&exact.to_string_lossy())));
    }
    let mut chemin = if texte.starts_with('/') { PathBuf::from("/") } else { base };
    for morceau in texte.split('/') {
        if morceau.is_empty() || morceau == "." {
            continue;
        }
        if morceau == ".." {
            chemin = chemin.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("/"));
            continue;
        }
        let essai = chemin.join(morceau);
        if existe(&essai) {
            chemin = essai;
            continue;
        }
        let noms = lister(&chemin).ok()?;
        let pareils: Vec<&String> = noms.iter().filter(|n| normal(n) == normal(morceau)).collect();
        if pareils.len() != 1 {
            return None;
        }
        chemin = chemin.join(pareils[0]);
    }
    Some(chemin)
}

/// Les noms d'ici qui ressemblent à `nom` (pour « tu voulais dire »).
pub fn proches(nom: &str, dossiers_seulement: bool) -> Vec<String> {
    let Ok(mut noms) = lister(Path::new(".")) else { return Vec::new() };
    if dossiers_seulement {
        noms.retain(|n| Path::new(n).is_dir());
    }
    let mut par_normal: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let mut cles: Vec<String> = Vec::new();
    for n in &noms {
        let k = normal(n);
        if !par_normal.contains_key(&k) {
            cles.push(k.clone());
        }
        par_normal.insert(k, n.clone());
    }
    let trouves = difflib::proches(&normal(nom), &cles, 3, 0.6);
    let pris: Vec<String> = trouves.iter().filter_map(|t| par_normal.get(t).cloned()).collect();
    let mut debut: Vec<String> = noms.iter().filter(|n| normal(n).starts_with(&normal(nom)) && !par_normal.get(&normal(n)).is_some_and(|x| pris.contains(x))).cloned().collect();
    debut.sort_by_key(|n| normal(n));
    let mut res = pris;
    res.extend(debut.into_iter().take(3 - res.len().min(3)));
    res
}

/// Deux noms sans guillemets, même avec des espaces : on coupe là où la
/// partie gauche existe vraiment.
pub fn couper(args: &[String]) -> (String, String) {
    for i in (1..args.len()).rev() {
        let gauche = args[..i].join(" ");
        if resoudre(&gauche, None).is_some() {
            return (gauche, args[i..].join(" "));
        }
    }
    (args[0].clone(), args[1..].join(" "))
}

pub fn ici_court() -> String {
    let ou = ici().to_string_lossy().into_owned();
    let m = maison().to_string_lossy().into_owned();
    if ou == m {
        "~".into()
    } else if let Some(r) = ou.strip_prefix(&format!("{m}/")) {
        format!("~/{r}")
    } else {
        ou
    }
}

fn absolu(p: &str) -> PathBuf {
    let x = if p.starts_with('/') { PathBuf::from(p) } else { ici().join(p) };
    PathBuf::from(normpath(&x.to_string_lossy()))
}

// ---- La Corbeille ----------------------------------------------------------------

/// urllib.parse.quote : tout sauf les lettres, chiffres, « _.-~ » et « / ».
fn citer_url(s: &str) -> String {
    s.bytes().map(|o| if o.is_ascii_alphanumeric() || b"_.-~/".contains(&o) { (o as char).to_string() } else { format!("%{o:02X}") }).collect()
}

fn maintenant_local() -> String {
    // SAFETY: time et localtime_r n'écrivent que dans nos variables.
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec)
    }
}

/// Mettre `chemin` à la Corbeille que montre Fichiers (freedesktop). Faux si
/// c'est impossible.
pub fn corbeille(chemin: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let donnees = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| maison().join(".local/share"));
    let poubelle = donnees.join("Trash");
    let (fichiers, infos) = (poubelle.join("files"), poubelle.join("info"));
    let meme_disque = std::fs::create_dir_all(&fichiers).and_then(|_| std::fs::create_dir_all(&infos)).is_ok()
        && std::fs::metadata(&fichiers).ok().zip(std::fs::symlink_metadata(chemin).ok()).is_some_and(|(a, b)| a.dev() == b.dev());
    if meme_disque {
        let nom = chemin.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let (racine, ext) = (racine_sans_ext(&nom), extension(&nom));
        let (mut cible, mut i) = (nom.clone(), 1);
        let fiche = loop {
            let fiche = infos.join(format!("{cible}.trashinfo"));
            if !existe(&fichiers.join(&cible)) {
                use std::os::unix::fs::OpenOptionsExt;
                if let Ok(f) = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&fiche) {
                    break (fiche, f);
                }
            }
            i += 1;
            cible = format!("{racine}.{i}{ext}");
        };
        let (chemin_fiche, mut f) = fiche;
        let _ = write!(f, "[Trash Info]\nPath={}\nDeletionDate={}\n", citer_url(&absolu(&chemin.to_string_lossy()).to_string_lossy()), maintenant_local());
        if std::fs::rename(chemin, fichiers.join(&cible)).is_ok() {
            return true;
        }
        let _ = std::fs::remove_file(chemin_fiche);
    }
    // Un autre disque (une clé USB…) : gio sait trouver sa corbeille.
    which("gio").is_some() && Command::new("gio").args(["trash", "--"]).arg(chemin).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// Oui seulement si quelqu'un a répondu oui. Sans clavier (un script), non.
pub fn confirmer(question: &str) -> bool {
    if !stdin_tty() {
        return false;
    }
    print!("{}{question}{}", c(JAUNE, "? "), gris(&t(" (y/N) ", " (o/N) ")));
    let _ = std::io::stdout().flush();
    let mut r = String::new();
    if std::io::stdin().lock().read_line(&mut r).unwrap_or(0) == 0 {
        println!();
        return false;
    }
    ["o", "oui", "y", "yes"].contains(&normal(r.trim()).as_str())
}

// ---- Lancer d'autres programmes ---------------------------------------------------

/// Lancer un programme du terminal et l'attendre. Ctrl+C l'arrête, lui, et
/// pas GrenShell.
pub fn attendre(commande: &[String], shell: bool) -> i32 {
    use std::os::unix::process::CommandExt;
    let mut c = if shell { let mut c = Command::new("bash"); c.arg("-c").arg(&commande[0]); c } else { let mut c = Command::new(&commande[0]); c.args(&commande[1..]); c };
    // SAFETY: entre fork et exec, signal() seulement (async-signal-safe).
    unsafe {
        c.pre_exec(|| {
            libc::signal(libc::SIGINT, libc::SIG_DFL);
            Ok(())
        });
    }
    // SAFETY: on ignore SIGINT le temps de l'attente, puis on le remet.
    let ancien = unsafe { libc::signal(libc::SIGINT, libc::SIG_IGN) };
    let r = c.status();
    unsafe { libc::signal(libc::SIGINT, ancien) };
    match r {
        Ok(s) => s.code().unwrap_or_else(|| 128 + std::os::unix::process::ExitStatusExt::signal(&s).unwrap_or(0)),
        Err(e) => {
            erreur(&e.to_string());
            126
        }
    }
}

/// Une application graphique : elle part de son côté, sans rien écrire ici.
pub fn lancer(commande: &[String]) -> bool {
    use std::os::unix::process::CommandExt;
    let mut c = Command::new(&commande[0]);
    c.args(&commande[1..]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // SAFETY: setsid entre fork et exec.
    unsafe {
        c.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    c.spawn().is_ok()
}

fn vscode() -> Option<Vec<String>> {
    for p in ["code", "codium", "code-oss"] {
        if let Some(c) = which(p) {
            return Some(vec![c.to_string_lossy().into_owned()]);
        }
    }
    if which("flatpak").is_some() {
        for a in ["com.visualstudio.code", "com.vscodium.codium"] {
            if Command::new("flatpak").args(["info", a]).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success()) {
                return Some(vec!["flatpak".into(), "run".into(), a.into()]);
            }
        }
    }
    None
}

fn editeur_texte() -> (Option<Vec<String>>, String) {
    for p in ["mousepad", "gnome-text-editor", "gedit", "xed", "kate", "pluma", "featherpad"] {
        if let Some(c) = which(p) {
            let nom = if p == "gnome-text-editor" { "Text Editor".to_string() } else { let mut s = p.to_string(); s[..1].make_ascii_uppercase(); s };
            return (Some(vec![c.to_string_lossy().into_owned()]), nom);
        }
    }
    (None, String::new())
}

fn editeur_terminal() -> Option<Vec<String>> {
    if let Some(choix) = std::env::var("VISUAL").ok().filter(|v| !v.is_empty()).or_else(|| std::env::var("EDITOR").ok().filter(|v| !v.is_empty())) {
        return shlex::split(&choix);
    }
    ["nano", "vim", "vi"].iter().find(|p| which(p).is_some()).map(|p| vec![p.to_string()])
}

// ---- Les commandes ------------------------------------------------------------------

pub type Spec = (&'static str, &'static str, &'static str, bool);

pub struct Commande {
    pub groupe: &'static str,
    pub fr: &'static str,
    pub en: &'static str,
    /// (genre, étiquette en, étiquette fr, facultatif)
    pub args: &'static [Spec],
    pub fonction: fn(&[String]) -> i32,
    pub texte_en: &'static str,
    pub texte_fr: &'static str,
    pub exemples: &'static [(&'static str, &'static str)],
    pub alias: &'static [&'static str],
    pub repete: bool,
    pub mots_en: &'static [&'static str],
    pub mots_fr: &'static [&'static str],
}

impl Commande {
    pub fn nom(&self) -> &'static str {
        if fr() { self.fr } else { self.en }
    }

    pub fn syntaxe(&self, actif: Option<usize>, colore: bool) -> String {
        let mut morceaux = vec![if colore { cmd(self.nom()) } else { self.nom().to_string() }];
        for (i, (_, en, fr_, facultatif)) in self.args.iter().enumerate() {
            let e = t(en, fr_);
            let mut texte = if *facultatif { format!("[{e}]") } else { format!("<{e}>") };
            if colore {
                texte = if Some(i) == actif { g(BLANC, &texte) } else { gris(&texte) };
            }
            morceaux.push(texte);
        }
        morceaux.join(" ")
    }

    pub fn detail(&self) -> i32 {
        entete(&format!("{} · {}", self.fr, self.en));
        println!("  {}", cmd(&self.syntaxe(None, false)));
        println!("  {}", t(self.texte_en, self.texte_fr));
        if !self.exemples.is_empty() {
            println!();
            println!("{}", gris(&t("  For example", "  Par exemple")));
            for (en, fr_) in self.exemples {
                println!("    {}", cmd(&t(en, fr_)));
            }
        }
        if self.fr == "creer" {
            println!();
            println!("{}{}", gris(&t("  Types: ", "  Types : ")), noms_des_types(false).join(", "));
        }
        let autre = if fr() { self.en } else { self.fr };
        println!("{}", gris(&t(&format!("  Also works in French: {autre}"), &format!("  Marche aussi en anglais : {autre}"))));
        0
    }

    pub fn mots(&self) -> &'static [&'static str] {
        if fr() { self.mots_fr } else { self.mots_en }
    }
}

pub const GROUPES: [(&str, &str, &str); 3] = [("aller", "Getting around", "Se déplacer"), ("fichiers", "Files", "Les fichiers"), ("terminal", "The terminal", "Le terminal")];
const DOSSIER_F: &[Spec] = &[("dossier", "folder", "dossier", true)];
const NOM: &[Spec] = &[("element", "name", "nom", false)];

macro_rules! commande {
    ($g:expr, $fr:expr, $en:expr, $args:expr, $f:expr, $te:expr, $tf:expr, $ex:expr, $al:expr, $rep:expr, $me:expr, $mf:expr) => {
        Commande { groupe: $g, fr: $fr, en: $en, args: $args, fonction: $f, texte_en: $te, texte_fr: $tf, exemples: $ex, alias: $al, repete: $rep, mots_en: $me, mots_fr: $mf }
    };
}

pub static COMMANDES: [Commande; 19] = [
    commande!("aller", "aller", "go", DOSSIER_F, aller, "go into a folder — .. goes up, nothing: your home folder", "aller dans un dossier — .. remonte, rien : ton dossier personnel",
              &[("go Documents", "aller Documents"), ("go ..", "aller .."), ("go", "aller")], &["cd"], false, &[], &[]),
    commande!("aller", "retour", "back", &[], retour, "go back to the previous folder", "revenir au dossier d'avant", &[], &[], false, &[], &[]),
    commande!("aller", "ici", "where", &[], ici_cmd, "say which folder you're in", "dire dans quel dossier tu es", &[], &["pwd"], false, &[], &[]),
    commande!("aller", "citer", "list", DOSSIER_F, citer, "list everything in the folder (all: hidden ones too)", "citer tout ce que contient le dossier (tout : même les cachés)",
              &[("list", "citer"), ("list Pictures", "citer Images"), ("list all", "citer tout")], &[], false, &["all"], &["tout"]),
    commande!("fichiers", "creer", "create", &[("type", "type", "type", false), ("nouveau", "name", "nom", false)], creer, "create a file or a folder here — the type gives the extension", "créer un fichier ou un dossier ici — le type donne l'extension",
              &[("create python hello", "creer python bonjour"), ("create folder Projects", "creer dossier Projets"), ("create html site", "creer html site"), ("create text shopping list", "creer texte liste de courses")], &[], false, &[], &[]),
    commande!("fichiers", "ouvrir", "open", NOM, ouvrir, "open with the usual app — or open an app by its name", "ouvrir avec l'application habituelle — ou ouvrir une application par son nom",
              &[("open photo.jpg", "ouvrir photo.jpg"), ("open Documents", "ouvrir Documents"), ("open firefox", "ouvrir firefox")], &[], false, &[], &[]),
    commande!("fichiers", "modifier", "edit", NOM, modifier, "edit: code in VS Code, text in the text editor", "modifier : le code dans VS Code, le texte dans l'éditeur de texte",
              &[("edit hello.py", "modifier bonjour.py"), ("edit notes.txt", "modifier notes.txt")], &[], false, &[], &[]),
    commande!("fichiers", "lire", "read", NOM, lire, "show a file's text, right here", "afficher le texte d'un fichier, ici même", &[("read notes.txt", "lire notes.txt")], &[], false, &[], &[]),
    commande!("fichiers", "renommer", "rename", &[("element", "name", "nom", false), ("nouveau", "new name", "nouveau nom", false)], renommer, "change the name", "changer le nom",
              &[("rename draft.txt letter.txt", "renommer brouillon.txt lettre.txt")], &[], false, &[], &[]),
    commande!("fichiers", "copier", "copy", &[("element", "name", "nom", false), ("destination", "folder", "dossier", false)], copier, "copy into a folder, or under another name", "copier dans un dossier, ou sous un autre nom",
              &[("copy photo.jpg ~/Pictures", "copier photo.jpg ~/Images"), ("copy notes.txt notes-old.txt", "copier notes.txt notes-ancien.txt")], &[], false, &[], &[]),
    commande!("fichiers", "deplacer", "move", &[("element", "name", "nom", false), ("destination", "folder", "dossier", false)], deplacer, "move into another folder", "déplacer dans un autre dossier",
              &[("move photo.jpg ~/Pictures", "deplacer photo.jpg ~/Images")], &[], false, &[], &[]),
    commande!("fichiers", "supprimer", "delete", NOM, supprimer, "move to the Trash — only what's in this folder", "mettre à la Corbeille — seulement ce qui est dans ce dossier",
              &[("delete draft.txt", "supprimer brouillon.txt")], &["remove"], true, &[], &[]),
    commande!("fichiers", "chercher", "search", &[("mot", "word", "mot", false)], chercher, "find a file by its name, here and below", "trouver un fichier par son nom, ici et plus bas",
              &[("search holiday", "chercher vacances")], &[], false, &[], &[]),
    commande!("fichiers", "infos", "details", NOM, infos, "size, date and type of a file or a folder", "taille, date et type d'un fichier ou d'un dossier",
              &[("details photo.jpg", "infos photo.jpg")], &["info"], false, &[], &[]),
    commande!("terminal", "aide", "help", &[("commande", "command", "commande", true)], aide, "every command, or the details of one", "toutes les commandes, ou le détail d'une seule",
              &[("help create", "aide creer")], &["?"], false, &[], &[]),
    commande!("terminal", "effacer", "clear", &[], effacer, "clear the screen", "vider l'écran", &[], &["cls"], false, &[], &[]),
    commande!("terminal", "historique", "history", &[], historique, "the commands typed so far", "les commandes déjà tapées", &[], &[], false, &[], &[]),
    commande!("terminal", "langue", "language", &[("langue", "fr|en", "fr|en", true)], langue, "messages in French or in English", "les messages en français ou en anglais",
              &[("language fr", "langue en")], &[], false, &[], &[]),
    commande!("terminal", "quitter", "exit", &[], quitter, "close GrenShell", "fermer GrenShell", &[], &["quit"], false, &[], &[]),
];

pub fn trouver(mot: &str) -> Option<&'static Commande> {
    let n = normal(mot);
    COMMANDES.iter().find(|k| normal(k.fr) == n || normal(k.en) == n || k.alias.iter().any(|a| normal(a) == n))
}

pub fn par_nom(nom_fr: &str) -> &'static Commande {
    COMMANDES.iter().find(|k| k.fr == nom_fr).expect("commande connue")
}

pub fn nom_de(nom_fr: &str) -> &'static str {
    par_nom(nom_fr).nom()
}

/// Ceux de la langue choisie d'abord, puis ceux de l'autre.
pub fn noms_de_commandes() -> Vec<String> {
    let mut v: Vec<String> = COMMANDES.iter().map(|k| k.nom().to_string()).collect();
    v.extend(COMMANDES.iter().map(|k| if fr() { k.en } else { k.fr }.to_string()));
    v
}

fn manque(nom_fr: &str) -> i32 {
    let k = par_nom(nom_fr);
    erreur(&format!("{} {}{}", t("Something is missing.", "Il manque quelque chose."), t("It's written: ", "Ça s'écrit : "), cmd(&k.syntaxe(None, false))));
    if let Some((en, fr_)) = k.exemples.first() {
        conseil(&format!("{}{}", t("For example: ", "Par exemple : "), cmd(&t(en, fr_))));
    }
    2
}

fn changer_de_dossier(cible: &Path) -> bool {
    if std::env::set_current_dir(cible).is_err() {
        erreur(&t("You're not allowed into this folder.", "Tu n'as pas le droit d'entrer dans ce dossier."));
        return false;
    }
    std::env::set_var("PWD", ici());
    true
}

fn aller(args: &[String]) -> i32 {
    let ancien = ici();
    let cible = if args.is_empty() {
        maison()
    } else if args == ["-"] {
        return retour(&[]);
    } else {
        let nom = args.join(" ");
        let Some(cible) = resoudre(&nom, None) else {
            erreur(&t(&format!("No folder called “{}” here.", propre(&nom)), &format!("Aucun dossier « {} » ici.", propre(&nom))));
            let semblables = proches(&nom, true);
            if semblables.is_empty() {
                conseil(&format!("{}{}", cmd(nom_de("citer")), t(" shows what's here.", " montre ce qu'il y a ici.")));
            } else {
                conseil(&format!("{}{} ?", t("Did you mean ", "Tu voulais dire "), semblables.iter().map(|s| cmd(&format!("{} {}", nom_de("aller"), propre(s)))).collect::<Vec<_>>().join(" · ")));
            }
            return 1;
        };
        if !cible.is_dir() {
            erreur(&t(&format!("“{}” is a file, not a folder.", propre(&nom)), &format!("« {} » est un fichier, pas un dossier.", propre(&nom))));
            conseil(&format!("{}{}", t("To open it: ", "Pour l'ouvrir : "), cmd(&format!("{} {}", nom_de("ouvrir"), propre(&nom)))));
            return 1;
        }
        cible
    };
    if !changer_de_dossier(&cible) {
        return 1;
    }
    *PRECEDENT.lock().unwrap_or_else(|e| e.into_inner()) = Some(ancien);
    if !stdin_tty() {
        println!("{}", ici_court());
    }
    0
}

fn retour(_: &[String]) -> i32 {
    let avant = PRECEDENT.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let Some(avant) = avant.filter(|a| a.is_dir()) else {
        erreur(&t("No previous folder yet.", "Pas encore de dossier d'avant."));
        return 1;
    };
    let ancien = ici();
    if !changer_de_dossier(&avant) {
        return 1;
    }
    *PRECEDENT.lock().unwrap_or_else(|e| e.into_inner()) = Some(ancien);
    println!("{}{}", gris(&t("Back in ", "De retour dans ")), g(BLEU, &ici_court()));
    0
}

fn ici_cmd(_: &[String]) -> i32 {
    println!("{}", ici().display());
    0
}

fn citer(args: &[String]) -> i32 {
    let mut tout = false;
    let mut reste = Vec::new();
    for a in args {
        if ["tout", "all", "-a", "--tout", "--all"].contains(&normal(a).as_str()) {
            tout = true;
        } else {
            reste.push(a.clone());
        }
    }
    let mut dossier = PathBuf::from(".");
    if !reste.is_empty() {
        let nom = reste.join(" ");
        match resoudre(&nom, None).filter(|d| d.is_dir()) {
            Some(d) => dossier = d,
            None => {
                erreur(&t(&format!("No folder called “{}” here.", propre(&nom)), &format!("Aucun dossier « {} » ici.", propre(&nom))));
                return 1;
            }
        }
    }
    let Ok(mut noms) = lister(&dossier) else {
        erreur(&t("You're not allowed to read this folder.", "Tu n'as pas le droit de lire ce dossier."));
        return 1;
    };
    let caches = noms.iter().filter(|n| n.starts_with('.')).count();
    if !tout {
        noms.retain(|n| !n.starts_with('.'));
    }
    noms.sort_by_key(|n| normal(n));
    let (dossiers, fichiers): (Vec<String>, Vec<String>) = noms.iter().cloned().partition(|n| dossier.join(n).is_dir());
    if noms.is_empty() {
        println!("{}", gris(&t("This folder is empty.", "Ce dossier est vide.")));
        if caches > 0 && !tout {
            conseil(&format!("{}{}", gris(&format!("{} — ", pluriel(caches, "hidden item", "hidden items", "élément caché", "éléments cachés"))), cmd(&format!("{} {}", nom_de("citer"), t("all", "tout")))));
        } else {
            conseil(&format!("{}{}", t("To add something: ", "Pour y ajouter quelque chose : "), cmd(&par_nom("creer").syntaxe(None, false))));
        }
        return 0;
    }
    let place = (noms.iter().map(|n| largeur(&propre(n))).max().unwrap_or(0) + 3).min(46);
    for n in &dossiers {
        let dedans = match lister(&dossier.join(n)) {
            Ok(l) => pluriel(l.len(), "item", "items", "élément", "éléments"),
            Err(_) => t("locked", "verrouillé"),
        };
        let affiche = format!("{}/", propre(n));
        println!("  {}{}{}", g(BLEU, &affiche), " ".repeat(place.saturating_sub(largeur(&affiche)).max(1)), gris(&dedans));
    }
    for n in &fichiers {
        let chemin = dossier.join(n);
        let detail = match std::fs::metadata(&chemin) {
            Ok(m) => {
                use std::os::unix::fs::MetadataExt;
                format!("{:>9}   {}", taille(m.len()), date(m.mtime()))
            }
            Err(_) => t("broken link", "lien cassé"),
        };
        let teinte = if est_code(&chemin) { VIOLET } else if executable(&chemin) { VERT } else { BLANC };
        println!("  {}{}{}", c(teinte, &propre(n)), " ".repeat(place.saturating_sub(largeur(&propre(n))).max(1)), gris(&detail));
    }
    let mut bilan = format!("{} · {}", pluriel(dossiers.len(), "folder", "folders", "dossier", "dossiers"), pluriel(fichiers.len(), "file", "files", "fichier", "fichiers"));
    if caches > 0 && !tout {
        bilan += &format!(" · {} ({} {})", pluriel(caches, "hidden", "hidden", "caché", "cachés"), nom_de("citer"), t("all", "tout"));
    }
    println!("{}", gris(&format!("  {bilan}")));
    0
}

fn creer(args: &[String]) -> i32 {
    if args.is_empty() {
        return manque("creer");
    }
    let (ty, mut nom) = if args.len() == 1 {
        let seul = &args[0];
        if !extension(seul).is_empty() {
            (types().remove(0), seul.clone())
        } else if trouver_type(seul).is_some() {
            erreur(&format!("{} {}{}", t("The name is missing.", "Il manque le nom."), t("It's written: ", "Ça s'écrit : "), cmd(&format!("{} {seul} <{}>", nom_de("creer"), t("name", "nom")))));
            return 2;
        } else {
            erreur(&t("The type is missing: a file, a folder, Python code…?", "Il manque le type : un fichier, un dossier, du code Python… ?"));
            conseil(&format!("{}{}{}{}", t("It's written: ", "Ça s'écrit : "), cmd(&format!("{} <type> {}", nom_de("creer"), propre(seul))),
                             gris(&t("  — for example ", "  — par exemple ")), cmd(&format!("{} {} {}", nom_de("creer"), t("folder", "dossier"), propre(seul)))));
            conseil(&format!("{}{}", t("Types: ", "Types : "), gris(&noms_des_types(false).join(", "))));
            return 2;
        }
    } else {
        let nom = args[1..].join(" ");
        match trouver_type(&args[0]) {
            Some(ty) => (ty, nom),
            None => {
                erreur(&t(&format!("“{}” isn't a type I know.", propre(&args[0])), &format!("« {} » n'est pas un type que je connais.", propre(&args[0]))));
                if let Some(s) = difflib::proches(&normal(&args[0]), &noms_des_types(true), 1, 0.6).first() {
                    conseil(&format!("{}{} ?", t("Did you mean ", "Tu voulais dire "), cmd(&format!("{} {s} {}", nom_de("creer"), propre(&nom)))));
                }
                conseil(&format!("{}{}", t("Types: ", "Types : "), gris(&noms_des_types(false).join(", "))));
                conseil(&format!("{}{}", t("Or any extension, with its dot: ", "Ou n'importe quelle extension, avec son point : "), cmd(&format!("{} .toml config", nom_de("creer")))));
                return 2;
            }
        }
    };
    if nom.contains('/') || ["", ".", ".."].contains(&nom.trim()) {
        erreur(&t("A name can't contain “/”: create makes things here, in this folder.", "Un nom ne peut pas contenir « / » : creer fabrique ici, dans ce dossier."));
        conseil(&format!("{}{}", t("Go to the right folder first: ", "Va d'abord dans le bon dossier : "), cmd(&format!("{} <{}>", nom_de("aller"), t("folder", "dossier")))));
        return 2;
    }
    let Some(ext) = &ty.ext else {
        if existe(Path::new(&nom)) {
            erreur(&t(&format!("“{}” already exists here.", propre(&nom)), &format!("« {} » existe déjà ici.", propre(&nom))));
            return 1;
        }
        if let Err(e) = std::fs::create_dir(&nom) {
            erreur(&format!("{}{}", t("The folder couldn't be created: ", "Le dossier n'a pas pu être créé : "), strerror(&e)));
            return 1;
        }
        ok(&t(&format!("Folder “{}” created.", propre(&nom)), &format!("Dossier « {} » créé.", propre(&nom))));
        conseil(&format!("{}{}", t("To go in: ", "Pour y entrer : "), cmd(&format!("{} {}", nom_de("aller"), propre(&nom)))));
        return 0;
    };
    if !ext.is_empty() && !nom.to_lowercase().ends_with(ext.as_str()) {
        nom.push_str(ext);
    }
    if existe(Path::new(&nom)) {
        erreur(&t(&format!("“{}” already exists here.", propre(&nom)), &format!("« {} » existe déjà ici.", propre(&nom))));
        conseil(&format!("{}{}", t("To change it: ", "Pour le changer : "), cmd(&format!("{} {}", nom_de("modifier"), propre(&nom)))));
        return 1;
    }
    let contenu = ty.modele.replace("{titre}", &racine_sans_ext(&nom)).replace("{lang}", if fr() { "fr" } else { "en" });
    let ecrit = std::fs::OpenOptions::new().write(true).create_new(true).open(&nom).and_then(|mut f| f.write_all(contenu.as_bytes()));
    if let Err(e) = ecrit {
        erreur(&format!("{}{}", t("The file couldn't be created: ", "Le fichier n'a pas pu être créé : "), strerror(&e)));
        return 1;
    }
    if ty.executable {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&nom, std::fs::Permissions::from_mode(0o755));
    }
    let genre = if ty.fr != "fichier" || ty.ext.as_deref() != Some("") { t(&ty.nom_en, &ty.nom_fr) } else { genre_de(Path::new(&nom)) };
    ok(&t(&format!("“{}” created ({genre}).", propre(&nom)), &format!("« {} » créé ({genre}).", propre(&nom))));
    if est_code(Path::new(&nom)) {
        conseil(&format!("{}{}", t("To write it in VS Code: ", "Pour l'écrire dans VS Code : "), cmd(&format!("{} {}", nom_de("modifier"), propre(&nom)))));
    } else {
        conseil(&format!("{}{}", t("To write in it: ", "Pour écrire dedans : "), cmd(&format!("{} {}", nom_de("modifier"), propre(&nom)))));
    }
    0
}

/// Le texte d'une erreur système, sans le « (os error N) » de Rust.
pub fn strerror(e: &std::io::Error) -> String {
    let s = e.to_string();
    match s.find(" (os error") {
        Some(i) => s[..i].to_string(),
        None => s,
    }
}

fn introuvable(nom: &str) -> i32 {
    erreur(&t(&format!("Nothing called “{}” here.", propre(nom)), &format!("Rien ne s'appelle « {} » ici.", propre(nom))));
    let semblables = proches(nom, false);
    if semblables.is_empty() {
        conseil(&format!("{}{}", cmd(nom_de("citer")), t(" shows what's here.", " montre ce qu'il y a ici.")));
    } else {
        conseil(&format!("{}{} ?", t("Did you mean: ", "Tu voulais dire : "), semblables.iter().map(|s| cmd(&propre(s))).collect::<Vec<_>>().join(", ")));
    }
    1
}

fn nom_court(chemin: &Path) -> String {
    let s = chemin.to_string_lossy();
    let s = s.trim_end_matches('/');
    let base = s.rsplit('/').next().unwrap_or(s);
    if base.is_empty() { propre(&chemin.to_string_lossy()) } else { propre(base) }
}

fn ouvrir(args: &[String]) -> i32 {
    if args.is_empty() {
        return manque("ouvrir");
    }
    let nom = args.join(" ");
    if nom.starts_with("http://") || nom.starts_with("https://") || nom.starts_with("www.") {
        let adresse = if nom.contains("://") { nom.clone() } else { format!("https://{nom}") };
        if graphique() && lancer(&["xdg-open".into(), adresse.clone()]) {
            ok(&t(&format!("{adresse} is opening in the browser."), &format!("{adresse} s'ouvre dans le navigateur.")));
            return 0;
        }
        erreur(&t("No browser can open here.", "Aucun navigateur ne peut s'ouvrir ici."));
        return 1;
    }
    if let Some(chemin) = resoudre(&nom, None) {
        if !graphique() {
            erreur(&t("No graphical screen here: nothing can open in a window.", "Pas d'écran graphique ici : rien ne peut s'ouvrir en fenêtre."));
            if chemin.is_dir() {
                conseil(&cmd(&format!("{} {}", nom_de("aller"), propre(&nom))));
            } else {
                conseil(&format!("{}{}", t("To see the text: ", "Pour voir le texte : "), cmd(&format!("{} {}", nom_de("lire"), propre(&nom)))));
            }
            return 1;
        }
        if lancer(&["xdg-open".into(), chemin.to_string_lossy().into_owned()]) {
            let b = propre(&chemin.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
            ok(&t(&format!("“{b}” is opening."), &format!("« {b} » s'ouvre.")));
            return 0;
        }
        erreur(&t("No app knows how to open it.", "Aucune application ne sait l'ouvrir."));
        return 1;
    }
    // Pas un fichier d'ici : peut-être une application — gren la trouve.
    if which("gren").is_some() && graphique() {
        if let Ok(o) = Command::new("gren").arg("ouvrir").args(args).output() {
            if o.status.success() {
                println!("{}", String::from_utf8_lossy(&o.stdout).trim_end());
                return 0;
            }
        }
    }
    erreur(&t(&format!("“{}” is neither a file of this folder nor an app.", propre(&nom)), &format!("« {} » n'est ni un fichier de ce dossier, ni une application.", propre(&nom))));
    let semblables = proches(&nom, false);
    if !semblables.is_empty() {
        conseil(&format!("{}{} ?", t("Did you mean ", "Tu voulais dire "), semblables.iter().map(|s| cmd(&format!("{} {}", nom_de("ouvrir"), propre(s)))).collect::<Vec<_>>().join(" · ")));
    }
    1
}

fn avec(mut commande: Vec<String>, chemin: &Path) -> Vec<String> {
    commande.push(chemin.to_string_lossy().into_owned());
    commande
}

fn modifier(args: &[String]) -> i32 {
    if args.is_empty() {
        return manque("modifier");
    }
    let nom = args.join(" ");
    let chemin = match resoudre(&nom, None) {
        Some(c) => c,
        None => {
            let ext = extension(&nom);
            if !ext.is_empty() && !nom.contains('/') && confirmer(&t(&format!("“{}” doesn't exist yet. Create it?", propre(&nom)), &format!("« {} » n'existe pas encore. Le créer ?", propre(&nom)))) {
                if creer(std::slice::from_ref(&nom)) != 0 {
                    return 1;
                }
                absolu(&nom)
            } else {
                erreur(&t(&format!("“{}” doesn't exist here.", propre(&nom)), &format!("« {} » n'existe pas ici.", propre(&nom))));
                let semblables = proches(&nom, false);
                if !semblables.is_empty() {
                    conseil(&format!("{}{} ?", t("Did you mean ", "Tu voulais dire "), semblables.iter().map(|s| cmd(&format!("{} {}", nom_de("modifier"), propre(s)))).collect::<Vec<_>>().join(" · ")));
                }
                conseil(&format!("{}{}", t("To create it: ", "Pour le créer : "), cmd(&format!("{} <type> {}", nom_de("creer"), propre(&nom)))));
                return 1;
            }
        }
    };
    let court = nom_court(&chemin);
    if chemin.is_dir() {
        if let Some(code) = vscode().filter(|_| graphique()) {
            if lancer(&avec(code, &chemin)) {
                ok(&t(&format!("The folder “{court}” is opening in VS Code."), &format!("Le dossier « {court} » s'ouvre dans VS Code.")));
                return 0;
            }
        }
        erreur(&t(&format!("“{court}” is a folder."), &format!("« {court} » est un dossier.")));
        conseil(&format!("{}{}", t("To go in: ", "Pour y entrer : "), cmd(&format!("{} {}", nom_de("aller"), propre(&nom)))));
        return 1;
    }
    if est_binaire(&chemin) {
        erreur(&t(&format!("“{court}” isn't a text file: it can't be edited here."), &format!("« {court} » n'est pas un fichier texte : il ne se modifie pas ici.")));
        conseil(&format!("{}{}", t("To look at it: ", "Pour le voir : "), cmd(&format!("{} {}", nom_de("ouvrir"), propre(&nom)))));
        return 1;
    }
    if graphique() {
        let code_vs = vscode();
        let (texte, nom_editeur) = editeur_texte();
        let vs = |code: &Option<Vec<String>>| code.clone().is_some_and(|c| lancer(&avec(c, &chemin)));
        if est_code(&chemin) {
            if vs(&code_vs) {
                ok(&t(&format!("“{court}” is opening in VS Code."), &format!("« {court} » s'ouvre dans VS Code.")));
                return 0;
            }
            if vs(&texte) {
                ok(&t(&format!("“{court}” is opening in {nom_editeur}."), &format!("« {court} » s'ouvre dans {nom_editeur}.")));
                let installer = if which("grenget").is_some() { format!("{}{}", cmd(&t("grenget install vscode", "grenget installer vscode")), gris(&t(" installs it.", " l'installe."))) } else { String::new() };
                conseil(&format!("{}{installer}", gris(&t("VS Code isn't installed. ", "VS Code n'est pas installé. "))));
                return 0;
            }
        } else {
            if vs(&texte) {
                ok(&t(&format!("“{court}” is opening in {nom_editeur}."), &format!("« {court} » s'ouvre dans {nom_editeur}.")));
                return 0;
            }
            if vs(&code_vs) {
                ok(&t(&format!("“{court}” is opening in VS Code."), &format!("« {court} » s'ouvre dans VS Code.")));
                return 0;
            }
        }
    }
    if let Some(editeur) = editeur_terminal() {
        return attendre(&avec(editeur, &chemin), false);
    }
    erreur(&t("No editor found on this machine.", "Aucun éditeur trouvé sur cette machine."));
    1
}

const LIGNES_MAX: usize = 400;

fn lire(args: &[String]) -> i32 {
    if args.is_empty() {
        return manque("lire");
    }
    let nom = args.join(" ");
    let Some(chemin) = resoudre(&nom, None) else { return introuvable(&nom) };
    if chemin.is_dir() {
        erreur(&t(&format!("“{}” is a folder.", propre(&nom)), &format!("« {} » est un dossier.", propre(&nom))));
        conseil(&format!("{}{}", t("What's inside: ", "Ce qu'il contient : "), cmd(&format!("{} {}", nom_de("citer"), propre(&nom)))));
        return 1;
    }
    if est_binaire(&chemin) {
        erreur(&t(&format!("“{}” isn't a text file.", propre(&nom)), &format!("« {} » n'est pas un fichier texte.", propre(&nom))));
        conseil(&format!("{}{}", t("To look at it: ", "Pour le voir : "), cmd(&format!("{} {}", nom_de("ouvrir"), propre(&nom)))));
        return 1;
    }
    let texte = match std::fs::read(&chemin) {
        Ok(o) => String::from_utf8_lossy(&o).into_owned(),
        Err(e) => {
            erreur(&format!("{}{}", t("It can't be read: ", "Il ne se lit pas : "), strerror(&e)));
            return 1;
        }
    };
    let lignes: Vec<&str> = texte.lines().collect();
    if lignes.is_empty() {
        println!("{}", gris(&t("The file is empty.", "Le fichier est vide.")));
        return 0;
    }
    let marge = lignes.len().min(LIGNES_MAX).to_string().len();
    for (i, l) in lignes.iter().take(LIGNES_MAX).enumerate() {
        let visible: String = l.chars().map(|ch| if imprimable(ch) || ch == '\t' { ch } else { '?' }).collect();
        println!("{}  {visible}", gris(&format!("{:>marge$}", i + 1)));
    }
    if lignes.len() > LIGNES_MAX {
        let reste = lignes.len() - LIGNES_MAX;
        conseil(&format!("{}{}", gris(&t(&format!("… {reste} more lines. To see everything: "), &format!("… encore {reste} lignes. Pour tout voir : "))), cmd(&format!("{} {}", nom_de("modifier"), propre(&nom)))));
    }
    0
}

fn renommer(args: &[String]) -> i32 {
    if args.len() < 2 {
        return manque("renommer");
    }
    let (ancien, nouveau) = couper(args);
    if ancien.contains('/') {
        erreur(&t("rename works on what's in this folder.", "renommer agit sur ce qui est dans ce dossier."));
        return 2;
    }
    let Some(chemin) = resoudre(&ancien, None) else { return introuvable(&ancien) };
    if nouveau.contains('/') || ["", ".", ".."].contains(&nouveau.trim()) {
        erreur(&format!("{}{}", t("The new name can't contain “/”. To move it: ", "Le nouveau nom ne peut pas contenir « / ». Pour le déplacer : "), cmd(&par_nom("deplacer").syntaxe(None, false))));
        return 2;
    }
    let cible = chemin.parent().unwrap_or(Path::new("/")).join(&nouveau);
    if existe(&cible) && std::fs::canonicalize(&cible).ok() != std::fs::canonicalize(&chemin).ok() {
        erreur(&t(&format!("“{}” already exists here.", propre(&nouveau)), &format!("« {} » existe déjà ici.", propre(&nouveau))));
        return 1;
    }
    if let Err(e) = std::fs::rename(&chemin, &cible) {
        erreur(&format!("{}{}", t("It couldn't be renamed: ", "Le renommage a échoué : "), strerror(&e)));
        return 1;
    }
    let b = propre(&chemin.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    ok(&t(&format!("“{b}” is now called “{}”.", propre(&nouveau)), &format!("« {b} » s'appelle maintenant « {} ».", propre(&nouveau))));
    0
}

/// Les dates d'un fichier, recopiées (comme copy2).
fn garder_dates(de: &Path, vers: &Path) {
    use std::os::unix::fs::MetadataExt;
    let Ok(m) = std::fs::symlink_metadata(de) else { return };
    let Ok(c) = std::ffi::CString::new(vers.as_os_str().as_encoded_bytes()) else { return };
    let t = [libc::timespec { tv_sec: m.atime(), tv_nsec: m.atime_nsec() }, libc::timespec { tv_sec: m.mtime(), tv_nsec: m.mtime_nsec() }];
    // SAFETY: utimensat lit nos deux structures.
    unsafe { libc::utimensat(libc::AT_FDCWD, c.as_ptr(), t.as_ptr(), libc::AT_SYMLINK_NOFOLLOW) };
}

fn copier_un(de: &Path, vers: &Path) -> std::io::Result<()> {
    let m = std::fs::symlink_metadata(de)?;
    if m.file_type().is_symlink() {
        std::os::unix::fs::symlink(std::fs::read_link(de)?, vers)?;
    } else if m.is_dir() {
        std::fs::create_dir(vers)?;
        for e in std::fs::read_dir(de)?.flatten() {
            copier_un(&e.path(), &vers.join(e.file_name()))?;
        }
        std::fs::set_permissions(vers, m.permissions())?;
    } else {
        std::fs::copy(de, vers)?;
    }
    garder_dates(de, vers);
    Ok(())
}

fn copier_ou_deplacer(args: &[String], deplacer: bool) -> i32 {
    let nom_fr = if deplacer { "deplacer" } else { "copier" };
    if args.len() < 2 {
        return manque(nom_fr);
    }
    let (source, destination) = couper(args);
    let Some(chemin) = resoudre(&source, None) else { return introuvable(&source) };
    let vers = resoudre(&destination, None);
    let base = chemin.to_string_lossy().trim_end_matches('/').rsplit('/').next().unwrap_or("").to_string();
    let (cible, ou) = match vers {
        Some(v) if v.is_dir() => (v.join(&base), t(&format!("into “{}”", propre(&destination)), &format!("dans « {} »", propre(&destination)))),
        Some(_) => {
            erreur(&t(&format!("“{}” already exists: nothing is overwritten.", propre(&destination)), &format!("« {} » existe déjà : rien n'est écrasé.", propre(&destination))));
            return 1;
        }
        None => {
            let cible = absolu(&expanduser(&destination));
            if !cible.parent().is_some_and(Path::is_dir) {
                let d = destination.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
                erreur(&t(&format!("No folder “{}”.", propre(d)), &format!("Aucun dossier « {} ».", propre(d))));
                return 1;
            }
            (cible, t(&format!("as “{}”", propre(&destination)), &format!("sous le nom « {} »", propre(&destination))))
        }
    };
    if existe(&cible) {
        let p = propre(&cible.to_string_lossy());
        erreur(&t(&format!("“{p}” already exists: nothing is overwritten."), &format!("« {p} » existe déjà : rien n'est écrasé.")));
        return 1;
    }
    let reel = std::fs::canonicalize(&chemin).unwrap_or_else(|_| chemin.clone());
    let parent = cible.parent().and_then(|p| std::fs::canonicalize(p).ok()).unwrap_or_default();
    if chemin.is_dir() && format!("{}/", parent.display()).starts_with(&format!("{}/", reel.display())) {
        erreur(&t("A folder can't go inside itself.", "Un dossier ne peut pas aller dans lui-même."));
        return 1;
    }
    let r = if deplacer {
        std::fs::rename(&chemin, &cible).or_else(|_| copier_un(&chemin, &cible).and_then(|_| {
            if chemin.is_dir() && !chemin.is_symlink() { std::fs::remove_dir_all(&chemin) } else { std::fs::remove_file(&chemin) }
        }))
    } else {
        copier_un(&chemin, &cible)
    };
    if let Err(e) = r {
        erreur(&format!("{}{e}", t("It failed: ", "Ça n'a pas marché : ")));
        return 1;
    }
    let court = propre(&base);
    if deplacer {
        ok(&t(&format!("“{court}” moved {ou}."), &format!("« {court} » déplacé {ou}.")));
    } else {
        ok(&t(&format!("“{court}” copied {ou}."), &format!("« {court} » copié {ou}.")));
    }
    0
}

fn copier(args: &[String]) -> i32 {
    copier_ou_deplacer(args, false)
}

fn deplacer(args: &[String]) -> i32 {
    copier_ou_deplacer(args, true)
}

/// Seulement dans CE dossier, et à la Corbeille : une faute de frappe ne
/// doit rien coûter.
fn supprimer(args: &[String]) -> i32 {
    let mut oui = false;
    let mut noms: Vec<String> = Vec::new();
    for a in args {
        if ["--oui", "--yes", "-o", "-y"].contains(&a.as_str()) {
            oui = true;
        } else {
            noms.push(a.clone());
        }
    }
    if noms.is_empty() {
        return manque("supprimer");
    }
    if noms.len() > 1 && existe(Path::new(&noms.join(" "))) && !noms.iter().all(|n| existe(Path::new(n))) {
        noms = vec![noms.join(" ")];
    }
    let mut code = 0;
    for nom in noms {
        let nom = if nom == "/" { nom } else { nom.trim_end_matches('/').to_string() };
        if nom.contains('/') || ["", ".", "..", "~", "/"].contains(&nom.as_str()) {
            erreur(&t(&format!("“{}”: delete only works on what's in this folder.", propre(&nom)), &format!("« {} » : supprimer n'agit que sur ce qui est dans ce dossier.", propre(&nom))));
            conseil(&format!("{}{}{}{}", t("Go there first: ", "Va d'abord dans son dossier : "), cmd(&format!("{} <{}>", nom_de("aller"), t("folder", "dossier"))),
                             gris(&t(", then ", ", puis ")), cmd(&format!("{} <{}>", nom_de("supprimer"), t("name", "nom")))));
            code = 2;
            continue;
        }
        let p = Path::new(&nom);
        if !existe(p) {
            erreur(&t(&format!("Nothing called “{}” here.", propre(&nom)), &format!("Rien ne s'appelle « {} » ici.", propre(&nom))));
            let semblables = proches(&nom, false);
            if !semblables.is_empty() {
                conseil(&format!("{}{} ?", t("Did you mean ", "Tu voulais dire "), semblables.iter().map(|s| cmd(&format!("{} {}", nom_de("supprimer"), propre(s)))).collect::<Vec<_>>().join(" · ")));
            }
            code = 1;
            continue;
        }
        if p.is_dir() && !p.is_symlink() {
            let n = lister(p).map(|l| l.len()).unwrap_or(0);
            if n > 0 && !oui && !confirmer(&t(&format!("The folder “{}” holds {}. Move it to the Trash?", propre(&nom), pluriel(n, "item", "items", "", "")),
                                              &format!("Le dossier « {} » contient {}. Le mettre à la Corbeille ?", propre(&nom), pluriel(n, "", "", "élément", "éléments")))) {
                println!("{}{}", gris(&t("Nothing was deleted.", "Rien n'a été supprimé.")),
                         if stdin_tty() { String::new() } else { gris(&t(" (to confirm without a question: --yes)", " (pour confirmer sans question : --oui)")) });
                code = 1;
                continue;
            }
        }
        if corbeille(&absolu(&nom)) {
            ok(&t(&format!("“{}” is in the Trash.", propre(&nom)), &format!("« {} » est dans la Corbeille.", propre(&nom))));
            continue;
        }
        if !confirmer(&t(&format!("The Trash can't take “{}”. Delete it for good?", propre(&nom)), &format!("La Corbeille ne peut pas prendre « {} ». Le supprimer définitivement ?", propre(&nom)))) {
            erreur(&t(&format!("“{}” wasn't deleted (the Trash can't take it).", propre(&nom)), &format!("« {} » n'a pas été supprimé (la Corbeille ne peut pas le prendre).", propre(&nom))));
            code = 1;
            continue;
        }
        let r = if p.is_dir() && !p.is_symlink() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) };
        match r {
            Ok(()) => ok(&t(&format!("“{}” deleted for good.", propre(&nom)), &format!("« {} » supprimé définitivement.", propre(&nom)))),
            Err(e) => {
                erreur(&format!("{}{}", t("It couldn't be deleted: ", "La suppression a échoué : "), strerror(&e)));
                code = 1;
            }
        }
    }
    code
}

const TROUVES_MAX: usize = 100;

fn chercher(args: &[String]) -> i32 {
    if args.is_empty() {
        return manque("chercher");
    }
    let voulu = args.join(" ");
    let mot = normal(&voulu);
    let (mut trouves, mut vus, mut coupe): (Vec<(String, bool)>, usize, bool) = (Vec::new(), 0, false);
    // os.walk : un dossier, puis chacun de ses sous-dossiers, dans l'ordre.
    fn marcher(racine: &str, mot: &str, trouves: &mut Vec<(String, bool)>, vus: &mut usize, coupe: &mut bool) {
        if *coupe {
            return;
        }
        let Ok(entrees) = std::fs::read_dir(if racine.is_empty() { "." } else { racine }) else { return };
        let (mut dossiers, mut fichiers): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
        for e in entrees.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            let est_dossier = e.file_type().is_ok_and(|t| t.is_dir() || (t.is_symlink() && e.path().is_dir()));
            if est_dossier { dossiers.push(n) } else { fichiers.push(n) }
        }
        dossiers.retain(|d| !d.starts_with('.') && d != "node_modules" && d != "__pycache__");
        dossiers.sort_by_key(|n| normal(n));
        fichiers.sort_by_key(|n| normal(n));
        let rel = |n: &str| if racine.is_empty() { n.to_string() } else { format!("{racine}/{n}") };
        for (est_dossier, noms) in [(true, &dossiers), (false, &fichiers)] {
            for n in noms.iter() {
                *vus += 1;
                if normal(n).contains(mot) {
                    trouves.push((rel(n), est_dossier));
                }
            }
        }
        if trouves.len() >= TROUVES_MAX || *vus > 200000 {
            *coupe = true;
            return;
        }
        for d in &dossiers {
            // os.walk ne descend pas dans les liens vers des dossiers.
            let p = rel(d);
            if Path::new(&p).is_symlink() {
                continue;
            }
            marcher(&p, mot, trouves, vus, coupe);
            if *coupe {
                return;
            }
        }
    }
    marcher("", &mot, &mut trouves, &mut vus, &mut coupe);
    if trouves.is_empty() {
        println!("{}", gris(&t(&format!("No name contains “{}”, here or below.", propre(&voulu)), &format!("Aucun nom ne contient « {} », ici ni plus bas.", propre(&voulu)))));
        return 1;
    }
    for (chemin, est_dossier) in trouves.iter().take(TROUVES_MAX) {
        println!("  {}", if *est_dossier { g(BLEU, &format!("{}/", propre(chemin))) } else { propre(chemin) });
    }
    let mut bilan = pluriel(trouves.len().min(TROUVES_MAX), "result", "results", "résultat", "résultats");
    if coupe {
        bilan += &t(" — stopped there, be more precise", " — arrêté là, sois plus précis");
    }
    println!("{}", gris(&format!("  {bilan}")));
    0
}

fn infos(args: &[String]) -> i32 {
    use std::os::unix::fs::MetadataExt;
    if args.is_empty() {
        return manque("infos");
    }
    let nom = args.join(" ");
    let Some(chemin) = resoudre(&nom, None) else { return introuvable(&nom) };
    let Ok(st) = std::fs::symlink_metadata(&chemin) else { return introuvable(&nom) };
    entete(&nom_court(&chemin));
    let ligne = |e: &str, v: &str| println!("  {} {v}", gris(&format!("{e:<12}")));
    let ligne = |e: String, v: String| ligne(&crate::gren::ljust(&e, 12), &v);
    ligne(t("Type", "Type"), genre_de(&chemin));
    if st.file_type().is_symlink() {
        ligne(t("Points to", "Mène à"), propre(&std::fs::read_link(&chemin).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()));
    } else if st.is_dir() {
        let (mut total, mut compte, mut trop) = (0u64, 0usize, false);
        fn tour(d: &Path, total: &mut u64, compte: &mut usize, trop: &mut bool) {
            let Ok(entrees) = std::fs::read_dir(d) else { return };
            let mut dossiers = Vec::new();
            for e in entrees.flatten() {
                let p = e.path();
                let est_dossier = e.file_type().is_ok_and(|t| t.is_dir() || (t.is_symlink() && p.is_dir()));
                if est_dossier {
                    *compte += 1;
                    dossiers.push(p);
                } else {
                    *compte += 1;
                    *total += std::fs::symlink_metadata(&p).map(|m| m.len()).unwrap_or(0);
                }
            }
            if *compte > 50000 {
                *trop = true;
                return;
            }
            for d in dossiers.iter().filter(|d| !d.is_symlink()) {
                tour(d, total, compte, trop);
                if *trop {
                    return;
                }
            }
        }
        tour(&chemin, &mut total, &mut compte, &mut trop);
        let directs = lister(&chemin).map(|l| l.len()).unwrap_or(0);
        ligne(t("Contains", "Contient"), format!("{}{}", pluriel(directs, "item", "items", "élément", "éléments"), gris(&t(&format!(" ({compte} with the subfolders)"), &format!(" ({compte} avec les sous-dossiers)")))));
        ligne(t("Size", "Taille"), format!("{}{}", if trop { t("more than ", "plus de ") } else { String::new() }, taille(total)));
    } else {
        ligne(t("Size", "Taille"), taille(st.len()));
        if !est_binaire(&chemin) && st.len() < 20_000_000 {
            if let Ok(o) = std::fs::read(&chemin) {
                ligne(t("Lines", "Lignes"), o.iter().filter(|&&b| b == b'\n').count().to_string());
            }
        }
    }
    ligne(t("Modified", "Modifié le"), date(st.mtime()));
    let parent = absolu(&chemin.to_string_lossy()).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|| "/".into());
    ligne(t("Location", "Emplacement"), propre(&parent));
    0
}

fn effacer(_: &[String]) -> i32 {
    print!("\x1b[H\x1b[2J\x1b[3J");
    let _ = std::io::stdout().flush();
    0
}

fn historique(_: &[String]) -> i32 {
    let h = HISTORIQUE.lock().unwrap_or_else(|e| e.into_inner());
    let debut = h.len().saturating_sub(50);
    for (i, l) in h.iter().enumerate().skip(debut) {
        println!("{}  {l}", gris(&format!("{:>5}", i + 1)));
    }
    if h.is_empty() {
        println!("{}", gris(&t("Nothing typed yet.", "Rien de tapé pour l'instant.")));
    }
    0
}

fn langue(args: &[String]) -> i32 {
    let Some(a) = args.first() else {
        println!("{}", t("Language: English.", "Langue : français."));
        conseil(&format!("{}{}", cmd(&format!("{} {}", nom_de("langue"), if fr() { "en" } else { "fr" })), gris(&t(" switches it, for this window.", " la change, pour cette fenêtre."))));
        return 0;
    };
    let voulu = match normal(a).as_str() {
        "fr" | "francais" | "french" => true,
        "en" | "anglais" | "english" => false,
        _ => {
            erreur(&t("Two languages: fr or en.", "Deux langues : fr ou en."));
            return 2;
        }
    };
    regler_langue(voulu);
    ok(&t("Language: English, in this window. The French names keep working.", "Langue : français, dans cette fenêtre. Les noms anglais marchent toujours."));
    0
}

fn quitter(_: &[String]) -> i32 {
    QUITTER.store(true, Ordering::Relaxed);
    0
}

pub fn quitte() -> bool {
    QUITTER.load(Ordering::Relaxed)
}

pub fn aide(args: &[String]) -> i32 {
    if let Some(a) = args.first() {
        let Some(k) = trouver(a) else {
            erreur(&t(&format!("“{}” isn't a GrenShell command.", propre(a)), &format!("« {} » n'est pas une commande GrenShell.", propre(a))));
            conseil(&format!("{}{}", cmd(nom_de("aide")), t(" lists them all.", " les liste toutes.")));
            return 1;
        };
        return k.detail();
    }
    println!("{}{}", g(VIOLET, "GrenShell"), gris(&format!(" {VERSION} — {}", t("the little grenOS terminal language, in French or in English.", "le petit langage du terminal grenOS, en français ou en anglais."))));
    let col = colonnes(100);
    let place = COMMANDES.iter().map(|k| largeur(&k.syntaxe(None, false))).max().unwrap_or(0) + 2;
    for (groupe, titre_en, titre_fr) in GROUPES {
        println!();
        entete(&t(titre_en, titre_fr));
        for k in COMMANDES.iter().filter(|k| k.groupe == groupe) {
            let gauche = k.syntaxe(None, false);
            let autre = if fr() { k.en } else { k.fr };
            let texte = t(k.texte_en, k.texte_fr);
            if col >= place + 12 + 30 {
                println!("  {}{}{texte}", cmd(&crate::gren::ljust(&gauche, place)), gris(&crate::gren::ljust(autre, 12)));
            } else {
                println!("  {}{}", cmd(&gauche), gris(&format!("  {autre}")));
                println!("      {texte}");
            }
        }
    }
    println!();
    println!("{}{}", gris(&t("  Types for create: ", "  Types pour creer : ")), noms_des_types(false).join(", "));
    println!("{}{}", gris(&t("  — or any extension with its dot: ", "  — ou n'importe quelle extension, avec son point : ")), cmd(&format!("{} .toml config", nom_de("creer"))));
    println!();
    println!("{}{}{}{}{}{}{}{}", gris(&t("  French and English names both work: ", "  Les noms français et anglais marchent tous les deux : ")), cmd("creer"), gris(" = "), cmd("create"), gris(", "), cmd("citer"), gris(" = "), format!("{}{}", cmd("list"), gris(".")));
    println!("{}", gris(&t("  While you type, a list of suggestions opens: ↑↓ or a click to choose, Tab to accept, Esc to close.", "  Pendant la frappe, une liste de propositions s'ouvre : ↑↓ ou un clic pour choisir, Tab pour accepter, Échap pour fermer.")));
    println!("{}", gris(&t("  Nothing to complete: Tab shows how to write it. Ctrl+Space reopens the list.", "  Rien à compléter : Tab montre comment l'écrire. Ctrl+Espace rouvre la liste.")));
    println!("{}", gris(&t("  → accepts the grey suggestion · ↑ ↓ the history · Ctrl+C cancels the line.", "  → accepte la suite en gris · ↑ ↓ l'historique · Ctrl+C annule la ligne.")));
    println!("{}{}", gris(&t("  Linux commands work too (git, python3…); ! in front forces one: ", "  Les commandes Linux marchent aussi (git, python3…) ; un ! devant en force une : ")), cmd("!ls -la"));
    println!("{}{}{}", gris(&t("  The details of one command: ", "  Le détail d'une commande : ")), cmd(&format!("{} {}", nom_de("aide"), nom_de("creer"))), format!("{}{}", gris(&t(" · everything on ", " · tout sur ")), c(BLEU, SITE)));
    0
}

// ---- Exécuter une ligne ---------------------------------------------------------------

/// Un mot de la ligne : (début, texte, guillemet, ouvert). Indices en caractères.
pub type Jeton = (usize, String, Option<char>, bool);

/// Les mots de la ligne, et si elle finit par un blanc. Un guillemet n'ouvre
/// qu'en début de mot : l'apostrophe de « l'été.txt » reste une apostrophe.
pub fn jetons(ligne: &str) -> (Vec<Jeton>, bool) {
    let c: Vec<char> = ligne.chars().collect();
    let (mut res, mut i, n) = (Vec::new(), 0, c.len());
    while i < n {
        if c[i].is_whitespace() {
            i += 1;
            continue;
        }
        let (debut, mut mot, mut guillemet, mut ouvert) = (i, String::new(), None, false);
        while i < n && !c[i].is_whitespace() {
            let ch = c[i];
            if (ch == '"' || ch == '\'') && i == debut {
                guillemet = Some(ch);
                match c[i + 1..].iter().position(|&x| x == ch) {
                    None => {
                        mot.extend(&c[i + 1..]);
                        ouvert = true;
                        i = n;
                        break;
                    }
                    Some(f) => {
                        mot.extend(&c[i + 1..i + 1 + f]);
                        i += f + 2;
                        continue;
                    }
                }
            }
            if ch == '\\' && i + 1 < n {
                mot.push(c[i + 1]);
                i += 2;
                continue;
            }
            mot.push(ch);
            i += 1;
        }
        res.push((debut, mot, guillemet, ouvert));
    }
    let espace_fin = c.last().is_some_and(|x| x.is_whitespace()) && !res.last().is_some_and(|r| r.3);
    (res, espace_fin)
}

pub fn decouper(ligne: &str) -> Vec<String> {
    jetons(ligne).0.into_iter().map(|j| j.1).collect()
}

fn inconnue(mot: &str) {
    erreur(&t(&format!("“{}” isn't a GrenShell command, nor a program of this machine.", propre(mot)), &format!("« {} » n'est ni une commande GrenShell, ni un programme de cette machine.", propre(mot))));
    let mut par_normal: Vec<(String, String)> = Vec::new();
    for n in noms_de_commandes() {
        let k = normal(&n);
        match par_normal.iter_mut().find(|(x, _)| *x == k) {
            Some(e) => e.1 = n,
            None => par_normal.push((k, n)),
        }
    }
    let cles: Vec<String> = par_normal.iter().map(|(k, _)| k.clone()).collect();
    if let Some(s) = difflib::proches(&normal(mot), &cles, 1, 0.6).first() {
        let vrai = par_normal.iter().find(|(k, _)| k == s).map(|(_, n)| n.clone()).unwrap_or_default();
        conseil(&format!("{}{} ?", t("Did you mean ", "Tu voulais dire "), cmd(&vrai)));
    }
    conseil(&format!("{}{}{}", t("Type ", "Tape "), cmd(nom_de("aide")), t(" for every command.", " pour toutes les commandes.")));
}

pub fn executer(ligne: &str) -> i32 {
    let ligne = ligne.trim();
    if ligne.is_empty() || ligne.starts_with('#') {
        return 0;
    }
    if let Some(reste) = ligne.strip_prefix('!') {
        let reste = reste.trim();
        if reste.is_empty() {
            conseil(&format!("{}{}", t("! followed by a Linux command: ", "! suivi d'une commande Linux : "), cmd("!ls -la")));
            return 2;
        }
        return attendre(&[reste.to_string()], true);
    }
    let mots = decouper(ligne);
    let Some(premier) = mots.first() else { return 0 };
    if let Some(k) = trouver(premier) {
        return (k.fonction)(&mots[1..]);
    }
    // Une commande Linux : elle marche telle quelle, par bash.
    if which(premier).is_some() {
        return attendre(&[ligne.to_string()], true);
    }
    // Un dossier tapé seul : on y va.
    if mots.len() == 1 && resoudre(premier, None).is_some_and(|d| d.is_dir()) {
        return aller(&mots);
    }
    inconnue(premier);
    127
}

// ---- L'historique et le programme -----------------------------------------------------

pub fn charger_historique() {
    let texte = crate::commun::lire(etat_dir().join("historique"));
    let lignes: Vec<&str> = texte.lines().collect();
    let debut = lignes.len().saturating_sub(1000);
    HISTORIQUE.lock().unwrap_or_else(|e| e.into_inner()).extend(lignes[debut..].iter().filter(|l| !l.trim().is_empty()).map(|l| l.to_string()));
}

pub fn noter(ligne: &str) {
    let mut h = HISTORIQUE.lock().unwrap_or_else(|e| e.into_inner());
    if ligne.trim().is_empty() || ligne.starts_with(' ') || h.last().is_some_and(|d| d == ligne) {
        return;
    }
    h.push(ligne.to_string());
    let d = etat_dir();
    let _ = std::fs::create_dir_all(&d);
    if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(d.join("historique")) {
        let _ = writeln!(f, "{ligne}");
    }
}

pub fn invite(code: i32) -> String {
    print!("\x1b]0;{}\x07", propre(&format!("GrenShell — {}", ici_court())));
    format!("{} {} {} ", g(VIOLET, "GS"), g(BLEU, &propre(&ici_court())), c(if code != 0 { ROUGE } else { GRIS }, "›"))
}

pub fn accueil() {
    println!("{}{}{}", c(VIOLET, "● "), g(BLANC, "GrenShell"), gris(&format!(" {VERSION} — {}", t("the little grenOS terminal language, in French or in English.", "le petit langage du terminal grenOS, en français ou en anglais."))));
    println!("  {}{}{}{}{}{}", cmd(nom_de("aide")), gris(&t(" every command · ", " toutes les commandes · ")), cmd("Tab"), gris(&t(" completes · ", " complète · ")), cmd(nom_de("quitter")),
             gris(&t(" to leave — bash hasn't changed.", " pour sortir — bash n'a pas changé.")));
}

fn interactif() -> i32 {
    charger_historique();
    let mut s = saisie::Saisie::new();
    accueil();
    // Ctrl+C ne ferme pas GrenShell : il annule la ligne (le terminal est
    // en mode brut pendant la saisie) ou arrête le programme lancé.
    // SAFETY: ignorer SIGINT ne touche qu'à ce processus.
    unsafe { libc::signal(libc::SIGINT, libc::SIG_IGN) };
    let mut code = 0;
    loop {
        let h = HISTORIQUE.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let Some(ligne) = s.lire_ligne(&invite(code), &h) else { return 0 };
        noter(&ligne);
        code = executer(&ligne);
        if quitte() {
            return 0;
        }
    }
}

/// Un terminal sans éditeur de ligne (TERM=dumb…) : une ligne à la fois.
fn simple() -> i32 {
    accueil();
    let mut code = 0;
    loop {
        let i = invite(code);
        print!("{}", if couleur() { i } else { sans_ansi(&i) });
        let _ = std::io::stdout().flush();
        let mut ligne = String::new();
        if std::io::stdin().lock().read_line(&mut ligne).unwrap_or(0) == 0 {
            println!();
            return 0;
        }
        let ligne = ligne.trim_end_matches('\n');
        noter(ligne);
        code = executer(ligne);
        if quitte() {
            return 0;
        }
    }
}

/// Des lignes lues d'un fichier ou d'un tuyau, sans invite.
fn script(flux: impl BufRead) -> i32 {
    let mut code = 0;
    for ligne in flux.lines().map_while(Result::ok) {
        code = executer(&ligne);
        if quitte() {
            break;
        }
    }
    code
}

pub fn principal(argv: &[String]) -> i32 {
    initialiser();
    match argv.first().map(String::as_str) {
        Some("--version" | "-V") => {
            println!("GrenShell {VERSION}");
            return 0;
        }
        Some("--aide" | "--help" | "-h") => return aide(&[]),
        // Pour essai-grenshell.py : ce que la complétion propose après ce
        // texte, dans le dossier courant.
        Some("--completion") => {
            let texte = argv.get(1).map(String::as_str).unwrap_or("");
            let ctx = completion::Contexte::new(texte);
            println!("{}", serde_json::json!({
                "candidats": ctx.candidats, "modele": ctx.modele, "guillemet": ctx.guillemet,
                "formulation": sans_ansi(&ctx.formulation()), "mots": decouper(texte),
            }));
            return 0;
        }
        Some("--fenetre" | "--window") => {
            use std::os::unix::process::CommandExt;
            let moi = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| "grenshell".into());
            let terminaux: [Vec<String>; 5] = [
                vec!["xfce4-terminal".into(), "--title=GrenShell".into(), format!("--command={moi}")],
                vec!["x-terminal-emulator".into(), "-T".into(), "GrenShell".into(), "-e".into(), moi.clone()],
                vec!["gnome-terminal".into(), "--title=GrenShell".into(), "--".into(), moi.clone()],
                vec!["konsole".into(), "-e".into(), moi.clone()],
                vec!["xterm".into(), "-T".into(), "GrenShell".into(), "-e".into(), moi.clone()],
            ];
            for term in terminaux {
                if which(&term[0]).is_some() {
                    let _ = Command::new(&term[0]).args(&term[1..]).exec();
                }
            }
            erreur(&t("No terminal found to open GrenShell in.", "Aucun terminal trouvé pour ouvrir GrenShell."));
            return 1;
        }
        Some("-c") => {
            let mut code = 0;
            for ligne in argv[1..].join(" ").split('\n') {
                code = executer(ligne);
                if quitte() {
                    break;
                }
            }
            return code;
        }
        Some(f) => {
            return match std::fs::File::open(f) {
                Ok(fichier) => script(std::io::BufReader::new(fichier)),
                Err(_) => {
                    erreur(&t(&format!("“{}” can't be read.", propre(f)), &format!("« {} » ne se lit pas.", propre(f))));
                    2
                }
            };
        }
        None => {}
    }
    if !stdin_tty() {
        return script(std::io::stdin().lock());
    }
    let term = std::env::var("TERM").unwrap_or_default();
    // SAFETY: isatty ne fait que lire.
    if term.is_empty() || term == "dumb" || unsafe { libc::isatty(1) } != 1 {
        return simple();
    }
    interactif()
}
