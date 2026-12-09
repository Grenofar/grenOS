//! La complétion de GrenShell : ce qu'on est en train d'écrire, à la fin de
//! la ligne, et ce qui peut venir ensuite.

use super::*;
use std::sync::OnceLock;

#[derive(Default, Debug)]
pub struct Contexte {
    pub commande: Option<&'static Commande>,
    pub inconnue: Option<String>,
    /// L'indice de l'argument en cours.
    pub actif: Option<usize>,
    /// Là où commence le mot à compléter (en caractères).
    pub debut: usize,
    pub partiel: String,
    pub guillemet: String,
    pub candidats: Vec<String>,
    /// La suite à écrire, quand le mot est vide.
    pub modele: String,
    pub position_commande: bool,
    pub bash: bool,
}

impl std::fmt::Debug for Commande {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.fr)
    }
}

impl Contexte {
    pub fn new(texte: &str) -> Self {
        let mut s = Contexte { debut: texte.chars().count(), ..Default::default() };
        s.bash = texte.trim_start().starts_with('!');
        if s.bash {
            return s;
        }
        let (mots, espace_fin) = jetons(texte);
        if mots.is_empty() || (mots.len() == 1 && !espace_fin) {
            s.position_commande = true;
            if let Some(m) = mots.first() {
                s.debut = m.0;
                s.partiel = m.1.clone();
            }
            if !s.partiel.is_empty() {
                s.candidats = candidats_commande(&s.partiel, true);
            }
            return s;
        }
        s.commande = trouver(&mots[0].1);
        let Some(k) = s.commande else {
            s.inconnue = Some(mots[0].1.clone());
            return s;
        };
        let args = &mots[1..];
        let specs = k.args;
        if specs.is_empty() {
            return s;
        }
        // Un nom avec des espaces, sans guillemets : `aller Mes ph` → « Mes photos/ ».
        if let Some(a) = args.first() {
            if a.2.is_none() && matches!(specs[0].0, "dossier" | "element") {
                let reste: String = texte.chars().skip(a.0).collect();
                if reste.contains(' ') {
                    let cands = candidats_chemin(&reste, specs[0].0 != "element");
                    if !cands.is_empty() {
                        s.actif = Some(0);
                        s.debut = a.0;
                        s.partiel = reste;
                        s.candidats = cands;
                        return s;
                    }
                }
            }
        }
        let faits = if espace_fin {
            args.len()
        } else {
            let d = args.last().expect("au moins un argument");
            s.debut = d.0;
            s.partiel = d.1.clone();
            s.guillemet = d.2.map(String::from).unwrap_or_default();
            args.len() - 1
        };
        let mut i = faits;
        if i >= specs.len() {
            if !k.repete {
                return s;
            }
            i = specs.len() - 1;
        }
        s.actif = Some(i);
        s.candidats = candidats_genre(specs[i].0, &s.partiel, Some(k));
        if s.partiel.is_empty() {
            s.modele = specs[i..].iter().map(|(_, en, fr_, fac)| {
                let e = t(en, fr_);
                if *fac { format!("[{e}]") } else { format!("<{e}>") }
            }).collect::<Vec<_>>().join(" ");
        }
        s
    }

    /// La ligne d'aide quand il n'y a rien à compléter : comment ça s'écrit.
    pub fn formulation(&self) -> String {
        let fleche = c(VIOLET, "↳ ");
        if self.bash {
            return fleche + &gris(&t("! sends the line as is to bash", "! envoie la ligne telle quelle à bash"));
        }
        if let Some(k) = self.commande {
            let texte = t(k.texte_en, k.texte_fr);
            if k.args.is_empty() {
                return format!("{fleche}{}{}", cmd(k.nom()), gris(&format!("{}{texte}", t(" — nothing to add · ", " — rien à ajouter · "))));
            }
            return format!("{fleche}{}{}", k.syntaxe(self.actif, true), gris(&format!("  · {texte}")));
        }
        let aide = format!("{}{}", cmd(nom_de("aide")), gris(&t(" lists them all", " les liste toutes")));
        if let Some(x) = &self.inconnue {
            if which(x).is_some() {
                return fleche + &gris(&t(&format!("{x}: a Linux program, run as is"), &format!("{x} : un programme Linux, lancé tel quel")));
            }
            return format!("{fleche}{}{aide}", gris(&t(&format!("“{x}” isn't a command — "), &format!("« {x} » n'est pas une commande — "))));
        }
        if !self.partiel.is_empty() {
            let p = &self.partiel;
            return format!("{fleche}{}{aide}", gris(&t(&format!("no command starts with “{p}” — "), &format!("aucune commande ne commence par « {p} » — "))));
        }
        format!("{fleche}{}{}{}{}", gris(&t("type a command — ", "tape une commande — ")), cmd(nom_de("aide")),
                gris(&t(" lists them all · for example ", " les liste toutes · par exemple ")), cmd(nom_de("citer")))
    }
}

/// Les programmes du PATH, lus une fois (pour compléter `pyth` en python3).
fn programmes() -> &'static [String] {
    static P: OnceLock<Vec<String>> = OnceLock::new();
    P.get_or_init(|| {
        let mut vus = std::collections::BTreeSet::new();
        for d in std::env::var("PATH").unwrap_or_default().split(':') {
            let Ok(l) = std::fs::read_dir(d) else { continue };
            for e in l.flatten() {
                let n = e.file_name().to_string_lossy().into_owned();
                let Ok(c) = std::ffi::CString::new(e.path().as_os_str().as_encoded_bytes()) else { continue };
                // SAFETY: access ne fait que lire.
                if unsafe { libc::access(c.as_ptr(), libc::X_OK) } == 0 {
                    vus.insert(n);
                }
            }
        }
        vus.into_iter().collect()
    })
}

