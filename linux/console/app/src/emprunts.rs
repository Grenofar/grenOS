//! Les quelques lignes de grenos-ui dont connexions.rs et desinstaller.rs ont
//! besoin, recopiées ici : leurs fichiers d'origine (premier.rs, taches.rs…)
//! amèneraient la moitié du bureau avec eux.

pub mod premier {
    /// `nmcli -t` sépare par « : » et échappe les « : » des valeurs en « \: ».
    pub fn decouper(ligne: &str) -> Vec<String> {
        let mut champs = vec![String::new()];
        let mut echappe = false;
        for c in ligne.chars() {
            if echappe {
                champs.last_mut().unwrap().push(c);
                echappe = false;
            } else if c == '\\' {
                echappe = true;
            } else if c == ':' {
                champs.push(String::new());
            } else {
                champs.last_mut().unwrap().push(c);
            }
        }
        champs
    }
}

pub mod installer {
    /// `^[A-Za-z0-9][A-Za-z0-9._+-]*$` : rien de libre n'atteint apt ou flatpak.
    pub fn identifiant_sain(id: &str) -> bool {
        let mut c = id.chars();
        matches!(c.next(), Some(p) if p.is_ascii_alphanumeric()) && c.all(|x| x.is_ascii_alphanumeric() || "._+-".contains(x))
    }
}

pub mod taches {
    /// Un champ de la section [Desktop Entry] (les « Actions » ont aussi un Name).
    pub fn champ(texte: &str, cle: &str) -> String {
        let mut dans = false;
        for l in texte.lines().map(str::trim) {
            if l.starts_with('[') {
                dans = l == "[Desktop Entry]";
            } else if dans {
                if let Some(v) = l.strip_prefix(&format!("{cle}=")) { return v.trim().to_string(); }
            }
        }
        String::new()
    }

    pub fn nom_de(texte: &str) -> String {
        let fr = champ(texte, "Name[fr]");
        if fr.is_empty() { champ(texte, "Name") } else { fr }
    }
}

pub mod fichiers {
    /// Base64 ordinaire, pour les images des applications.
    pub fn base64(octets: &[u8]) -> String {
        const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut s = String::with_capacity(octets.len().div_ceil(3) * 4);
        for bloc in octets.chunks(3) {
            let n = (bloc[0] as u32) << 16 | (*bloc.get(1).unwrap_or(&0) as u32) << 8 | *bloc.get(2).unwrap_or(&0) as u32;
            for (i, decalage) in [18, 12, 6, 0].iter().enumerate() {
                s.push(if i <= bloc.len() { T[(n >> decalage & 63) as usize] as char } else { '=' });
            }
        }
        s
    }
}

#[cfg(test)]
mod essais {
    #[test]
    fn comme_dans_grenos_ui() {
        assert_eq!(super::premier::decouper(r"*:Maison\:5G:80"), ["*", "Maison:5G", "80"]);
        assert!(super::installer::identifiant_sain("org.gimp.GIMP") && !super::installer::identifiant_sain("-y") && !super::installer::identifiant_sain("a;b"));
        let t = "[Desktop Entry]\nName=Files\nName[fr]=Fichiers\n[Desktop Action x]\nName[fr]=Autre\n";
        assert_eq!(super::taches::nom_de(t), "Fichiers");
        assert_eq!(super::fichiers::base64(b"foob"), "Zm9vYg==");
    }
}
