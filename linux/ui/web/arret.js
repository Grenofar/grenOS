// Fin de session : trois à six gestes, aucun déclenché par erreur.
//
// Échap ou « Annuler » ferment. Éteindre est le seul bouton rouge. La page ne
// connaît que des CLÉS ; c'est Rust (arret.rs) qui sait ce qu'elles lancent,
// et qui refuse un geste qu'il n'a pas proposé.
//
// LES TOUCHES D'ACCÈS (18 novembre), comme le menu d'alimentation de Windows :
// une lettre par geste, montrée sur sa ligne — V pour la veille, R pour
// redémarrer… On a ouvert cette fenêtre exprès ; une lettre y est un choix,
// pas un accident. Et c'est ce qui permet à la machine d'essai de mettre en
// veille sans viser un bouton à l'aveugle (todo J9).
//
// UN SEUL CHOIX À LA FOIS (10 décembre, Grenofar). Le geste choisi est
// surligné ; les flèches haut et bas le déplacent, la souris aussi en passant
// dessus, et Entrée le lance. Avant, deux marques se disputaient la liste :
// le petit cadre du focus (celui de Tab) restait sur un geste pendant que la
// souris en éclairait un autre. Il n'y en a plus qu'une.
"use strict";
(function () {
  const { api, el, svg, habiller, aurore, toast } = window.grenos;
  const LETTRES = { session: "f", veille: "v", redemarrer: "r", eteindre: "e", maj: "m" };
  const parLettre = {};
  let gestes = [];

  // Choisir un geste : la marque ET le focus (Entrée, Espace) vont dessus.
  function choisir(b) {
    if (!b) return;
    for (const g of gestes) g.classList.toggle("selection", g === b);
    if (document.activeElement !== b) b.focus({ preventScroll: true });
    b.scrollIntoView({ block: "nearest" });
  }

  function deplacer(sens) {
    const actifs = gestes.filter((b) => !b.disabled);
    if (!actifs.length) return;
    const i = actifs.findIndex((b) => b.classList.contains("selection"));
    const n = i < 0 ? (sens > 0 ? 0 : actifs.length - 1) : (i + sens + actifs.length) % actifs.length;
    choisir(actifs[n]);
  }

  // Après Alt+F4 sur le bureau, comme sous Windows : la fenêtre EST la
  // question « éteindre ? ». Sinon, le premier geste SANS danger : Entrée par
  // réflexe ne doit jamais éteindre la machine.
  function choixDeDepart(eteindre) {
    const liste = document.querySelector(".gestes");
    choisir(eteindre && liste.querySelector(".geste.danger") || liste.querySelector(".geste:not(.danger)"));
  }

  // Déjà ouverte (du menu) quand Alt+F4 la redemande : Rust ne recrée pas la
  // fenêtre, il passe l'onglet ici.
  window.grenosOnglet = (onglet) => {
    if (onglet !== "eteindre" || !gestes.length) return;
    document.querySelector(".page-arret h1").textContent = "Éteindre ?";
    document.querySelector(".page-arret .tete .note").textContent = "Entrée pour éteindre, Échap pour annuler.";
    choixDeDepart(true);
  };

  async function faire(geste, bouton) {
    for (const b of document.querySelectorAll(".geste")) b.disabled = true;
    bouton.classList.add("choisi");
    try {
      await api.appeler("arret_faire", { cle: geste.cle });
    } catch (e) {
      for (const b of document.querySelectorAll(".geste")) b.disabled = false;
      bouton.classList.remove("choisi");
      toast(String(e));
    }
  }

  function fermer() { api.appeler("fermer"); }

  (async function () {
    habiller(await api.appeler("apparence"));
    const vue = await api.appeler("arret_vue", { eteindre: window.GRENOS_ONGLET === "eteindre" });
    document.body.append(aurore());
    const liste = el("div.gestes");
    for (const g of vue.gestes) {
      const lettre = LETTRES[g.cle];
      const b = el(`button.geste${g.genre ? "." + g.genre : ""}`,
        el("span.pastille", svg(g.icone)),
        el("span.texte", el("strong", g.titre), el("small", g.note)),
        lettre ? el("kbd.touche", lettre.toUpperCase()) : null);
      b.addEventListener("click", () => faire(g, b));
      // La souris choisit en passant : `mousemove`, pas `mouseenter`, pour
      // qu'un geste resté sous un pointeur immobile ne reprenne pas le choix
      // à chaque flèche.
      b.addEventListener("mousemove", () => { if (!b.disabled && !b.classList.contains("selection")) choisir(b); });
      if (lettre) parLettre[lettre] = () => faire(g, b);
      gestes.push(b);
      liste.append(b);
    }
    document.body.append(el("div.page-arret",
      el("header.tete", el("div.logo", svg("eteindre")),
        el("div", el("h1", vue.entree_eteint ? "Éteindre ?" : "Fin de session"),
          el("small.note", vue.entree_eteint ? "Entrée pour éteindre, Échap pour annuler." : vue.adresse))),
      liste,
      el("button.bouton.discret.annuler", { onclick: fermer }, "Annuler")));
    // Après Alt+F4 (9 décembre), Éteindre est choisi, Entrée confirme, Échap
    // annule — et l'en-tête le dit, à la place de l'adresse (une ligne de
    // plus ferait déborder la fenêtre en 720p).
    choixDeDepart(vue.entree_eteint);
    // Tab reste possible : le choix suit le focus, et le quitte pour Annuler.
    document.addEventListener("focusin", (e) => {
      if (gestes.includes(e.target)) choisir(e.target);
      else for (const g of gestes) g.classList.remove("selection");
    });
    // La fenêtre reprend le clavier (Openbox lui rend le focus un instant
    // après, voir `insister_focus`) : le choix, lui, n'a pas bougé.
    window.addEventListener("focus", () => {
      const b = gestes.find((g) => g.classList.contains("selection"));
      if (b && document.activeElement !== b) b.focus({ preventScroll: true });
    });
    window.grenos.pret();
  })();

  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") { fermer(); return; }
    if (e.ctrlKey || e.altKey || e.metaKey) return;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      deplacer(e.key === "ArrowDown" ? 1 : -1);
      return;
    }
    if (e.key === "Home" || e.key === "End") {
      e.preventDefault();
      const actifs = gestes.filter((b) => !b.disabled);
      choisir(e.key === "Home" ? actifs[0] : actifs[actifs.length - 1]);
      return;
    }
    const action = parLettre[e.key.toLowerCase()];
    if (action) { e.preventDefault(); action(); }
  });
})();
