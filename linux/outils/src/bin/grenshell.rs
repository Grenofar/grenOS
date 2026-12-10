//! /usr/bin/grenshell — voir src/grenshell/mod.rs.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(outils::grenshell::principal(&args));
}
