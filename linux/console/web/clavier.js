// grenOS Console — le clavier virtuel, pensé pour la manette et le français.
//
// AZERTY, comme le clavier du PC, et une deuxième page pour les accents et
// la ponctuation française (é è ê à ç ù œ « » …), d'un seul bouton : RB.
// La manette ne cherche jamais une touche loin : chaque geste fréquent a
// son bouton.
//   A  taper la touche choisie      B  fermer
//   X  effacer                       Y  espace
//   LB majuscule (deux fois : verrouillée)   RB accents
//   Menu (☰)  valider
// Au vrai clavier, on tape directement ; Entrée valide ce qu'on a tapé.
"use strict";
(function () {
  const { el } = window.dessin;

  const MAJ = { special: "maj", texte: "Maj", bouton: "lb" };
  const EFFACER = { special: "effacer", texte: "Effacer", bouton: "x" };
  const ESPACE = { special: "espace", texte: "Espace", bouton: "y", large: 4 };
  const OK = { special: "ok", texte: "OK", bouton: "menu", large: 2 };
  const ACCENTS = { special: "page", texte: "àé ?!", bouton: "rb", large: 2 };
  const SIGNES = { special: "page", texte: "# + %", bouton: "rb", large: 2 };
  const ABC = { special: "page", texte: "abc", bouton: "rb", large: 2 };
  const CHIFFRES = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"];

  const PAGES = {
    lettres: [
      CHIFFRES,
      ["a", "z", "e", "r", "t", "y", "u", "i", "o", "p"],
      ["q", "s", "d", "f", "g", "h", "j", "k", "l", "m"],
      [MAJ, "w", "x", "c", "v", "b", "n", "'", "-", EFFACER],
      [ACCENTS, ",", ESPACE, ".", OK],
    ],
    accents: [
      CHIFFRES,
      ["é", "è", "ê", "ë", "à", "â", "ä", "ç", "ù", "û"],
      ["î", "ï", "ô", "ö", "œ", "æ", "ü", "ÿ", "«", "»"],
      [MAJ, "@", "&", "!", "?", ":", ";", "(", ")", EFFACER],
      [SIGNES, "\u00a0", ESPACE, "€", OK],
    ],
    // De quoi écrire n'importe quel mot de passe.
    signes: [
      CHIFFRES,
      ["#", "$", "%", "*", "+", "=", "/", "\\", "_", "|"],
      ["<", ">", "[", "]", "{", "}", "~", "^", "`", "\""],
      [MAJ, "@", "&", "!", "?", "§", "£", "µ", "°", EFFACER],
      [ABC, "²", ESPACE, "¨", OK],
    ],
  };
  // « \u00a0 » : l'espace insécable d'avant « ? ! : ; » et dans « « … » ».

  let etat = null; // { valeur, page, maj: 0|1|2, options, couche, champ, grille } ; options.secret : un mot de passe

  function rendreTouche(t, r, c) {
    const special = typeof t === "object";
    const cle = `${r}-${c}`;
    let texte = special ? t.texte : t;
    if (!special && etat.maj) texte = texte.toLocaleUpperCase("fr");
    if (t === "\u00a0") texte = "insécable";
    const b = el(`button.touche${special ? ".speciale" : ""}`, {
      type: "button", "data-f": "", "data-cle": cle,
      style: special && t.large ? `grid-column: span ${t.large}` : null,
      "aria-pressed": special && t.special === "maj" ? String(etat.maj > 0) : null,
      onclick: () => appuyer(t),
    }, special ? [el("span", texte), el("i.picto", { "data-bouton": t.bouton })] : el("span", texte));
    if (special && t.special === "maj" && etat.maj === 2) b.classList.add("verrou");
    return b;
  }

  function dessiner(cleFocus) {
    const page = PAGES[etat.page];
    etat.grille.replaceChildren(...page.flatMap((rang, r) => rang.map((t, c) => rendreTouche(t, r, c))));
    afficher();
    window.focus2.retrouver(cleFocus || "1-0");
  }

  function afficher() {
    // Un mot de passe : des ronds, et la dernière lettre un instant.
    const v = etat.valeur;
    const secret = etat.options.secret;
    const lettres = [...v];
    const vu = !secret ? v : "•".repeat(Math.max(0, lettres.length - 1)) + (etat.montree ? lettres[lettres.length - 1] || "" : lettres.length ? "•" : "");
    etat.champ.replaceChildren(
      v ? el("span.texte", vu.replace(/ /g, "\u00a0")) : el(`span.indice${etat.options.alerte ? ".alerte" : ""}`, etat.options.indice || ""),
      el("span.curseur"));
    if (etat.options.surChange) etat.options.surChange(v);
  }

  function inserer(s) {
    if (etat.valeur.length >= (etat.options.max || 60)) { window.entree.vibrer(80, 0.6); return; }
    etat.valeur += s;
    if (etat.options.secret) {
      const e = etat;
      clearTimeout(e.cache);
      e.montree = true;
      e.cache = setTimeout(() => { e.montree = false; if (etat === e) afficher(); }, 700);
    }
    if (etat.maj === 1 && /\p{L}/u.test(s)) { etat.maj = 0; dessiner(window.focus2.actuel && window.focus2.actuel.dataset.cle); return; }
    afficher();
  }

  function appuyer(t) {
    if (typeof t !== "object") {
      inserer(etat.maj ? t.toLocaleUpperCase("fr") : t);
      return;
    }
    const ici = window.focus2.actuel && window.focus2.actuel.dataset.cle;
    switch (t.special) {
      case "maj": etat.maj = (etat.maj + 1) % 3; dessiner(ici); break;
      case "page": { const p = Object.keys(PAGES); etat.page = p[(p.indexOf(etat.page) + 1) % p.length]; dessiner(ici); break; }
      case "effacer": etat.montree = false; etat.valeur = [...etat.valeur].slice(0, -1).join(""); afficher(); break;
      case "espace": inserer(" "); break;
      case "ok": valider(); break;
    }
  }

  function trouver(special) {
    for (const rang of PAGES[etat.page]) for (const t of rang) if (typeof t === "object" && t.special === special) return t;
    return null;
  }

  // Un bouton de la manette qui vaut une touche : la touche s'illumine un
  // instant, pour qu'on apprenne où elle est.
  function eclair(special) {
    const t = trouver(special);
    if (!t) return;
    const r = PAGES[etat.page].findIndex((rang) => rang.includes(t));
    const n = etat.grille.querySelector(`[data-cle="${r}-${PAGES[etat.page][r].indexOf(t)}"]`);
    if (n) { n.classList.remove("eclair"); void n.offsetWidth; n.classList.add("eclair"); }
    appuyer(t);
  }

  function geste(nom) {
    if (!etat) return false;
    switch (nom) {
      case "haut": case "bas": case "gauche": case "droite": window.focus2.deplacer(nom); break;
      case "a": if (window.focus2.actuel) window.focus2.actuel.click(); break;
      case "b": fermer(); break;
      case "x": eclair("effacer"); break;
      case "y": eclair("espace"); break;
      case "lb": eclair("maj"); break;
      case "rb": eclair("page"); break;
      case "menu": case "rt": valider(); break;
      // Le bouton Xbox marche partout : il ferme le clavier, puis ouvre le menu.
      // Pas à la connexion : on y rallume sa manette avec, au milieu du mot de passe.
      case "guide": if (etat.options.sansGuide) break; fermer(); return false;
      default: break;
    }
    return true; // le clavier ouvert prend tout
  }

  let tapePhysique = false;
  window.saisieClavier = function (e) {
    if (!etat) return false;
    if (e.key === "Backspace") { appuyer(EFFACER); return true; }
    if (e.key === "Enter" && tapePhysique) { valider(); return true; }
    if (e.key.length === 1 && e.key !== " " ) { tapePhysique = true; inserer(e.key); return true; }
    if (e.key === " " && tapePhysique) { inserer(" "); return true; }
    if (e.key.startsWith("Arrow")) tapePhysique = false;
    return false;
  };

  function valider() {
    const { options, valeur } = etat;
    fermer(true);
    if (options.surValider) options.surValider(valeur);
  }

  let desabonner = null;
  function fermer(valide) {
    if (!etat) return;
    const { couche, options, retour } = etat;
    couche.classList.add("sortie");
    setTimeout(() => couche.remove(), 180);
    couche.hidden = true;
    etat = null;
    tapePhysique = false;
    if (desabonner) { desabonner(); desabonner = null; }
    // Le cadre revient où il était : resté sur une touche partie, il repartait
    // du début de la page, et les Réglages changeaient de partie.
    if (retour && document.body.contains(retour)) window.focus2.poser(retour, { defiler: false });
    if (!valide && options.surFermer) options.surFermer();
  }

  window.clavier = {
    get ouvert() { return !!etat; },
    /** options : { titre, valeur, indice, max, depart, surChange, surValider, surFermer } */
    ouvrir(options = {}) {
      if (etat) fermer();
      const champ = el("div.clavier-champ", { "aria-live": "polite" });
      const grille = el("div.clavier-grille");
      const couche = el("div.couche.clavier", { role: "dialog", "aria-label": options.titre || "Clavier" },
        el("div.clavier-panneau",
          el("div.clavier-tete", el("b", options.titre || "Écrire"), champ),
          grille,
          el("div.clavier-aide",
            el("span", el("i.picto", { "data-bouton": "a" }), "Taper"),
            el("span", el("i.picto", { "data-bouton": "x" }), "Effacer"),
            el("span", el("i.picto", { "data-bouton": "y" }), "Espace"),
            el("span", el("i.picto", { "data-bouton": "lb" }), "Majuscule"),
            el("span", el("i.picto", { "data-bouton": "rb" }), "Accents"),
            el("span", el("i.picto", { "data-bouton": "menu" }), "Valider"),
            el("span", el("i.picto", { "data-bouton": "b" }), "Fermer"))));
      document.body.append(couche);
      etat = { valeur: options.valeur || "", page: "lettres", maj: 0, options, couche, champ, grille, retour: window.focus2.actuel };
      desabonner = window.entree.ecouter(geste);
      dessiner(options.depart || "1-0");
    },
    fermer,
  };
})();
