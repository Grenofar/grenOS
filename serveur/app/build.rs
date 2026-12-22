fn main() {
    println!("cargo:rerun-if-changed=web");
    println!("cargo:rerun-if-env-changed=GRENSERVEUR_EXE");
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
        // Sous Windows, un seul fichier à télécharger : le programme en ligne
        // de commande voyage dans l'application.
        let exe = std::env::var("GRENSERVEUR_EXE").expect("GRENSERVEUR_EXE : le chemin de grenserveur.exe, déjà compilé");
        println!("cargo:rustc-env=GRENSERVEUR_EXE={exe}");
    }
    tauri_build::build();
}
