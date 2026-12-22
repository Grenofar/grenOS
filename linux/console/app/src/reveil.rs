//! « Réveil par la manette » : ce que la manette branchée peut vraiment faire.
//!
//! Lecture seule de /sys, sans droits. Le réglage lui-même est posé par la
//! règle udev 90-grenos-console-reveil.rules et reveil-parents (../systeme) ;
//! ici on regarde seulement s'il est en place. Le BIOS, lui, ne se lit pas :
//! « prêt » veut dire que Linux a fait sa part.

use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

/// Les mêmes que dans la règle udev (un test le vérifie).
const PILOTES_USB: [&str; 2] = ["xpad", "xone*"];
const PILOTES_HID: [&str; 3] = ["playstation", "nintendo", "hid-steam"];
const CONNUS: [(&str, &str); 2] =
    [("045e", "0b12|02ea|02d1|02dd|02e3|0b00|02fe|02e6"), ("054c", "0ce6|0df2|05c4|09cc")];

#[derive(Serialize, Debug, Default, PartialEq)]
pub struct Pret {
    /// Une manette ou un adaptateur USB qui sait réveiller est branché.
    usb: bool,
    /// Il en a le droit, et tout ce qui est au-dessus aussi, contrôleur compris.
    autorise: bool,
    /// Une manette est connectée en Bluetooth : elle ne réveillera pas le PC.
    sans_fil: bool,
}

#[tauri::command]
pub async fn console_reveil_pret() -> Pret {
    lire(Path::new("/sys"))
}

fn lire(sys: &Path) -> Pret {
    let mut manettes = manettes_usb(sys);
    manettes.retain(|d| d.join("power/wakeup").exists());
    Pret {
        usb: !manettes.is_empty(),
        autorise: manettes.iter().any(|d| autorise(d)),
        sans_fil: enfants(&sys.join("bus/hid/devices")).iter().any(|h| nom(h).starts_with("0005:") && est_manette(h)),
    }
}

/// Les périphériques USB (dossiers réels) pris par la règle udev.
fn manettes_usb(sys: &Path) -> Vec<PathBuf> {
    let mut v = Vec::new();
    for d in enfants(&sys.join("bus/usb/devices")) {
        // Un périphérique (idVendor), ou une interface tenue par son pilote.
        let connu = CONNUS.iter().any(|(vendeur, produits)| {
            texte(&d.join("idVendor")) == *vendeur && produits.split('|').any(|p| p == texte(&d.join("idProduct")))
        });
        if connu || pilote(&d, &PILOTES_USB) {
            v.extend(peripherique(&d));
        }
    }
    for h in enfants(&sys.join("bus/hid/devices")) {
        // 0003 : USB. En Bluetooth, on remonterait à la clé Bluetooth.
        if nom(&h).starts_with("0003:") && pilote(&h, &PILOTES_HID) {
            v.extend(peripherique(&h));
        }
    }
    v
}

/// De l'interface ou du HID jusqu'au périphérique USB, liens suivis.
fn peripherique(d: &Path) -> Option<PathBuf> {
    let reel = d.canonicalize().ok()?;
    reel.ancestors().find(|p| p.join("idVendor").exists()).map(Path::to_path_buf)
}

/// De la manette au contrôleur USB (le premier dossier sans idVendor).
fn autorise(manette: &Path) -> bool {
    for d in manette.ancestors() {
        if texte(&d.join("power/wakeup")) != "enabled" {
            return false;
        }
        if !d.join("idVendor").exists() {
            return true;
        }
    }
    false
}

/// Le noyau donne un « jsN » aux manettes, pas aux claviers ni aux souris.
fn est_manette(hid: &Path) -> bool {
    enfants(&hid.join("input")).iter().any(|i| enfants(i).iter().any(|e| nom(e).starts_with("js")))
}

fn pilote(d: &Path, noms: &[&str]) -> bool {
    let Ok(lien) = fs::read_link(d.join("driver")) else { return false };
    let lu = nom(&lien);
    noms.iter().any(|n| match n.strip_suffix('*') {
        Some(debut) => lu.starts_with(debut),
        None => lu == *n,
    })
}

fn enfants(d: &Path) -> Vec<PathBuf> {
    fs::read_dir(d).map(|l| l.flatten().map(|e| e.path()).collect()).unwrap_or_default()
}

