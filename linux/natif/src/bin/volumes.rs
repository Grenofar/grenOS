//! /usr/lib/grenos/grenos-volumes — ce que l'explorateur voit des disques
//! (9 décembre ; avant, du Python dans grenos-session). On interroge le MÊME
//! objet que l'explorateur, `Gio.VolumeMonitor`, dans la MÊME session — pas
//! `lsblk`, qui répond toujours oui et ne prouve rien du chemin emprunté.
//! Une ligne : « 2 disque(s), 3 volume(s) : Windows (interne), … ».
use gtk::gio;
use gtk::gio::prelude::*;
use gtk::glib;

fn main() {
    let vm = gio::VolumeMonitor::get();
    let ctx = glib::MainContext::default();
    for _ in 0..200 {
        if !ctx.pending() {
            break;
        }
        ctx.iteration(false);
    }
    let volumes = vm.volumes();
    let disques = vm.connected_drives();
    let noms: Vec<String> = volumes.iter().map(|v| {
        let genre = if v.drive().is_some_and(|d| d.is_removable()) { "amovible" } else { "interne" };
        format!("{} ({genre})", v.name())
    }).collect();
    println!("{} disque(s), {} volume(s) : {}", disques.len(), volumes.len(), if noms.is_empty() { "aucun".into() } else { noms.join(", ") });
}
