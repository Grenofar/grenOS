fn main() {
    // Le catalogue de GrenLaunch est lu par lance.rs (include_str!) : le
    // binaire se refait quand il change.
    println!("cargo:rerun-if-changed=../../config/includes.chroot/usr/share/grenos/jeux.json");
    println!("cargo:rerun-if-changed=../web");
    tauri_build::build()
}
