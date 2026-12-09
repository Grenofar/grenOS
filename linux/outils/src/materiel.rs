//! Ce que la machine a sous le capot, et ce que grenOS en fait (porté de
//! materiel.py le 9 décembre).
//!
//! Il n'y a rien à « débloquer » : Linux utilise d'office tous les cœurs et
//! toute la mémoire qu'on lui donne. La question utile est « qu'est-ce que
//! la machine voit vraiment ? » — surtout dans une machine virtuelle.

use crate::commun::lire;
use serde::Serialize;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

/// Une commande bornée dans le temps : sa sortie, ou "" (absente, trop lente).
pub fn sortie_bornee(programme: &str, arguments: &[&str], delai: Duration) -> Option<(bool, String)> {
    let mut enfant = Command::new(programme).args(arguments).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut sortie = enfant.stdout.take()?;
    let lecteur = std::thread::spawn(move || {
        let mut t = Vec::new();
        use std::io::Read;
        let _ = sortie.read_to_end(&mut t);
        t
    });
    let debut = std::time::Instant::now();
    loop {
        match enfant.try_wait() {
            Ok(Some(statut)) => {
                let t = lecteur.join().unwrap_or_default();
                return Some((statut.success(), String::from_utf8_lossy(&t).into_owned()));
            }
            Ok(None) if debut.elapsed() < delai => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = enfant.kill();
                let _ = enfant.wait();
                return None;
            }
        }
    }
}

/// Le nombre de cœurs utilisables, et le modèle du processeur.
pub fn coeurs() -> (u32, String) {
    // SAFETY: sysconf ne fait que lire.
    let n = unsafe { libc::sysconf(libc::_SC_NPROCESSORS_ONLN) }.max(1) as u32;
    let modele = lire("/proc/cpuinfo").lines().find(|l| l.starts_with("model name"))
        .and_then(|l| l.split_once(':')).map(|(_, m)| m.trim().to_string()).unwrap_or_default();
    (n, modele)
}

/// La mémoire vive totale et celle qui reste, en gigaoctets.
pub fn memoire() -> (f64, f64) {
    let texte = lire("/proc/meminfo");
    let valeur = |nom: &str| texte.lines().find_map(|l| {
        let (n, reste) = l.split_once(':')?;
        if n != nom {
            return None;
        }
        let chiffres: String = reste.chars().skip_while(|c| !c.is_ascii_digit()).take_while(char::is_ascii_digit).collect();
        chiffres.parse::<f64>().ok().map(|k| k / 1024.0 / 1024.0)
    }).unwrap_or(0.0);
    (valeur("MemTotal"), valeur("MemAvailable"))
}

const CARTES_CONNUES: [(&str, &str); 4] = [
    ("1234:1111", "Carte graphique virtuelle (QEMU/Bochs)"),
    ("1af4:1050", "Carte graphique virtuelle (VirtIO)"),
    ("80ee:beef", "Carte graphique virtuelle (VirtualBox)"),
    ("15ad:0405", "Carte graphique virtuelle (VMware)"),
];

/// « [10de:1d01] » dans une ligne de lspci.
fn identifiant_pci(carte: &str) -> Option<String> {
    let mut depart = 0;
    while let Some(i) = carte[depart..].find('[') {
        let d = depart + i;
        if let Some(bout) = carte.get(d + 1..d + 10) {
            let ok = bout.len() == 9 && bout.as_bytes()[4] == b':' && carte.as_bytes().get(d + 10) == Some(&b']')
                && bout.chars().enumerate().all(|(j, c)| j == 4 || c.is_ascii_digit() || ('a'..='f').contains(&c));
            if ok {
                return Some(bout.to_string());
            }
        }
        depart = d + 1;
    }
    None
}

/// Le nom de la carte, en français, même quand lspci ne la connaît pas.
pub fn carte_lisible(carte: &str) -> String {
    if carte.is_empty() {
        return "carte graphique inconnue".into();
    }
    let id = identifiant_pci(carte);
    if let Some(nom) = id.as_ref().and_then(|i| CARTES_CONNUES.iter().find(|(c, _)| c == i)).map(|(_, n)| n) {
        return nom.to_string();
    }
    if carte.starts_with("Device ") {
        return format!("Carte non reconnue {}", id.map(|i| format!("[{i}]")).unwrap_or_default());
    }
    carte.to_string()
}

