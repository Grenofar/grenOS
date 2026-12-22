// grenOS Console — se connecter à la manette.
//
// Un compte, son mot de passe au clavier virtuel, et c'est tout. Au vrai
// clavier, on tape directement. Rust (connexion.rs) parle à LightDM.
"use strict";
(function () {
  const { el, icone, picto } = window.dessin;
  const { pont, entree, focus2, clavier } = window;

  const D = {};
  let etat = { comptes: [], choisi: null, veille: false, eteindre: false };
  let courant = null; // le compte dont on demande le mot de passe
  let occupe = false;

  function heure() {
    const d = new Date();
    D.heure.textContent = d.toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" });
    D.date.textContent = d.toLocaleDateString("fr-FR", { weekday: "long", day: "numeric", month: "long" });
  }

  function dire(texte, refus = false) {
    D.mot.textContent = texte;
    D.mot.classList.toggle("refus", refus);
  }

  async function essayer(compte, mot) {
    occupe = true;
    dire("Un instant…");
    try { await pont.appeler("connexion_essayer", { compte: compte.nom, mot }); }
    catch (e) { occupe = false; dire(String(e.message || e), true); demander(compte, String(e.message || e)); }
  }

  // Le clavier recouvre la ligne du dessous : un refus s'écrit dans son champ,
  // là où on regarde.
  function demander(compte, refus = "") {
    courant = compte;
    clavier.ouvrir({
      titre: `Mot de passe de ${compte.affiche}`, indice: refus || "Ton mot de passe", alerte: !!refus, max: 128, secret: true,
      surValider: (v) => essayer(compte, v),
      surFermer: () => { courant = null; dire("Choisis ton compte."); focus2.retrouver(`compte-${compte.nom}`); },
    });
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
  pont.ecouter("console-geste", (nom) => { if (!entree.manettes.length) entree.injecter(nom); });

  pont.ecouter("connexion-question", (texte) => {
    occupe = false;
    dire(texte);
    clavier.ouvrir({ titre: texte, max: 128, secret: true, surValider: (v) => { occupe = true; pont.appeler("connexion_repondre", { mot: v }); }, surFermer: () => dire("Choisis ton compte.") });
  });
  pont.ecouter("connexion-message", (texte) => { if (texte) dire(texte); });
  pont.ecouter("connexion-refusee", () => {
    occupe = false;
    entree.vibrer(180, 0.7);
    dire("Mot de passe incorrect. Réessaie.", true);
    if (courant) demander(courant, "Mot de passe incorrect. Réessaie.");
  });
  // Le même chargement que celui qui suit : on ne voit pas la couture.
  pont.ecouter("connexion-ouverte", () => {
    document.body.append(el("div.ouverture", el("div.lancement-centre", el("div.roue"), el("h2", "Chargement de grenOS Console…"))));
  });

  (async function () {
    etat = await pont.appeler("connexion_etat", {});
    dessiner();
    const c = etat.comptes.find((x) => x.nom === etat.choisi) || (etat.comptes.length === 1 ? etat.comptes[0] : null);
    focus2.retrouver(c ? `compte-${c.nom}` : `compte-${(etat.comptes[0] || {}).nom}`);
    // Un seul compte, ou celui de la dernière fois : le clavier est déjà là.
    if (c) demander(c);
  })();
})();
