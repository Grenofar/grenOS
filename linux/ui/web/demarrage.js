// Une seule page HTML pour toutes les fenêtres : Rust dit laquelle par
// `window.GRENOS_PAGE` ; dans un navigateur, c'est l'ancre (#maj).
"use strict";
(function () {
  const PAGES = ["premier", "maj", "perf", "lance", "arret", "recuperation", "grenai", "agenda", "horloge", "fichiers", "reglages", "jeux", "grenplace", "hub", "taches", "connexions", "grenlink", "secours", "bienvenue", "installation", "preparer", "mot-de-passe"];
  // Dans l'aperçu, « #reglages:ecran » ouvre aussi l'onglet, comme Rust le
  // fait avec GRENOS_ONGLET (« grenos-ui reglages:ecran »).
  // « #reglages:applications:gimp.desktop » : tout ce qui suit la page est l'onglet.
  const h = location.hash.slice(1); const i = h.indexOf(":");
  const [ancre, onglet] = i < 0 ? [h, ""] : [h.slice(0, i), h.slice(i + 1)];
  let page = window.GRENOS_PAGE || ancre || "premier";
  if (!PAGES.includes(page)) page = "premier";
  if (!window.GRENOS_PAGE && onglet) window.GRENOS_ONGLET = onglet;
  document.body.dataset.page = page;
  const s = document.createElement("script");
  s.src = page + ".js";
  document.body.appendChild(s);
})();
