// grenOS Console — se connecter à la manette.
//
// Un compte, son mot de passe au clavier virtuel, et c'est tout. Au vrai
// clavier, on tape directement. Rust (connexion.rs) parle à LightDM.
"use strict";
(function () {
  const { el, icone, picto } = dessin;
  const { pont, entree, focus2, clavier } = window;

  const D = {};
  let etat = { comptes: [], choisi: null, veille: false, eteindre: false };
  let courant = null; // le compte dont on demande le mot de passe
  let occupe = false;
  let calque = null; // le chargement, posé dès OK
  let message = ""; // ce que le système a dit pendant l'attente

  function heure() {
    const d = new Date();
    D.heure.textContent = d.toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" });
    D.date.textContent = d.toLocaleDateString("fr-FR", { weekday: "long", day: "numeric", month: "long" });
  }

  function dire(texte, refus = false) {
    D.mot.textContent = texte;
    D.mot.classList.toggle("refus", refus);
  }

  // Dès OK, le même chargement que celui qui suit (chargement.rs) : on ne voit
  // pas la couture. LightDM arrête cet écran sans prévenir.
  function charger() {
    occupe = true;
    message = "";
    if (calque) return;
    calque = el("div.ouverture", el("div.lancement-centre", dessin.anneau(), el("h2", "Chargement de grenOS Console…")));
    document.body.append(calque);
  }

  function lever() {
    occupe = false;
    if (calque) calque.remove();
    calque = null;
  }

  function refuser(texte) {
    lever();
    entree.vibrer(180, 0.7);
    dire(texte, true);
    if (courant) demander(courant, texte);
  }

  async function envoyer(commande, args) {
    if (occupe) return;
    charger();
    try { await pont.appeler(commande, args); }
    catch (e) { refuser(String(e.message || e)); }
  }

  // Le clavier recouvre la ligne du dessous : un refus s'écrit dans son champ,
  // là où on regarde.
  function demander(compte, refus = "") {
    // Déjà ouvert : fermé sans « surFermer », qui oublierait le compte.
    clavier.fermer(true);
    courant = compte;
    clavier.ouvrir({
      titre: `Mot de passe de ${compte.affiche}`, indice: refus || "Ton mot de passe", alerte: !!refus, max: 128, secret: true, sansGuide: true,
      surValider: (mot) => envoyer("connexion_essayer", { compte: compte.nom, mot }),
      surFermer: choisir,
    });
  }

  function choisir() {
    const cle = courant && `compte-${courant.nom}`;
    courant = null;
    dire("Choisis ton compte.");
    focus2.retrouver(cle);
  }

  async function alimentation(geste) {
    try { await pont.appeler("connexion_alimentation", { geste }); }
    catch (e) { dire(String(e.message || e), true); }
  }

  function dessiner() {
    D.heure = el("div.heure-grande");
    D.date = el("div.date");
    D.mot = el("div.mot", { "aria-live": "assertive" }, "Choisis ton compte.");
    document.body.append(el("main.connexion",
      el("div.marque", icone("manette"), el("b", "grenOS")), D.heure, D.date,
      el("div.comptes", { "data-groupe": "comptes" }, ...etat.comptes.map((c) => el("button.compte", { type: "button", "data-f": "", "data-cle": `compte-${c.nom}`, onclick: () => { if (!occupe) demander(c); } },
        el("span.rond", { "aria-hidden": "true" }, c.affiche.slice(0, 1).toUpperCase()), el("span", c.affiche), c.ouvert ? el("small", "Session ouverte") : null))),
      D.mot),
      el("div.alimentation", { "data-groupe": "alimentation" },
        etat.veille ? el("button", { type: "button", "data-f": "", "data-cle": "veille", onclick: () => alimentation("veille") }, icone("lune"), "Veille") : null,
        etat.eteindre ? el("button", { type: "button", "data-f": "", "data-cle": "eteindre", onclick: () => alimentation("eteindre") }, icone("eteindre"), "Éteindre") : null),
      el("div.connexion-aide", el("span", picto("croix"), "Se déplacer"), el("span", picto("a"), "Choisir")));
    heure();
    setInterval(heure, 5000);
  }

  entree.ecouter((nom) => {
    if (occupe) return true;
    if (["haut", "bas", "gauche", "droite"].includes(nom)) { focus2.deplacer(nom); return true; }
    if (nom === "a" || nom === "menu") { if (focus2.actuel) focus2.actuel.click(); return true; }
    return true;
  });
  entree.brancher(pont);

  // Une question de plus (mot de passe à changer…).
  pont.ecouter("connexion-question", (texte) => {
    const indice = message;
    lever();
    dire(texte);
    clavier.fermer(true);
    clavier.ouvrir({
      titre: texte, indice, max: 128, secret: true, sansGuide: true,
      surValider: (mot) => envoyer("connexion_repondre", { mot }),
      surFermer: choisir,
    });
  });
  pont.ecouter("connexion-message", (texte) => { if (texte) { message = texte; dire(texte); } });
  pont.ecouter("connexion-refusee", (raison) => refuser(raison || message || "Mot de passe incorrect. Réessaie."));
  pont.ecouter("connexion-ouverte", () => { clavier.fermer(true); charger(); });

  (async function () {
    etat = await pont.appeler("connexion_etat", {});
    dessiner();
    const c = etat.comptes.find((x) => x.nom === etat.choisi) || (etat.comptes.length === 1 ? etat.comptes[0] : null);
    focus2.retrouver(c ? `compte-${c.nom}` : `compte-${(etat.comptes[0] || {}).nom}`);
    // Un seul compte, ou celui de la dernière fois : le clavier est déjà là.
    if (c) demander(c);
    // Sans ce mot, l'écran de connexion de grenOS prend la place (connexion.rs).
    pont.appeler("connexion_prete").catch(() => {});
  })();
})();