/// La carte graphique et le pilote qui la fait marcher.
pub fn graphique() -> (String, String) {
    let (mut carte, mut pilote) = (String::new(), String::new());
    if let Some((_, sortie)) = sortie_bornee("lspci", &["-nnk"], Duration::from_secs(5)) {
        let mut dans_bloc = false;
        for ligne in sortie.lines() {
            if ["VGA compatible controller", "3D controller", "Display controller"].iter().any(|m| ligne.contains(m)) {
                dans_bloc = true;
                carte = ligne.splitn(3, ':').last().unwrap_or("").trim().to_string();
            } else if dans_bloc && ligne.contains("Kernel driver in use") {
                pilote = ligne.split_once(':').map(|(_, p)| p.trim().to_string()).unwrap_or_default();
                break;
            }
        }
    }
    if pilote.is_empty() {
        if let Some((_, rendu)) = sortie_bornee("glxinfo", &["-B"], Duration::from_secs(5)) {
            if let Some(l) = rendu.lines().find_map(|l| l.split("OpenGL renderer string: ").nth(1)) {
                pilote = l.trim().to_string();
            }
        }
    }
    (carte_lisible(&carte), if pilote.is_empty() { "pilote générique".into() } else { pilote })
}

/// La place totale et la place libre, en gigaoctets.
pub fn disque(chemin: &str) -> (f64, f64) {
    let Ok(c) = std::ffi::CString::new(chemin) else { return (0.0, 0.0) };
    // SAFETY: statvfs n'écrit que dans `s`.
    unsafe {
        let mut s: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(c.as_ptr(), &mut s) != 0 {
            return (0.0, 0.0);
        }
        let g = 1024f64.powi(3);
        (s.f_blocks as f64 * s.f_frsize as f64 / g, s.f_bavail as f64 * s.f_frsize as f64 / g)
    }
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct DisqueVu {
    pub nom: String,
    /// En Go, comme le vendeur (10⁹ octets).
    pub taille: f64,
    pub modele: String,
    pub amovible: bool,
    pub rotatif: bool,
}

/// Tous les disques de la machine, lus dans /sys/block, du plus grand au
/// plus petit ; boucles, RAM et lecteurs écartés.
pub fn disques_dans(racine: &Path) -> Vec<DisqueVu> {
    let mut noms: Vec<String> = std::fs::read_dir(racine).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    noms.sort();
    let mut trouves = Vec::new();
    for nom in noms {
        if ["loop", "ram", "zram", "fd", "sr", "dm-", "md"].iter().any(|p| nom.starts_with(p)) {
            continue;
        }
        let base = racine.join(&nom);
        // `size` est en secteurs de 512 octets, quelle que soit la taille de
        // secteur physique : la convention du noyau.
        let Ok(secteurs) = lire(base.join("size")).trim().parse::<u64>() else { continue };
        if secteurs == 0 {
            continue;
        }
        let l = |q: &str| lire(base.join(q)).trim().to_string();
        let modele = Some(l("device/model")).filter(|m| !m.is_empty()).unwrap_or_else(|| l("device/name"));
        trouves.push(DisqueVu {
            nom,
            taille: secteurs as f64 * 512.0 / 1e9,
            modele,
            amovible: l("removable") == "1",
            rotatif: l("queue/rotational") == "1",
        });
    }
    // sort() de Python est stable : à taille égale, l'ordre des noms reste.
    trouves.sort_by(|a, b| b.taille.partial_cmp(&a.taille).unwrap_or(std::cmp::Ordering::Equal));
    trouves
}

pub fn disques() -> Vec<DisqueVu> {
    disques_dans(Path::new("/sys/block"))
}

/// Ce qu'on en dit à quelqu'un : « SSD de 500 Go », « amovible de 32 Go ».
pub fn genre_du_disque(d: &DisqueVu) -> String {
    let sorte = if d.amovible { "amovible" } else if d.rotatif { "disque dur" } else { "SSD" };
    format!("{sorte} de {:.0} Go", d.taille)
}

/// Le nom de l'hyperviseur si l'on tourne dans une machine virtuelle.
pub fn machine_virtuelle() -> String {
    match sortie_bornee("systemd-detect-virt", &[], Duration::from_secs(5)) {
        Some((_, s)) if !matches!(s.trim(), "none" | "") => s.trim().to_string(),
        _ => String::new(),
    }
}

fn compter_conf(d: &Path) -> usize {
    let Ok(entrees) = std::fs::read_dir(d) else { return 0 };
    entrees.flatten().filter(|e| !e.file_name().to_string_lossy().starts_with('.')).map(|e| {
        let p = e.path();
        if p.is_dir() {
            compter_conf(&p)
        } else {
            usize::from(p.extension().is_some_and(|x| x == "conf"))
        }
    }).sum()
}

fn compter(dossier: &str, debut: &str, fin: &str) -> usize {
    std::fs::read_dir(dossier).map(|d| d.flatten().filter(|e| {
        let n = e.file_name().to_string_lossy().into_owned();
        n.starts_with(debut) && n.ends_with(fin) && !n.starts_with('.')
    }).count()).unwrap_or(0)
}

#[derive(Serialize, Clone, Debug)]
pub struct Canal {
    pub carte: String,
    pub nom: String,
    pub niveau: Option<u32>,
    pub coupe: bool,
}

/// Les numéros des cartes de /proc/asound/cards (« 0 [PCH ]: … »).
fn numeros_de_cartes(texte: &str) -> Vec<String> {
    texte.lines().filter_map(|l| {
        let t = l.trim_start();
        let n: String = t.chars().take_while(char::is_ascii_digit).collect();
        (!n.is_empty() && t[n.len()..].trim_start().starts_with('[')).then_some(n)
    }).collect()
}

/// Les canaux du mélangeur ALSA : leur niveau, et s'ils sont coupés.
/// (`amixer` lit /dev/snd directement et répond tout de suite ; borné à 2 s.)
pub fn melangeur() -> Vec<Canal> {
    let mut canaux = Vec::new();
    for carte in numeros_de_cartes(&lire("/proc/asound/cards")) {
        for canal in ["Master", "PCM", "Speaker", "Headphone"] {
            let Some((true, s)) = sortie_bornee("amixer", &["-c", &carte, "sget", canal], Duration::from_secs(2)) else { continue };
            // « [75%] [on] » ou « [0%] [off] » : le premier canal physique.
            let niveau = s.split('[').find_map(|m| m.split_once("%]").and_then(|(n, _)| n.parse().ok()));
            canaux.push(Canal { carte: carte.clone(), nom: canal.into(), niveau, coupe: s.contains("[off]") });
        }
    }
    canaux
}

/// PipeWire a-t-il un fil en temps réel ? Le champ 41 de
/// /proc/<pid>/task/<tid>/stat (1 = FIFO, 2 = RR). None : PipeWire ne tourne pas.
pub fn pipewire_temps_reel() -> Option<bool> {
    let mut pids: Vec<String> = std::fs::read_dir("/proc").ok()?.flatten().map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.chars().all(|c| c.is_ascii_digit())).collect();
    pids.sort();
    for pid in pids {
        if lire(format!("/proc/{pid}/comm")).trim() != "pipewire" {
            continue;
        }
        let fils = std::fs::read_dir(format!("/proc/{pid}/task")).map(|d| d.flatten().map(|e| e.path()).collect::<Vec<_>>()).unwrap_or_default();
        for fil in fils {
            let stat = lire(fil.join("stat"));
            let champs: Vec<&str> = stat[stat.rfind(')').map(|i| i + 1).unwrap_or(0)..].split_whitespace().collect();
            if champs.len() > 38 && (champs[38] == "1" || champs[38] == "2") {
                return Some(true);
            }
        }
        return Some(false);
    }
    None
}

