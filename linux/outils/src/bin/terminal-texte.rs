//! /usr/lib/grenos/grenos-terminal-texte — rend la console en mode texte
//! avant X (grenos-ecran-libre ; en Rust le 10 décembre, avant du Python
//! inline). En repassant en texte, la console se repeint : KD_GRAPHICS
//! retenait ce qui y avait été écrit. Rien si elle est déjà en texte.
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::io::AsRawFd;

const KDGETMODE: libc::c_ulong = 0x4B3B;
const KDSETMODE: libc::c_ulong = 0x4B3A;
const KD_GRAPHICS: libc::c_int = 1;
const KD_TEXT: libc::c_ulong = 0;

fn main() {
    let actif = std::fs::read_to_string("/sys/class/tty/tty0/active").unwrap_or_default();
    let chemin = format!("/dev/{}", actif.trim());
    let Ok(mut t) = std::fs::OpenOptions::new().read(true).write(true).custom_flags(libc::O_NOCTTY).open(&chemin) else {
        std::process::exit(1);
    };
    let mut mode: libc::c_int = 0;
    // SAFETY: ioctl sur un terminal ouvert, résultat dans un entier à nous.
    if unsafe { libc::ioctl(t.as_raw_fd(), KDGETMODE, &mut mode) } != 0 {
        std::process::exit(1);
    }
    if mode == KD_GRAPHICS {
        let _ = t.write_all(b"\x1b[2J\x1b[H\x1b[?25l");
        // SAFETY: KDSETMODE prend la valeur directement.
        unsafe { libc::ioctl(t.as_raw_fd(), KDSETMODE, KD_TEXT) };
        println!("grenos: ecran : terminal rendu en texte avant X");
    }
}
