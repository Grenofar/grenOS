//! /usr/bin/gren — voir src/gren.rs.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(outils::gren::principal(&args));
}
