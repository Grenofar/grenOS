// grenOS Console — le petit clavier, par-dessus une application.
//
// Un clic dans un champ de texte (ou Y) l'ouvre en bas de l'écran. Il ne
// prend jamais le focus : chaque lettre part tout de suite dans le champ,
// comme sur un téléphone (Rust la tape, pointeur.rs). La manette arrive donc
// de Rust, par « clavier-geste », et pas par l'API Gamepad.
//   croix / stick  choisir la lettre    A  taper      B  fermer
//   X  effacer   Y  espace   LB  majuscule   RB  accents   ☰  Entrée
"use strict";
(function () {
  const { pont } = window;
  const racine = document.getElementById("clavier");
  const S = (special, texte, bouton, large = 1, dit = texte) => ({ special, texte, bouton, large, dit });
  const PAGES = {
    lettres: [
      [..."1234567890"], [..."azertyuiop"], [..."qsdfghjklm"],
      [S("maj", "⇧", "LB", 1, "Majuscule"), ..."wxcvbn'", "@", S("effacer", "⌫", "X", 1, "Effacer")],
      [S("page", "éà!", "RB", 2, "Accents et signes"), ",", S("espace", "Espace", "Y", 4), ".", S("entree", "OK", "☰", 2, "Valider")],
    ],
    accents: [
      [..."éèêëàâçùûô"], [..."îïöüœæäÿ«»"], [..."-_/:;!?()\""],
      [S("maj", "⇧", "LB", 1, "Majuscule"), ..."#&+=%*", "€", "@", S("effacer", "⌫", "X", 1, "Effacer")],
      [S("page", "abc", "RB", 2, "Lettres"), ",", S("espace", "Espace", "Y", 4), ".", S("entree", "OK", "☰", 2, "Valider")],
    ],
  };
  let page = "lettres", maj = 0, r = 1, c = 0; // maj : 0 non, 1 une lettre, 2 verrouillée

  // La place d'une touche, en colonnes (les touches larges en prennent plusieurs).
  const debut = (rang, i) => rang.slice(0, i).reduce((n, t) => n + (t.large || 1), 0);

  function dessiner() {
    const prefs = (() => { try { return JSON.parse(localStorage.getItem("console.confort")) || {}; } catch { return {}; } })();
    document.documentElement.dataset.contraste = prefs.contraste ? "fort" : "normal";
    document.documentElement.dataset.cadre = prefs.cadre || "bleu";
    racine.replaceChildren(...PAGES[page].flatMap((rang, y) => rang.map((t, x) => {
      const b = document.createElement("button");
      b.type = "button";
      b.tabIndex = -1;
      const lettre = typeof t === "string";
      b.className = `touche${lettre ? "" : " speciale"}${y === r && x === c ? " f" : ""}${t.special === "maj" && maj ? " active" : ""}`;
      b.style.gridColumn = `span ${t.large || 1}`;
      b.textContent = lettre ? (maj ? t.toLocaleUpperCase("fr") : t) : t.texte;
      if (!lettre) {
        b.setAttribute("aria-label", t.dit);
        const p = document.createElement("i");
        p.textContent = t.bouton;
        p.dataset.bouton = t.bouton;
        b.append(p);
      }
      b.addEventListener("click", () => { r = y; c = x; appuyer(t); });
      return b;
    })));
  }

  const appeler = (commande, args) => pont.appeler(commande, args).catch(() => {});

  function appuyer(t) {
    if (typeof t === "string") {
      appeler("console_clavier_texte", { texte: maj ? t.toLocaleUpperCase("fr") : t });
      if (maj === 1) maj = 0;
    } else if (t.special === "maj") maj = (maj + 1) % 3;
    else if (t.special === "page") { page = page === "lettres" ? "accents" : "lettres"; c = Math.min(c, PAGES[page][r].length - 1); }
    else if (t.special === "espace") appeler("console_clavier_texte", { texte: " " });
    else if (t.special === "effacer") appeler("console_clavier_touche", { touche: "effacer" });
    else if (t.special === "entree") { appeler("console_clavier_touche", { touche: "entree" }); appeler("console_clavier_fermer"); }
    dessiner();
  }

  function aller(dy, dx) {
    const rangs = PAGES[page];
    if (dx) c = (c + dx + rangs[r].length) % rangs[r].length;
    if (dy) {
      const milieu = debut(rangs[r], c) + (rangs[r][c].large || 1) / 2;
      r = (r + dy + rangs.length) % rangs.length;
      // La touche juste au-dessus ou au-dessous, même sous la barre d'espace.
      c = rangs[r].reduce((m, t, i) => {
        const e = (j) => Math.abs(debut(rangs[r], j) + (rangs[r][j].large || 1) / 2 - milieu);
        return e(i) < e(m) ? i : m;
      }, 0);
    }
    dessiner();
  }

  const special = (nom) => PAGES[page].flat().find((t) => t.special === nom);
  function geste(nom) {
    switch (nom) {
      case "haut": aller(-1, 0); break;
      case "bas": aller(1, 0); break;
      case "gauche": aller(0, -1); break;
      case "droite": aller(0, 1); break;
      case "a": {
        appuyer(PAGES[page][r][c]);
        const n = racine.querySelector(".f");
        if (n) n.classList.add("appui");
        break;
      }
      case "b": appeler("console_clavier_fermer"); break;
      case "x": appuyer(special("effacer")); break;
      case "y": appuyer(special("espace")); break;
      case "lb": appuyer(special("maj")); break;
      case "rb": appuyer(special("page")); break;
      case "menu": appuyer(special("entree")); break;
    }
  }
  pont.ecouter("clavier-geste", geste);
  pont.ecouter("clavier-ouvert", () => { page = "lettres"; maj = 0; r = 1; c = 0; dessiner(); });
  window.petitClavier = { geste, etat: () => ({ page, maj, r, c }) }; // pour les essais
  dessiner();
})();