#[derive(Serialize, Clone, Debug)]
pub struct SonEtVideo {
    pub profils_alsa: usize,
    pub carte: String,
    pub module: String,
    pub decodeur: bool,
    pub pilotes_video: usize,
    pub melangeur: Vec<Canal>,
    pub temps_reel: Option<bool>,
}

/// Ce que le système lit vraiment pour le son et la vidéo, sans lancer de
/// programme lent (pactl, vainfo peuvent mettre deux minutes).
pub fn son_et_video() -> SonEtVideo {
    let cartes = lire("/proc/asound/cards");
    let carte = cartes.lines().find(|l| {
        let t = l.trim_start();
        let n = t.chars().take_while(char::is_ascii_digit).count();
        n > 0 && t[n..].trim_start().starts_with('[')
    }).and_then(|l| l.split_once('[')).and_then(|(_, r)| r.split(']').next()).map(|c| c.trim().to_string()).unwrap_or_default();
    let module = lire("/proc/asound/modules").lines().find_map(|l| l.split_whitespace().nth(1).map(String::from)).unwrap_or_default();
    SonEtVideo {
        profils_alsa: compter_conf(Path::new("/usr/share/alsa/ucm2")),
        carte,
        module,
        decodeur: compter("/usr/lib/x86_64-linux-gnu", "libavcodec.so.", "") > 0,
        pilotes_video: std::fs::read_dir("/usr/lib/x86_64-linux-gnu/dri").map(|d| d.flatten().filter(|e| e.file_name().to_string_lossy().ends_with("_drv_video.so")).count()).unwrap_or(0),
        melangeur: melangeur(),
        temps_reel: pipewire_temps_reel(),
    }
}

