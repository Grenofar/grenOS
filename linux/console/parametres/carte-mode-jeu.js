// grenOS Console — la carte « Mode jeu » de Paramètres. PRÉPARÉE, PAS BRANCHÉE.
//
// C'est le SEUL morceau de la Console qui sera livré avec grenOS de base : le
// jour où on la branche, cette fonction entre dans linux/ui/web/reglages.js,
// et les trois commandes ci-dessous dans linux/ui/src (un console.rs). Tout le
// reste (l'interface, la règle de réveil, l'assistant) vient du paquet
// grenos-console, téléchargé depuis GitHub au clic sur « Installer ».
//
// Les commandes Rust à écrire (rien d'autre ne touche au système) :
//
//  console_etat() -> { installe, version, disponible, demarrage }
//    `dpkg-query -W -f='${Status} ${Version}' grenos-console` pour l'état ;
//    la dernière version publiée par l'API des versions de GitHub :
//    https://api.github.com/repos/Grenofar/grenOS/releases — la plus récente
//    dont l'étiquette commence par « console-v » et qui porte
//    grenos-console_<v>_amd64.deb et SHA256SUMS. Rien n'est téléchargé ici.
//
//  console_installer()  (événements « installation », comme installer.rs)
//    1. télécharger le .deb et SHA256SUMS de cette version, UNIQUEMENT depuis
//       https://github.com/Grenofar/grenOS/releases/download/… (la redirection
//       de GitHub vers objects.githubusercontent.com est acceptée, rien
//       d'autre), dans ~/.cache/grenos/console/ ;
//    2. vérifier la somme SHA-256 ; refuser si elle ne correspond pas ;
//    3. `apt-get install -y ./grenos-console_<v>_amd64.deb` par la voie
//       privilégiée de grenOS (privilegie(), action polkit installation) ;
//    4. effacer le .deb téléchargé : il ne reste que le paquet installé.
//
//  console_desinstaller()
//    1. `apt-get purge -y grenos-console` (privilégié) : dpkg retire les
//       fichiers, le prerm rend aux ports USB leur réglage de réveil d'avant,
//       le postrm efface /run/grenos-console et /etc/grenos-console ;
//    2. côté utilisateur, effacer ce que la Console a pu laisser :
//       ~/.local/share/fr.grenos.console, ~/.cache/fr.grenos.console,
//       ~/.cache/grenos/console, ~/.config/grenos-console (la clé Steam) et
//       ~/.config/grenos/demarrage (le PC redémarre sur le bureau) ;
//    3. contrôle : `dpkg-query -W grenos-console` ne trouve plus rien, et aucun
//       de ces chemins n'existe. Sinon, le dire à la personne.
//
// Tant que la personne n'a rien cliqué : aucun appel réseau, aucun fichier.
// La carte ne demande même pas la dernière version à GitHub avant qu'on
// l'ouvre (le bouton « Voir s'il y a une mise à jour » le fait).
"use strict";

/* global el, svg, api, installer, toast */
async function carteModeJeu() {
  const etat = await api.appeler("console_etat", { enLigne: false });
  const corps = el("div.carte-corps");
  const carte = el("section.carte.mode-jeu",
    el("div.carte-tete", svg("manette"), el("div", el("h2", "Mode jeu (grenOS Console)"),
      el("p.note", "Une deuxième interface, façon console de salon, toute à la manette."))),
    corps);

  function dessiner(e) {
    if (!e.installe) {
      corps.replaceChildren(
        el("p", "Pas installé. Rien du mode jeu n'est sur ce PC : il ne prend ni place, ni mémoire, et rien ne démarre."),
        el("p.note", "« Installer » le télécharge depuis la page GitHub de grenOS (environ 2 Mo), puis l'installe. Une manette branchée en USB pourra alors réveiller le PC en veille."),
        el("div.actions", el("button.bouton.principal", { onclick: installerConsole }, svg("paquet"), "Installer grenOS Console")));
      return;
    }
    corps.replaceChildren(
      el("p", `Installé — version ${e.version}.`),
      // Le même choix que dans les Réglages de la Console (console_demarrage) :
      // ~/.config/grenos/demarrage, lu par grenos-session.
      el("div.choix-demarrage",
        el("span.note", "Au démarrage du PC, ouvrir :"),
        ...[["grenos", "Le bureau grenOS"], ["console", "grenOS Console"]].map(([cle, texte]) =>
          el("label", el("input", { type: "radio", name: "demarrage", checked: e.demarrage === cle,
            onchange: () => api.appeler("console_demarrage", { choix: cle }).catch((x) => toast(String(x))) }), texte))),
      el("div.actions",
        el("button.bouton", { onclick: async () => dessiner(await api.appeler("console_etat", { enLigne: true })) }, "Voir s'il y a une mise à jour"),
        e.disponible && e.disponible !== e.version ? el("button.bouton.principal", { onclick: installerConsole }, `Mettre à jour (${e.disponible})`) : null,
        el("button.bouton.danger", { onclick: desinstallerConsole }, "Désinstaller")));
  }

  async function installerConsole() {
    // Même fenêtre « Installation de … » que GrenPlace, source « github ».
    await installer({ nom: "grenOS Console", source: "github", identifiant: "grenos-console", depuis: "la page GitHub de grenOS" });
    dessiner(await api.appeler("console_etat", { enLigne: false }));
  }

  async function desinstallerConsole() {
    const ok = window.confirm([
      "Désinstaller grenOS Console ?",
      "",
      "Tout part : l'interface, la règle de réveil par la manette (les ports USB reprennent leur réglage d'avant) et ce que la Console a gardé dans ton dossier personnel.",
      "Tes jeux, Steam, Heroic et le lanceur Epic ne bougent pas.",
    ].join("\n"));
    if (!ok) return;
    try {
      await api.appeler("console_desinstaller");
      toast("grenOS Console est désinstallé : le PC est comme avant.");
    } catch (e) { toast(String(e)); }
    dessiner(await api.appeler("console_etat", { enLigne: false }));
  }

  dessiner(etat);
  return carte;
}