fn nom(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

fn texte(p: &Path) -> String {
    fs::read_to_string(p).unwrap_or_default().trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    const PCI: &str = "devices/pci0000:00/0000:00:14.0";

    /// Un faux /sys : contrôleur, concentrateur racine, un concentrateur (1-7).
    struct Faux(PathBuf);

    impl Faux {
        fn neuf(essai: &str) -> Faux {
            let f = Faux(std::env::temp_dir().join(format!("grenos-reveil-{}-{essai}", std::process::id())));
            let _ = fs::remove_dir_all(&f.0);
            f.ecrire(&format!("{PCI}/power/wakeup"), "enabled");
            f.usb("usb1", "1d6b:0002", Some("enabled"));
            f.usb("usb1/1-7", "05e3:0608", Some("enabled"));
            f
        }
        fn ecrire(&self, chemin: &str, valeur: &str) {
            let p = self.0.join(chemin);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, format!("{valeur}\n")).unwrap();
        }
        fn lier(&self, bus: &str, reel: &str) {
            let d = self.0.join(bus);
            fs::create_dir_all(&d).unwrap();
            symlink(self.0.join(reel), d.join(nom(Path::new(reel)))).unwrap();
        }
        fn usb(&self, ou: &str, id: &str, reveil: Option<&str>) {
            let (v, p) = id.split_once(':').unwrap();
            let d = format!("{PCI}/{ou}");
            self.ecrire(&format!("{d}/idVendor"), v);
            self.ecrire(&format!("{d}/idProduct"), p);
            if let Some(r) = reveil {
                self.ecrire(&format!("{d}/power/wakeup"), r);
            }
            self.lier("bus/usb/devices", &d);
        }
        /// Une interface USB (bus « usb ») ou un HID (bus « hid ») et son pilote.
        fn tenu(&self, bus: &str, ou: &str, pilote: &str) {
            let d = format!("{PCI}/{ou}");
            fs::create_dir_all(self.0.join(&d)).unwrap();
            symlink(format!("/x/bus/{bus}/drivers/{pilote}"), self.0.join(&d).join("driver")).unwrap();
            self.lier(&format!("bus/{bus}/devices"), &d);
        }
        fn pret(&self) -> (bool, bool, bool) {
            let p = lire(&self.0);
            (p.usb, p.autorise, p.sans_fil)
        }
    }

    impl Drop for Faux {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn sans_sys_ni_manette() {
        assert_eq!(lire(Path::new("/nulle/part")), Pret::default());
        assert_eq!(Faux::neuf("vide").pret(), (false, false, false));
    }

    #[test]
    fn xbox_en_cable() {
        let f = Faux::neuf("xbox");
        f.usb("usb1/1-9", "045e:0b12", Some("disabled"));
        f.tenu("usb", "usb1/1-9/1-9:1.0", "xpad");
        assert_eq!(f.pret(), (true, false, false));
        f.ecrire(&format!("{PCI}/usb1/1-9/power/wakeup"), "enabled");
        assert_eq!(f.pret(), (true, true, false));
        // Le contrôleur compte aussi.
        f.ecrire(&format!("{PCI}/power/wakeup"), "disabled");
        assert_eq!(f.pret(), (true, false, false));
    }

    #[test]
    fn modele_inconnu_reconnu_a_son_pilote() {
        let f = Faux::neuf("pilote");
        f.usb("usb1/1-7/1-7.2", "2dc8:9999", Some("enabled"));
        f.tenu("usb", "usb1/1-7/1-7.2/1-7.2:1.0", "xone-wired");
        assert_eq!(f.pret(), (true, true, false));
        // Un concentrateur au-dessus sans le droit : le signal s'arrête là.
        f.ecrire(&format!("{PCI}/usb1/1-7/power/wakeup"), "disabled");
        assert_eq!(f.pret(), (true, false, false));
    }

    #[test]
    fn hid_en_usb() {
        let f = Faux::neuf("hid");
        f.usb("usb1/1-3", "057e:2009", Some("enabled"));
        f.tenu("usb", "usb1/1-3/1-3:1.0", "usbhid");
        f.tenu("hid", "usb1/1-3/1-3:1.0/0003:057E:2009.0001", "nintendo");
        assert_eq!(f.pret(), (true, true, false));
    }

    #[test]
    fn manette_qui_ne_sait_pas_reveiller() {
        let f = Faux::neuf("incapable");
        f.usb("usb1/1-4", "0e6f:0001", None);
        f.tenu("usb", "usb1/1-4/1-4:1.0", "xpad");
        assert_eq!(f.pret(), (false, false, false));
    }

    #[test]
    fn clavier_et_souris_ignores() {
        let f = Faux::neuf("clavier");
        f.usb("usb1/1-2", "258a:003a", Some("enabled"));
        f.tenu("usb", "usb1/1-2/1-2:1.0", "usbhid");
        f.tenu("hid", "usb1/1-2/1-2:1.0/0003:258A:003A.0002", "hid-generic");
        // Et un clavier Bluetooth.
        f.tenu("hid", "usb1/1-14/bluetooth/hci0/0005:046D:B342.0003", "hid-generic");
        f.ecrire(&format!("{PCI}/usb1/1-14/bluetooth/hci0/0005:046D:B342.0003/input/input9/event9/dev"), "13:73");
        assert_eq!(f.pret(), (false, false, false));
    }

    #[test]
    fn manette_bluetooth() {
        let f = Faux::neuf("bluetooth");
        // La clé Bluetooth a le droit de réveiller : ce n'est pas la manette.
        f.usb("usb1/1-14", "0bda:b850", Some("enabled"));
        let hid = "usb1/1-14/bluetooth/hci0/0005:054C:0CE6.0004";
        f.tenu("hid", hid, "playstation");
        f.ecrire(&format!("{PCI}/{hid}/input/input20/js0/dev"), "13:0");
        assert_eq!(f.pret(), (false, false, true));
    }

    #[test]
    fn memes_manettes_que_la_regle_udev() {
        let regle = include_str!("../../systeme/90-grenos-console-reveil.rules");
        for pilotes in [PILOTES_USB.join("|"), PILOTES_HID.join("|")] {
            assert!(regle.contains(&format!("DRIVER==\"{pilotes}\"")), "{pilotes}");
        }
        for (v, p) in CONNUS {
            assert!(regle.contains(&format!("ATTR{{idVendor}}==\"{v}\", ATTR{{idProduct}}==\"{p}\"")), "{v}");
        }
    }
}
