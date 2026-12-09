//! Le vrai monde du moteur : les commandes lancées pour de bon.

use super::{arret, avance, Arret, Sortie, Systeme, AIDES, EFI_LIBRE_MIO, JOURNAL, MIO, VERROU};
use crate::commun::{heure, lire};
use serde_json::Value;
use std::collections::HashSet;
use std::ffi::CString;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Seek, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Default)]
pub struct Reel {
    /// La fenêtre peut se fermer en route : le tube casse, l'installation,
    /// elle, va au bout (un disque à moitié écrit ne démarre pas).
    muet: bool,
    verrou: Option<File>,
}

fn environnement(c: &mut Command) {
    c.env("LC_ALL", "C.UTF-8").env("DEBIAN_FRONTEND", "noninteractive").env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin");
}

fn essai_actif() -> bool {
    std::env::var_os("GRENOS_IMAGES").is_some_and(|v| !v.is_empty())
}

impl Reel {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Systeme for Reel {
    fn courir(&mut self, commande: &[&str], entree: Option<&str>, tolerer: bool) -> Result<Sortie, Arret> {
        self.noter(&format!("$ {}", commande.join(" ")));
        let mut c = Command::new(commande[0]);
        c.args(&commande[1..]).stdout(Stdio::piped()).stderr(Stdio::piped());
        environnement(&mut c);
        c.stdin(if entree.is_some() { Stdio::piped() } else { Stdio::null() });
        let enfant = match c.spawn() {
            Ok(e) => e,
            Err(e) if tolerer => return Ok(Sortie { code: 127, stdout: String::new(), stderr: e.to_string() }),
            Err(_) => return arret(format!("« {} » est introuvable sur cette clé", commande[0])),
        };
        let mut enfant = enfant;
        if let (Some(texte), Some(mut tube)) = (entree, enfant.stdin.take()) {
            let texte = texte.to_string();
            std::thread::spawn(move || {
                let _ = tube.write_all(texte.as_bytes());
            });
        }
        let o = enfant.wait_with_output().map_err(|e| Arret(format!("« {} » : {e}", commande[0])))?;
        let r = Sortie {
            code: o.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
        };
        for sortie in [&r.stdout, &r.stderr] {
            let t = sortie.trim_end();
            if !t.trim().is_empty() {
                let debut = t.char_indices().rev().nth(3999).map(|(i, _)| i).unwrap_or(0);
                self.noter(&t[debut..]);
            }
        }
        if r.code != 0 && !tolerer {
            let detail = if r.stderr.trim().is_empty() { r.stdout.trim() } else { r.stderr.trim() };
            let derniere = detail.lines().last().map(String::from).unwrap_or_else(|| r.code.to_string());
            return arret(format!("« {} » a échoué : {derniere}", commande[0]));
        }
        Ok(r)
    }

    fn blocs(&mut self) -> Result<Vec<Value>, Arret> {
        let r = self.courir(&["lsblk", "-J", "-b", "-o", "NAME,PATH,TYPE,SIZE,MODEL,SERIAL,TRAN,ROTA,RO,FSTYPE,LABEL,MOUNTPOINTS,PTTYPE"], None, false)?;
        let v: Value = serde_json::from_str(&r.stdout).map_err(|_| Arret("la liste des disques est illisible".into()))?;
        Ok(v.get("blockdevices").and_then(Value::as_array).cloned().unwrap_or_default())
    }

    fn lire_table(&mut self, chemin: &str) -> Option<Value> {
        let r = self.courir(&["sfdisk", "-J", chemin], None, true).ok()?;
        if r.code != 0 {
            return None;
        }
        serde_json::from_str::<Value>(&r.stdout).ok()?.get("partitiontable").cloned()
    }

    fn ntfs_minimum(&mut self, partition: &str) -> Result<u64, String> {
        let r = self.courir(&["ntfsresize", "--info", "--no-progress-bar", partition], None, true).map_err(|e| e.0)?;
        let tout = format!("{}\n{}", r.stdout, r.stderr);
        match (r.code, super::minimum_ntfs(&tout)) {
            (0, Some(octets)) => Ok(octets),
            _ => Err(super::raison_ntfs(&tout)),
        }
    }

    fn images(&mut self) -> Result<Vec<String>, Arret> {
        let liste: Vec<String> = if essai_actif() {
            std::env::var("GRENOS_IMAGES").unwrap_or_default().split(':').filter(|i| !i.is_empty()).map(String::from).collect()
        } else {
            let dossier = Path::new("/run/live/medium/live");
            let mut noms: Vec<String> = fs::read_dir(dossier).map(|d| {
                d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|f| f.ends_with(".squashfs")).collect()
            }).unwrap_or_default();
            noms.sort();
            // l'image, puis les correctifs
            noms.sort_by_key(|f| f != "filesystem.squashfs");
            noms.iter().map(|f| dossier.join(f).to_string_lossy().into_owned()).collect()
        };
        let lisible = |i: &String| CString::new(i.as_bytes()).is_ok_and(|c| unsafe { libc::access(c.as_ptr(), libc::R_OK) } == 0);
        if liste.is_empty() || !liste.iter().all(lisible) {
            return arret("l'image de grenOS est illisible sur la clé : rien n'a été touché");
        }
        Ok(liste)
    }

