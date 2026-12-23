//! Une commande dans un vrai terminal, par le même chemin que l'application.
#![cfg(unix)]

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

struct Api(Child, ChildStdin, Receiver<Value>);

impl Api {
    fn neuve() -> Api {
        let mut e = Command::new(env!("CARGO_BIN_EXE_grenserveur")).arg("api").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let (tx, rx) = channel();
        let s = BufReader::new(e.stdout.take().unwrap());
        std::thread::spawn(move || s.lines().map_while(Result::ok).for_each(|l| { let _ = tx.send(serde_json::from_str(&l).unwrap()); }));
        let i = e.stdin.take().unwrap();
        Api(e, i, rx)
    }
    fn dire(&mut self, v: Value) {
        writeln!(self.1, "{v}").unwrap();
    }
    /// Tout ce qui arrive jusqu'à ce que `fin` soit vrai : (sortie, dernier message).
    fn lire(&self, fin: impl Fn(&Value, &str) -> bool) -> (String, Value) {
        let mut t = String::new();
        loop {
            let v = self.2.recv_timeout(Duration::from_secs(10)).unwrap_or_else(|_| panic!("plus rien après : {t:?}"));
            t.push_str(v["sortie"].as_str().unwrap_or(""));
            if fin(&v, &t) {
                return (t, v);
            }
        }
    }
}

impl Drop for Api {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn un_mot_de_passe_se_demande_et_ne_s_affiche_pas() {
    let mut a = Api::neuve();
    a.dire(json!({"id": 1, "op": "commande", "terminal": true, "colonnes": 132, "texte": "cd /usr; tty -s && stty size; read -rs -p 'Mot de passe : ' x </dev/tty; echo; read -r -p 'Nom : ' n; [ \"$x\" = été-secret ] && echo \"$n : juste\""}));
    let (avant, _) = a.lire(|v, _| v["secret"] == true);
    assert!(avant.contains("50 132\n"), "{avant:?}");
    a.dire(json!({"op": "entree", "cible": 1, "texte": "été-secret\n"}));
    let (t, _) = a.lire(|v, _| v["secret"] == false);
    assert!(!t.contains("secret"), "{t:?}");
    a.dire(json!({"op": "entree", "cible": 1, "texte": "lea\n"}));
    let (t, fin) = a.lire(|v, _| v.get("fin").is_some());
    // Le nom, lui, s'affiche : c'est le terminal qui le répète.
    assert!(t.contains("lea\n") && t.contains("lea : juste\n") && !t.contains("secret"), "{t:?}");
    assert_eq!((&fin["fin"], &fin["dossier"]), (&json!(0), &json!("/usr")));
}

#[test]
fn on_l_arrete_pendant_qu_il_attend_un_mot_de_passe() {
    let mut a = Api::neuve();
    a.dire(json!({"id": 5, "op": "commande", "terminal": true, "texte": "read -rs x"}));
    a.lire(|v, _| v["secret"] == true);
    a.dire(json!({"op": "arreter", "cible": 5}));
    let (_, fin) = a.lire(|v, _| v.get("fin").is_some());
    assert_ne!(fin["fin"], 0);
}

#[test]
fn sans_le_demander_rien_ne_change() {
    let mut a = Api::neuve();
    a.dire(json!({"id": 9, "op": "commande", "texte": "tty -s || echo sans; read x; echo \"lu $x\""}));
    a.dire(json!({"op": "entree", "cible": 9, "texte": "oui\n"}));
    std::thread::sleep(Duration::from_millis(300));
    a.dire(json!({"op": "entree", "cible": 9, "texte": "oui\n"}));
    let (t, v) = a.lire(|v, _| v.get("fin").is_some());
    assert_eq!((t.as_str(), &v["fin"]), ("sans\nlu oui\n", &json!(0)));
}