fn commencent(noms: &[String], partiel: &str) -> Vec<String> {
    let p = normal(partiel);
    let mut res: Vec<String> = Vec::new();
    for n in noms {
        if normal(n).starts_with(&p) && !res.contains(n) {
            res.push(n.clone());
        }
    }
    res
}

/// Les noms de la langue choisie ; ceux de l'autre seulement si aucun ne va —
/// sinon `cr` hésiterait entre creer et create, qui font la même chose.
fn dans_la_langue(partiel: &str, premiers: &[String], autres: &[String]) -> Vec<String> {
    let r = commencent(premiers, partiel);
    if r.is_empty() { commencent(autres, partiel) } else { r }
}

pub fn candidats_commande(partiel: &str, programmes_aussi: bool) -> Vec<String> {
    let premiers: Vec<String> = COMMANDES.iter().map(|k| k.nom().to_string()).collect();
    let autres: Vec<String> = COMMANDES.iter().map(|k| if fr() { k.en } else { k.fr }.to_string()).collect();
    let mut res: Vec<String> = dans_la_langue(partiel, &premiers, &autres).into_iter().map(|n| n + " ").collect();
    if res.is_empty() && programmes_aussi && partiel.chars().count() >= 2 {
        res = commencent(programmes(), partiel).into_iter().take(40).map(|n| n + " ").collect();
    }
    res
}

pub fn candidats_chemin(partiel: &str, dossiers_seulement: bool) -> Vec<String> {
    let (base, prefixe, queue) = match partiel.rsplit_once('/') {
        Some((tete, queue)) => (if tete.is_empty() { "/".to_string() } else { expanduser(tete) }, format!("{tete}/"), queue),
        None => (".".to_string(), String::new(), partiel),
    };
    let Ok(l) = std::fs::read_dir(&base) else { return Vec::new() };
    let mut noms: Vec<String> = l.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    noms.sort_by_key(|n| normal(n));
    let mut res = Vec::new();
    if queue.starts_with('.') && "..".starts_with(queue) {
        res.push(format!("{prefixe}../"));
    }
    for n in noms {
        if n.starts_with('.') && !queue.starts_with('.') {
            continue;
        }
        let est_dossier = Path::new(&base).join(&n).is_dir();
        if dossiers_seulement && !est_dossier {
            continue;
        }
        if normal(&n).starts_with(&normal(queue)) {
            res.push(format!("{prefixe}{n}{}", if est_dossier { "/" } else { " " }));
        }
    }
    res
}

pub fn candidats_genre(genre: &str, partiel: &str, commande: Option<&Commande>) -> Vec<String> {
    let mut res = match genre {
        "dossier" | "destination" => candidats_chemin(partiel, true),
        "element" => candidats_chemin(partiel, false),
        "type" => dans_la_langue(partiel, &noms_des_types(false), &noms_des_types(true)).into_iter().map(|n| n + " ").collect(),
        "commande" if partiel.is_empty() => COMMANDES.iter().map(|k| format!("{} ", k.nom())).collect(),
        "commande" => candidats_commande(partiel, false),
        "langue" => commencent(&["fr".into(), "en".into()], partiel).into_iter().map(|n| n + " ").collect(),
        _ => Vec::new(),
    };
    if let Some(k) = commande {
        let plus: Vec<String> = k.mots().iter().map(|s| s.to_string()).collect();
        res.extend(commencent(&plus, partiel).into_iter().map(|m| m + " "));
    }
    res
}

pub fn prefixe_commun(mots: &[String]) -> String {
    let Some(premier) = mots.first() else { return String::new() };
    let mut debut: Vec<char> = premier.chars().collect();
    for m in &mots[1..] {
        let m: Vec<char> = m.chars().collect();
        while !m.starts_with(&debut) {
            debut.pop();
        }
    }
    debut.into_iter().collect()
}

/// Alt+123 = { quand le terminal envoie Alt+1 comme Échap puis 1 (SSH, un
/// autre Linux) : la même table que grenos-alt-codes.
pub fn caractere_alt(chiffres: &str) -> Option<char> {
    crate::alt_codes::caractere(chiffres, if fr() { crate::alt_codes::Oem::Cp850 } else { crate::alt_codes::Oem::Cp437 })
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn decoupe_et_prefixe() {
        assert_eq!(decouper("lire l'été.txt"), ["lire", "l'été.txt"]);
        assert_eq!(decouper("lire \"Mes photos\" a\\ b"), ["lire", "Mes photos", "a b"]);
        let (j, fin) = jetons("lire \"Mes");
        assert!(j[1].3 && !fin && j[1].2 == Some('"'));
        assert_eq!(prefixe_commun(&["créer".into(), "crème".into()]), "cr");
        assert_eq!(normal("Téléchargements"), "telechargements");
    }

    #[test]
    fn commandes_dans_la_langue() {
        regler_langue(true);
        assert_eq!(Contexte::new("cr").candidats, ["creer "]);
        assert_eq!(&Contexte::new("c").candidats[..2], ["citer ", "creer "]);
        assert_eq!(Contexte::new("crea").candidats, ["create "]);
        assert_eq!(Contexte::new("creer ").modele, "<type> <nom>");
        assert_eq!(Contexte::new("creer py").candidats, ["python "]);
        assert!(Contexte::new("creer python ").candidats.is_empty());
        assert_eq!(caractere_alt("123"), Some('{'));
    }
}