    fn place_dans_efi(&mut self, partition: &str) -> Result<(), Arret> {
        let dossier = self.dossier_temporaire("grenos-efi-")?;
        let d = dossier.to_string_lossy().into_owned();
        self.courir(&["mount", "-o", "ro", partition, &d], None, false)?;
        let c = CString::new(dossier.as_os_str().as_bytes()).map_err(|_| Arret("dossier illisible".into()))?;
        // SAFETY: statvfs n'écrit que dans `s`, qui nous appartient.
        let libre = unsafe {
            let mut s: libc::statvfs = std::mem::zeroed();
            (libc::statvfs(c.as_ptr(), &mut s) == 0).then(|| s.f_bavail as u64 * s.f_frsize as u64)
        };
        let _ = self.courir(&["umount", &d], None, true);
        let _ = fs::remove_dir(&dossier);
        if libre.unwrap_or(0) < EFI_LIBRE_MIO * MIO {
            return arret("la partition de démarrage (EFI) de ce disque est pleine : rien n'a été touché");
        }
        Ok(())
    }

    /// À partir d'ici, nos montages ne sont qu'à nous (22 novembre).
    ///
    /// Un montage sous /tmp se recopie dans chaque service qui a son propre
    /// espace de montage ; ces copies gardaient le disque occupé (second essai
    /// impossible), et démonter notre /dev/pts emportait celui de la session.
    /// Dans un espace à nous, rien ne sort, et le noyau démonte tout quand ce
    /// programme se termine, même tué. « rslave » : ce que la session démonte
    /// se démonte aussi chez nous.
    fn montages_a_part(&mut self) -> Result<(), Arret> {
        // SAFETY: unshare ne touche qu'à ce processus.
        if unsafe { libc::unshare(libc::CLONE_NEWNS) } != 0 {
            return arret(format!("espace de montage refusé : {}", std::io::Error::last_os_error()));
        }
        self.courir(&["mount", "--make-rslave", "/"], None, false).map(|_| ())
    }

    fn aide(&mut self, cible: &Path, nom: &str) -> Result<String, Arret> {
        let dossier = if self.en_essai() { format!("{}{AIDES}", cible.display()) } else { AIDES.to_string() };
        let texte = lire(Path::new(&dossier).join(nom));
        if texte.is_empty() {
            return arret(format!("{nom} manque dans grenOS"));
        }
        Ok(texte)
    }

    fn en_essai(&self) -> bool {
        essai_actif()
    }

    fn en_direct(&self) -> bool {
        self.en_essai() || Path::new("/run/live/medium").is_dir()
    }

    fn en_uefi(&self) -> bool {
        Path::new("/sys/firmware/efi").is_dir() || std::env::var_os("GRENOS_SANS_EFI").is_some_and(|v| !v.is_empty())
    }

    fn est_root(&self) -> bool {
        // SAFETY: geteuid ne fait que lire.
        unsafe { libc::geteuid() == 0 }
    }

