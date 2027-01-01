// Ce que la règle polkit de grenOS donne, et à qui (1er janvier 2027). La vraie
// règle, dans un faux polkit : elle est en JavaScript, on l'exécute telle quelle.
//   node linux/tools/essai-polkit.mjs
import { readFileSync } from "node:fs";
import vm from "node:vm";

const regle = new URL("../config/includes.chroot/etc/polkit-1/rules.d/49-grenos-administration.rules", import.meta.url);
const regles = [];
vm.runInNewContext(readFileSync(regle, "utf8"), {
  polkit: { Result: { YES: "oui", NOT_HANDLED: undefined }, addRule: (f) => regles.push(f) },
});
// Comme polkit : la première règle qui répond décide ; sinon, il demande.
const demander = (id, groupes, { local = true, active = true, ...champs } = {}) => {
  const action = { id, lookup: (c) => champs[c] };
  const sujet = { local, active, isInGroup: (g) => groupes.includes(g) };
  for (const f of regles) { const r = f(action, sujet); if (r !== undefined) return r; }
  return "demande";
};

const PROTEGE = ["sudo"], CLE = ["sudo", "grenos-cle"], PASSAGE = ["sudo", "grenos-sans-mdp"];
const U = "org.freedesktop.systemd1.manage-units";
const DANGERS = ["org.freedesktop.systemd1.manage-unit-files", "org.freedesktop.systemd1.reload-daemon", "org.freedesktop.systemd1.set-environment",
  "org.freedesktop.policykit.exec", "org.freedesktop.packagekit.package-install", "org.freedesktop.accounts.user-administration",
  "org.freedesktop.udisks2.modify-system-configuration", "fr.grenos.installation", "fr.grenos.cle-securite", "in.teejeetech.pkexec.timeshift-demain"];
const MONTER = "org.freedesktop.udisks2.filesystem-mount-system";
let cas = 0, fautes = 0;
const juste = (nom, attendu, obtenu) => {
  cas++;
  if (attendu !== obtenu) fautes++;
  console.log(`  [${attendu === obtenu ? "ok" : "FAUTE"}] ${nom}${attendu === obtenu ? "" : ` : attendu ${attendu}, obtenu ${obtenu}`}`);
};

console.log("Un compte avec mot de passe : polkit demande toujours");
for (const id of [...DANGERS, MONTER, "fr.grenos.compte", "org.gnome.gparted", "org.freedesktop.Flatpak.configure-remote", "org.freedesktop.timedate1.set-time"]) {
  juste(id, "demande", demander(id, PROTEGE));
}
juste("systemd-run (une unité inventée)", "demande", demander(U, PROTEGE, { unit: "run-r1.service", verb: "start" }));
juste("vérifier les mises à jour, sans rien taper", "oui", demander(U, PROTEGE, { unit: "grenos-maj-verif.service", verb: "start" }));
juste("mais pas l'arrêter", "demande", demander(U, PROTEGE, { unit: "grenos-maj-verif.service", verb: "stop" }));
juste("ni à distance", "demande", demander(U, PROTEGE, { unit: "grenos-maj-verif.service", verb: "start", local: false }));

console.log("Une machine d'avant, sans mot de passe : créer le sien, et guère plus");
juste("créer le mot de passe", "oui", demander("fr.grenos.compte", PASSAGE));
juste("ouvrir un disque interne", "oui", demander(MONTER, PASSAGE));
juste("retrouver un écran lisible", "oui", demander(U, PASSAGE, { unit: "grenos-affichage-reessayer.service", verb: "start" }));
for (const id of [...DANGERS, "org.gnome.gparted", "org.freedesktop.udisks2.modify-device-system", "com.ubuntu.pkexec.gufw", "in.teejeetech.pkexec.timeshift-gtk"]) {
  juste(id, "demande", demander(id, PASSAGE));
}
juste("systemd-run", "demande", demander(U, PASSAGE, { unit: "run-r1.service", verb: "start" }));
juste("une session distante n'a rien", "demande", demander("fr.grenos.compte", PASSAGE, { local: false }));

console.log("La clé d'essai : installer et réparer");
for (const id of ["com.github.calamares.calamares.pkexec.run", MONTER, "org.gnome.gparted", "in.teejeetech.pkexec.timeshift-gtk", "in.teejeetech.pkexec.timeshift", "org.freedesktop.timedate1.set-timezone"]) {
  juste(id, "oui", demander(id, CLE));
}
for (const id of DANGERS) juste(id, "demande", demander(id, CLE));
juste("systemd-run", "demande", demander(U, CLE, { unit: "run-r1.service", verb: "start" }));
juste("une unité sans nom", "demande", demander(U, CLE));
juste("arrière-plan : rien", "demande", demander(MONTER, CLE, { active: false }));
juste("un compte qui n'administre pas", "demande", demander(MONTER, ["grenos-cle"]));

console.log(`${cas} cas, ${fautes} faute(s)`);
process.exit(fautes ? 1 : 0);
