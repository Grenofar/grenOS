//! /usr/bin/grenget — voir src/grenget.rs.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(outils::grenget::principal(&args));
}