#[derive(Serialize, Clone, Debug)]
pub struct Resume {
    pub coeurs: u32,
    pub processeur: String,
    pub memoire: f64,
    pub memoire_libre: f64,
    pub carte: String,
    pub pilote: String,
    pub disque: f64,
    pub disque_libre: f64,
    pub disques: Vec<DisqueVu>,
    pub virtuelle: String,
}

/// Tout d'un coup, prêt à être affiché.
pub fn resume() -> Resume {
    let (coeurs, modele) = coeurs();
    let (memoire, memoire_libre) = memoire();
    let (carte, pilote) = graphique();
    let (disque, disque_libre) = disque("/");
    Resume {
        coeurs,
        processeur: if modele.is_empty() { "processeur inconnu".into() } else { modele },
        memoire, memoire_libre, carte, pilote, disque, disque_libre,
        disques: disques(),
        virtuelle: machine_virtuelle(),
    }
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn les_cartes() {
        assert_eq!(carte_lisible("Device [1234:1111] (rev 02)"), "Carte graphique virtuelle (QEMU/Bochs)");
        assert_eq!(carte_lisible("Device [abcd:0001]"), "Carte non reconnue [abcd:0001]");
        assert_eq!(carte_lisible("NVIDIA Corporation GP108 [GeForce GT 1030] [10de:1d01] (rev a1)"), "NVIDIA Corporation GP108 [GeForce GT 1030] [10de:1d01] (rev a1)");
        assert_eq!(carte_lisible(""), "carte graphique inconnue");
    }

    #[test]
    fn les_disques_de_sys_block() {
        let d = std::env::temp_dir().join(format!("grenos-materiel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for (nom, secteurs, modele, rot, amov) in [("sda", "3907029168", "ST2000DL003", "1", "0"), ("nvme0n1", "1953525168", "KINGSTON", "0", "0"), ("loop0", "100", "", "0", "0"), ("sdb", "60437492", "Cle", "0", "1")] {
            let b = d.join(nom);
            std::fs::create_dir_all(b.join("device")).unwrap();
            std::fs::create_dir_all(b.join("queue")).unwrap();
            std::fs::write(b.join("size"), secteurs).unwrap();
            std::fs::write(b.join("device/model"), format!("{modele}\n")).unwrap();
            std::fs::write(b.join("queue/rotational"), rot).unwrap();
            std::fs::write(b.join("removable"), amov).unwrap();
        }
        let v = disques_dans(&d);
        assert_eq!(v.iter().map(|x| x.nom.as_str()).collect::<Vec<_>>(), ["sda", "nvme0n1", "sdb"]);
        assert_eq!(genre_du_disque(&v[0]), "disque dur de 2000 Go");
        assert_eq!(genre_du_disque(&v[1]), "SSD de 1000 Go");
        assert_eq!(genre_du_disque(&v[2]), "amovible de 31 Go");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn les_cartes_son() {
        assert_eq!(numeros_de_cartes(" 0 [PCH            ]: HDA-Intel - HDA Intel PCH\n                      HDA Intel PCH at 0xf7d00000\n 1 [NVidia         ]: HDA-Intel\n"), ["0", "1"]);
    }
}
