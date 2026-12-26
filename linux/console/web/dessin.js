// grenOS Console — dessiner : des éléments, des icônes, des jaquettes.
// Volontairement autonome (pas de commun.js) : la Console est un paquet à
// part, installé plus tard depuis GitHub, et ne doit pas casser si l'interface
// de grenOS change ses pages.
"use strict";
(function () {
  function el(selecteur, attributs, ...enfants) {
    const [balise, ...classes] = selecteur.split(".");
    const n = document.createElement(balise || "div");
    if (classes.length) n.className = classes.join(" ");
    if (attributs && (typeof attributs !== "object" || attributs instanceof Node || Array.isArray(attributs))) {
      enfants.unshift(attributs);
      attributs = null;
    }
    for (const [cle, valeur] of Object.entries(attributs || {})) {
      if (cle.startsWith("on")) n.addEventListener(cle.slice(2), valeur);
      else if (valeur !== false && valeur != null) n.setAttribute(cle, valeur === true ? "" : valeur);
    }
    for (const e of enfants.flat(Infinity)) {
      if (e == null || e === false) continue;
      n.append(e instanceof Node ? e : document.createTextNode(String(e)));
    }
    return n;
  }

  // Les mêmes traits que les icônes de grenOS (commun.js), en 24 × 24.
  const ICONES = {
    manette: '<path d="M6 9h4M8 7v4M15 9h.01M17.5 11h.01"/><path d="M7 5h10a5 5 0 015 5v3a3 3 0 01-5.2 2L15 13H9l-1.8 2A3 3 0 012 13v-3a5 5 0 015-5z"/>',
    jouer: '<path d="M8 5.5v13l10.5-6.5z"/>',
    paquet: '<path d="M21 8l-9-5-9 5 9 5 9-5zM3 8v8l9 5 9-5V8M12 13v8"/>',
    loupe: '<circle cx="11" cy="11" r="6.5"/><path d="M16 16l4.5 4.5"/>',
    maison: '<path d="M3.5 11L12 4l8.5 7"/><path d="M6 9.5V20h12V9.5"/>',
    grille: '<rect x="4" y="4" width="7" height="7" rx="1.5"/><rect x="13" y="4" width="7" height="7" rx="1.5"/><rect x="4" y="13" width="7" height="7" rx="1.5"/><rect x="13" y="13" width="7" height="7" rx="1.5"/>',
    sac: '<path d="M5 8h14l-1.2 12H6.2z"/><path d="M9 8V6.5a3 3 0 016 0V8"/>',
    reglages: '<path d="M4 6h10M18 6h2M4 12h4M12 12h8M4 18h12M20 18h0"/><circle cx="16" cy="6" r="2"/><circle cx="10" cy="12" r="2"/><circle cx="18" cy="18" r="2"/>',
    nuage: '<path d="M7 18h10.5a4 4 0 00.6-7.95A6 6 0 006.4 9.1 4.5 4.5 0 007 18z"/>',
    cadenas: '<rect x="4.5" y="10.5" width="15" height="10" rx="2.5"/><path d="M8 10.5V7a4 4 0 018 0v3.5"/>',
    coche: '<path d="M5 12.5l4.5 4.5L19 7"/>',
    eteindre: '<path d="M12 3v8"/><path d="M6.3 6.8a8 8 0 1011.4 0"/>',
    lune: '<path d="M20 14.5A8 8 0 019.5 4a8 8 0 1010.5 10.5z"/>',
    bureau: '<rect x="3" y="4" width="18" height="12" rx="2"/><path d="M8 20h8M12 16v4"/>',
    eclair: '<path d="M13 2L4 14h7l-1 8 9-12h-7z"/>',
    github: '<path d="M9 19c-4 1.3-4-2-6-2.5M15 21v-3.5c0-1 .1-1.4-.5-2 2.8-.3 5.5-1.4 5.5-6a4.6 4.6 0 00-1.3-3.2 4.2 4.2 0 00-.1-3.2s-1-.3-3.4 1.3a11.6 11.6 0 00-6.2 0C6.6 2.8 5.6 3.1 5.6 3.1a4.2 4.2 0 00-.1 3.2A4.6 4.6 0 004.2 9.5c0 4.6 2.7 5.7 5.5 6-.6.6-.6 1.2-.5 2V21"/>',
    info: '<circle cx="12" cy="12" r="9"/><path d="M12 11v5M12 8h.01"/>',
    etoile: '<path d="M12 2l2.9 6.6 7.1.6-5.4 4.7 1.6 7L12 17.3 5.8 21l1.6-7L2 9.3l7.1-.6z"/>',
    oeil: '<path d="M2.5 12S6 5.5 12 5.5 21.5 12 21.5 12 18 18.5 12 18.5 2.5 12 2.5 12z"/><circle cx="12" cy="12" r="2.8"/>',
    ecran: '<rect x="3" y="4.5" width="18" height="12" rx="2"/><path d="M9 20h6"/><path d="M10.5 8v5l4-2.5z"/>',
    micro: '<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5.5 11.5a6.5 6.5 0 0013 0M12 18v3"/>',
    "micro-coupe": '<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5.5 11.5a6.5 6.5 0 0013 0M12 18v3M4 4l16 16"/>',
    croix: '<path d="M6 6l12 12M18 6L6 18"/>',
    amis: '<circle cx="9" cy="8.5" r="3.2"/><path d="M3 19.5c.6-3.3 3-5 6-5s5.4 1.7 6 5"/><circle cx="17" cy="9.5" r="2.5"/><path d="M16.5 14.6c2.3.2 4 1.7 4.5 4.4"/>',
    plus: '<path d="M12 5v14M5 12h14"/>',
    bulle: '<path d="M4 5.5h16v10.5H11l-4.5 4v-4H4z"/><path d="M8 9.5h8M8 12.5h5"/>',
    horloge: '<circle cx="12" cy="12" r="8.5"/><path d="M12 7.5V12l3 2"/>',
    cadeau: '<rect x="3.5" y="9" width="17" height="11" rx="1.5"/><path d="M3.5 13h17M12 9v11M12 9c-1.5-3.5-5.5-4-5.5-1.5S9.5 9 12 9zm0 0c1.5-3.5 5.5-4 5.5-1.5S14.5 9 12 9z"/>',
    boutique: '<path d="M4 9.5l1.5-5h13l1.5 5"/><path d="M4 9.5h16v2a2.7 2.7 0 01-5.3 0 2.7 2.7 0 01-5.4 0A2.7 2.7 0 014 11.5z"/><path d="M5.5 13.5V20h13v-6.5"/>',
    dossier: '<path d="M3.5 7a2 2 0 012-2h4l2 2.5h7a2 2 0 012 2V17a2 2 0 01-2 2h-13a2 2 0 01-2-2z"/>',
    wifi: '<path d="M2.8 9.3a13.4 13.4 0 0118.4 0M5.9 12.8a8.9 8.9 0 0112.2 0M9 16.2a4.4 4.4 0 016 0"/><circle cx="12" cy="19.3" r=".9"/>',
    bluetooth: '<path d="M6.5 7.5l11 9L12 21V3l5.5 4.5-11 9"/>',
    son: '<path d="M4 9.5v5h3.5L12 18.5v-13L7.5 9.5z"/><path d="M15.5 9a4.2 4.2 0 010 6M18 6.5a7.8 7.8 0 010 11"/>',
    globe: '<circle cx="12" cy="12" r="8.5"/><path d="M3.5 12h17M12 3.5c2.5 2.6 3.5 5.4 3.5 8.5s-1 5.9-3.5 8.5c-2.5-2.6-3.5-5.4-3.5-8.5s1-5.9 3.5-8.5z"/>',
    terminal: '<rect x="3" y="4.5" width="18" height="15" rx="2"/><path d="M7 9.5l3 2.5-3 2.5M12.5 15h4.5"/>',
  };

  function icone(nom) {
    const s = document.createElement("span");
    s.className = "icone";
    s.innerHTML = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${ICONES[nom] || ""}</svg>`;
    return s;
  }

  /** Un pictogramme de bouton : A, B, X, Y… ou la touche du clavier (CSS). */
  function picto(bouton) { return el("i.picto", { "data-bouton": bouton }); }

  /** L'anneau, avec au milieu l'image du jeu, ou une icône. */
  function anneau({ image, lettre, ic = "manette" } = {}) {
    const coeur = el("div.cs-coeur", lettre ? el("b", lettre) : icone(ic));
    if (image) {
      const i = new Image();
      i.onload = () => { coeur.style.backgroundImage = `url("${image}")`; coeur.classList.add("image"); };
      i.src = image;
    }
    return el("div.cs-anneau", { "aria-hidden": "true" }, el("i.cs-halo"), el("i.cs-piste"), el("i.cs-comete"), coeur);
  }

  // Les images : les serveurs officiels, comme GrenLaunch — Steam pour ses
  // jeux, Flathub pour les icônes. Une image qui ne vient pas laisse la
  // tuile à ses deux couleurs, avec le nom du jeu.
  const STEAM_CDN = "https://cdn.cloudflare.steamstatic.com/steam/apps/";
  const FLATHUB = "https://dl.flathub.org/repo/appstream/x86_64/icons/128x128/";
  const art = {
    portrait: (appid) => appid ? `${STEAM_CDN}${appid}/library_600x900.jpg` : null,
    bandeau: (appid) => appid ? `${STEAM_CDN}${appid}/header.jpg` : null,
    heros: (appid) => appid ? `${STEAM_CDN}${appid}/library_hero.jpg` : null,
    icone: (id) => id ? `${FLATHUB}${id}.png` : null,
  };

  function couleursDe(nom) {
    let h = 0;
    for (const c of nom) h = (h * 31 + c.charCodeAt(0)) % 360;
    return [`hsl(${h} 45% 16%)`, `hsl(${(h + 50) % 360} 70% 50%)`];
  }

  /** La face d'une tuile : la jaquette, sinon le logo, sinon le nom. */
  function jaquette(nom, couleurs, { couverture, logo } = {}) {
    const j = el("div.jaquette", { style: `--c1:${couleurs[0]};--c2:${couleurs[1]}` });
    const repli = () => { j.classList.add("repli"); j.replaceChildren(el("span.titre-repli", nom)); };
    const avecLogo = () => {
      const i = el("img.logo-jeu", { src: logo, alt: "", loading: "lazy", draggable: "false" });
      i.addEventListener("error", repli);
      j.replaceChildren(i, el("span.titre-jaquette", nom));
    };
    if (couverture) {
      const img = el("img.couverture", { src: couverture, alt: "", loading: "lazy", draggable: "false" });
      img.addEventListener("error", () => (logo ? avecLogo() : repli()));
      j.append(img);
    } else if (logo) avecLogo();
    else repli();
    return j;
  }

  window.dessin = { el, icone, picto, art, anneau, couleursDe, jaquette };
})();