    fn un_seul(&mut self) -> Result<(), Arret> {
        if let Some(d) = Path::new(VERROU).parent() {
            let _ = fs::create_dir_all(d);
        }
        let f = OpenOptions::new().write(true).create(true).truncate(true).open(VERROU)
            .map_err(|_| Arret("une installation est déjà en cours".into()))?;
        // SAFETY: flock sur un descripteur qui nous appartient.
        if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return arret("une installation est déjà en cours");
        }
        self.verrou = Some(f);
        if self.courir(&["pgrep", "-x", "calamares"], None, true)?.code == 0 {
            return arret("un autre installateur est ouvert : ferme-le d'abord");
        }
        Ok(())
    }

    fn noter(&mut self, texte: &str) {
        if let Ok(mut f) = OpenOptions::new().append(true).create(true).open(JOURNAL) {
            let _ = writeln!(f, "{} {texte}", heure());
        }
    }

    fn annoncer(&mut self, ligne: &str) {
        if self.muet {
            return;
        }
        let mut sortie = std::io::stdout().lock();
        if writeln!(sortie, "{ligne}").and_then(|_| sortie.flush()).is_err() {
            self.muet = true;
        }
    }

    fn partition_au_debut(&mut self, disque: &str, debut_mio: u64) -> Result<String, Arret> {
        for _ in 0..20 {
            let table = self.lire_table(disque).unwrap_or(Value::Null);
            let secteur = match crate::commun::entier(table.get("sectorsize")) { 0 => 512, s => s };
            for p in table.get("partitions").and_then(Value::as_array).into_iter().flatten() {
                let node = crate::commun::texte(p.get("node"));
                if crate::commun::entier(p.get("start")) * secteur == debut_mio * MIO && Path::new(&node).exists() {
                    return Ok(node);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        arret("une partition qui vient d'être créée est introuvable")
    }

    /// Les comptes et groupes du système : la clé a les mêmes que le disque
    /// installé (la même image), et useradd refuserait leurs noms.
    fn noms_systeme(&self) -> HashSet<String> {
        let mut noms = HashSet::new();
        for chemin in ["/etc/passwd", "/etc/group"] {
            for ligne in lire(chemin).lines() {
                let c: Vec<&str> = ligne.split(':').collect();
                if c.len() > 2 && c[2].parse::<u32>().is_ok_and(|id| !(1000..60000).contains(&id)) {
                    noms.insert(c[0].to_string());
                }
            }
        }
        noms
    }

    fn fuseau_existe(&self, fuseau: &str) -> bool {
        Path::new("/usr/share/zoneinfo").join(fuseau).is_file()
    }

    fn lier(&mut self, vers: &str, chemin: &Path) -> Result<(), Arret> {
        if let Some(d) = chemin.parent() {
            let _ = fs::create_dir_all(d);
        }
        let _ = fs::remove_file(chemin);
        std::os::unix::fs::symlink(vers, chemin).map_err(|e| Arret(format!("{} : {e}", chemin.display())))
    }

    fn copier(&mut self, cible: &Path, images: &[String]) -> Result<(), Arret> {
        let n = images.len() as f64;
        for (i, image) in images.iter().enumerate() {
            let bas = 8.0 + 67.0 * i as f64 / n;
            let haut = 8.0 + 67.0 * (i + 1) as f64 / n;
            let phrase = if i == 0 { "Copie de grenOS" } else { "Copie du correctif" };
            avance(self, bas, phrase);
            let c = cible.to_string_lossy().into_owned();
            let commande = ["unsquashfs", "-f", "-percentage", "-d", &c, image];
            self.noter(&format!("$ {}", commande.join(" ")));
            // Les erreurs dans un fichier : un tube plein figerait la copie.
            let erreurs_chemin = self.dossier_temporaire("grenos-copie-")?.join("erreurs");
            let erreurs = File::create(&erreurs_chemin).map_err(|e| Arret(e.to_string()))?;
            let mut cmd = Command::new(commande[0]);
            cmd.args(&commande[1..]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(erreurs);
            environnement(&mut cmd);
            let mut proc = cmd.spawn().map_err(|_| Arret("« unsquashfs » est introuvable sur cette clé".into()))?;
            let mut dernier: i64 = -1;
            if let Some(sortie) = proc.stdout.take() {
                for ligne in BufReader::new(sortie).split(b'\n').map_while(Result::ok) {
                    let ligne = String::from_utf8_lossy(&ligne);
                    let ligne = ligne.trim();
                    if let Ok(part) = ligne.parse::<i64>() {
                        if part != dernier {
                            dernier = part;
                            avance(self, bas + (haut - bas) * part.min(100) as f64 / 100.0, &format!("{phrase} — {part} %"));
                        }
                    }
                }
            }
            let bien = proc.wait().is_ok_and(|s| s.success());
            if !bien {
                let mut t = String::new();
                if let Ok(mut f) = File::open(&erreurs_chemin) {
                    let taille = f.metadata().map(|m| m.len()).unwrap_or(0);
                    let _ = f.seek(std::io::SeekFrom::Start(taille.saturating_sub(4000)));
                    let _ = f.read_to_string(&mut t);
                }
                self.noter(&t);
            }
            if let Some(d) = erreurs_chemin.parent() {
                let _ = fs::remove_dir_all(d);
            }
            if !bien {
                return arret("la copie de grenOS a échoué (clé illisible ou disque défaillant)");
            }
        }
        Ok(())
    }

    fn dossier_temporaire(&mut self, prefixe: &str) -> Result<PathBuf, Arret> {
        let modele = CString::new(format!("/tmp/{prefixe}XXXXXX")).map_err(|_| Arret("nom illisible".into()))?;
        let mut octets = modele.into_bytes_with_nul();
        // SAFETY: mkdtemp remplace les X dans notre tampon terminé par NUL.
        let p = unsafe { libc::mkdtemp(octets.as_mut_ptr() as *mut libc::c_char) };
        if p.is_null() {
            return arret(format!("dossier temporaire refusé : {}", std::io::Error::last_os_error()));
        }
        octets.pop();
        Ok(PathBuf::from(String::from_utf8_lossy(&octets).into_owned()))
    }

    fn reseaux(&self) -> Vec<(String, String)> {
        let dossier = Path::new("/etc/NetworkManager/system-connections");
        fs::read_dir(dossier).map(|d| {
            d.flatten().filter(|e| e.path().is_file()).map(|e| (e.file_name().to_string_lossy().into_owned(), lire(e.path()))).collect()
        }).unwrap_or_default()
    }
}
