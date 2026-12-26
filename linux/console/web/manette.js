// grenOS Console — manette, clavier et souris, une seule langue : les gestes.
//
// Dans grenOS, c'est Rust qui lit la manette (manette.rs) et envoie les gestes :
// une seule source, qui n'oublie jamais un relâchement. L'API Gamepad du
// navigateur sert à la maquette, aux noms et aux vibrations, et prend le relais
// si Rust n'en lit aucune. Disposition « standard » du W3C, une manette Xbox :
//   0 A · 1 B · 2 X · 3 Y · 4 LB · 5 RB · 6 LT · 7 RT · 8 Vue · 9 Menu
//   10 L3 · 11 R3 · 12–15 croix (haut, bas, gauche, droite) · 16 Xbox
// Le stick gauche vaut la croix. Une direction tenue se répète : après
// 0,38 s, puis toutes les 0,11 s — comme une touche de clavier.
//
// Le clavier : flèches, Entrée = A, Échap ou Retour arrière = B, Tab = X,
// Espace = Y (hors saisie), Q/E ou Page préc./suiv. = LB/RB.
// La souris : survoler donne le focus, cliquer valide.
"use strict";
(function () {
  const BOUTONS = ["a", "b", "x", "y", "lb", "rb", "lt", "rt", "vue", "menu", "l3", "r3", "haut", "bas", "gauche", "droite", "guide"];
  const REPETE = new Set(["haut", "bas", "gauche", "droite", "lb", "rb", "lt", "rt", "x"]);
  const SEUIL = 0.5;
  const PREMIER = 380, ENSUITE = 110;

  const abonnes = [];
  let source = "souris"; // manette | clavier | souris : décide des pictogrammes
  const sourceChangee = [];

  function changerSource(s) {
    if (s === source) return;
    source = s;
    document.documentElement.dataset.source = s;
    sourceChangee.forEach((r) => r(s));
  }

  // Une autre session a l'écran (la connexion, après une veille) : la manette
  // n'est pas à nous.
  let endormie = false;

  function geste(nom) {
    if (endormie) return;
    for (let i = abonnes.length - 1; i >= 0; i--) {
      if (abonnes[i](nom) === true) return;
    }
  }

  // ------------------------------------------------------------- manette
  const tenus = new Map(); // nom → { depuis, prochain }
  let manettes = [];
  let lues = null; // celles que Rust lit : [{ id }], ou null
  let parRust = false; // Rust lit la manette : ses gestes seuls comptent
  let absorber = true; // ce qui est tenu maintenant ne vaut pas un appui

  function lire() {
    const maintenant = performance.now();
    const liste = navigator.getGamepads ? [...navigator.getGamepads()].filter(Boolean) : [];
    if (!lues || !lues.length) manettes = liste;
    if (parRust) { tenus.clear(); absorber = true; requestAnimationFrame(lire); return; }
    const appuyes = new Set();
    for (const m of liste) {
      m.buttons.forEach((b, i) => { if (BOUTONS[i] && (b.pressed || b.value > 0.6)) appuyes.add(BOUTONS[i]); });
      const [x = 0, y = 0] = m.axes;
      if (y < -SEUIL) appuyes.add("haut");
      if (y > SEUIL) appuyes.add("bas");
      if (x < -SEUIL) appuyes.add("gauche");
      if (x > SEUIL) appuyes.add("droite");
    }
    for (const nom of appuyes) {
      const t = tenus.get(nom);
      if (!t) {
        tenus.set(nom, { prochain: absorber ? Infinity : maintenant + PREMIER });
        if (absorber) continue;
        changerSource("manette");
        geste(nom);
      } else if (REPETE.has(nom) && maintenant >= t.prochain) {
        t.prochain = maintenant + ENSUITE;
        geste(nom);
      }
    }
    absorber = false;
    for (const nom of [...tenus.keys()]) if (!appuyes.has(nom)) tenus.delete(nom);
    requestAnimationFrame(lire);
  }
  requestAnimationFrame(lire);

  const connexions = [];
  // Rust le dit mieux que le navigateur : il voit la manette dès qu'elle est
  // branchée, et même quand elle est réservée à la Console.
  window.addEventListener("gamepadconnected", (e) => { if (!parRust) { changerSource("manette"); connexions.forEach((r) => r(e.gamepad, true)); } });
  window.addEventListener("gamepaddisconnected", (e) => { if (!parRust) connexions.forEach((r) => r(e.gamepad, false)); });
  function lireRust(liste) {
    const avant = lues;
    lues = Array.isArray(liste) ? liste : [];
    parRust = lues.length > 0;
    manettes = lues;
    if (!avant) { if (parRust) changerSource("manette"); connexions.forEach((r) => r(null, null)); return; }
    if (lues.length > avant.length) { changerSource("manette"); connexions.forEach((r) => r(lues[lues.length - 1], true)); }
    else if (lues.length < avant.length) connexions.forEach((r) => r(null, false));
  }

  // ------------------------------------------------------------- clavier
  const TOUCHES = {
    ArrowUp: "haut", ArrowDown: "bas", ArrowLeft: "gauche", ArrowRight: "droite",
    Enter: "a", Escape: "b", Backspace: "b", Tab: "x", " ": "y",
    PageUp: "lb", PageDown: "rb", q: "lb", e: "rb", Q: "lb", E: "rb",
    Home: "guide", F1: "menu", v: "vue", V: "vue", F2: "vue",
  };
  window.addEventListener("keydown", (e) => {
    if (e.ctrlKey || e.altKey || e.metaKey) return;
    // Le clavier virtuel prend les lettres tapées au vrai clavier.
    if (window.saisieClavier && window.saisieClavier(e) === true) { e.preventDefault(); changerSource("clavier"); return; }
    const nom = TOUCHES[e.key];
    if (!nom) return;
    e.preventDefault();
    changerSource("clavier");
    geste(nom);
  });

  // -------------------------------------------------------------- souris
  window.addEventListener("pointermove", (e) => {
    if (e.movementX === 0 && e.movementY === 0) return;
    changerSource("souris");
  }, { passive: true });

  document.documentElement.dataset.source = source;

  let vibreur = null; // la vibration par Rust, quand il lit la manette
  function injecter(nom) { changerSource("manette"); geste(nom); }

  window.entree = {
    /** Un gestionnaire reçoit chaque geste ; il rend `true` s'il l'a pris. */
    ecouter(rappel) { abonnes.push(rappel); return () => abonnes.splice(abonnes.indexOf(rappel), 1); },
    surSource(r) { sourceChangee.push(r); },
    surConnexion(r) { connexions.push(r); },
    /** Un geste venu d'ailleurs (Rust lit la manette quand WebKit ne la voit pas). */
    injecter,
    endormir(oui) { endormie = oui; },
    absorber() { absorber = true; },
    /** Écouter Rust, qui dit aussi quelles manettes il lit. */
    brancher(pont) {
      pont.ecouter("console-manettes", lireRust);
      pont.ecouter("console-geste", (nom) => { parRust = true; injecter(nom); });
      if (pont.SIMULE) return;
      vibreur = (ms, force) => pont.appeler("console_vibrer", { duree: Math.round(ms), force }).catch(() => {});
      pont.appeler("console_manettes", {}).then(lireRust).catch(() => {});
    },
    get source() { return source; },
    get manettes() { return manettes; },
    /** Faire vibrer, si la manette le sait (Chromium : dual-rumble). */
    vibrer(ms = 60, force = 0.4) {
      if (document.documentElement.dataset.vibrations === "non") return;
      if (vibreur && parRust) { if (source === "manette") vibreur(ms, force); return; }
      for (const m of manettes) {
        const v = m.vibrationActuator;
        if (v && v.playEffect) v.playEffect("dual-rumble", { duration: ms, strongMagnitude: force, weakMagnitude: force }).catch(() => {});
      }
    },
  };
})();

// ------------------------------------------------------------------ le focus
// Depuis l'élément choisi, une direction mène à ce qu'on voit dans ce sens, et
// nulle part ailleurs. Seuls comptent les éléments [data-f] de la couche du
// dessus (une fenêtre ouverte cache la page en dessous). Les règles :
//   * gauche, droite : sur la même ligne. Au bout d'une rangée, on y reste — le
//     cadre ne saute plus dans la barre du haut ;
//   * haut, bas : la ligne d'à côté, et dedans, ce qui est juste en face. On garde
//     sa colonne d'une ligne à l'autre, et le geste inverse ramène d'où l'on vient ;
//   * la barre du haut : seulement quand il n'y a plus rien au-dessus ;
//   * un menu à gauche ([data-entree="actif"]) : on y revient sur son choix en
//     cours, pas sur la ligne d'en face, qui aurait changé toute la page.
(function () {
  let actuel = null;
  let ancre = null; // { x, pour } : la colonne gardée d'une ligne à l'autre
  let venu = null; // { de, a, sens } : le dernier pas vertical
  const changements = [];
  const INVERSE = { haut: "bas", bas: "haut" };

  function couche() {
    const c = [...document.querySelectorAll(".couche")].filter((x) => !x.hidden);
    return c[c.length - 1] || document.body;
  }

  function visible(n) {
    if (n.disabled || n.closest("[hidden]")) return false;
    const r = n.getBoundingClientRect();
    return r.width > 0 && r.height > 0;
  }

  function candidats() {
    return [...couche().querySelectorAll("[data-f]")].filter(visible);
  }

  function poser(n, { defiler = true } = {}) {
    if (!n) return;
    if (actuel && actuel !== n) actuel.classList.remove("f");
    actuel = n;
    n.classList.add("f");
    n.focus({ preventScroll: true });
    if (defiler) {
      // La page peut défiler elle-même (rangées en carrousel, marges sous la
      // barre du haut) : sinon, le navigateur s'en charge.
      if (window.focus2 && window.focus2.defileur) window.focus2.defileur(n);
      else n.scrollIntoView({ block: "nearest", inline: "nearest", behavior: document.documentElement.dataset.source === "souris" ? "auto" : "smooth" });
    }
    changements.forEach((r) => r(n));
  }

  /** La place d'un élément une fois sa rangée arrêtée : pendant qu'elle glisse,
   *  « en face » serait la mauvaise tuile. */
  function place(n) {
    const r = n.getBoundingClientRect();
    const piste = n.closest(".piste");
    let dx = 0;
    if (piste) {
      const m = getComputedStyle(piste).transform;
      dx = (piste._x || 0) - (m && m !== "none" ? new DOMMatrixReadOnly(m).m41 : 0);
    }
    return { left: r.left + dx, right: r.right + dx, top: r.top, bottom: r.bottom, x: r.left + dx + r.width / 2, y: r.top + r.height / 2, h: r.height };
  }

  /** La partie de l'écran à laquelle il appartient : on ne la quitte pas en montant ou en descendant. */
  const zone = (n) => n.closest(".barre, [data-colonne], aside, .biblio-droite, .page, .couche") || document.body;

  /** Entrer dans un menu qui a un choix en cours : c'est lui qu'on retrouve. */
  function entrer(n) {
    const g = n.closest('[data-entree="actif"]');
    if (!g || (actuel && g.contains(actuel))) return n;
    return g.querySelector('[data-f][aria-pressed="true"], [data-f][aria-selected="true"]') || n;
  }

  function horizontal(liste, sens) {
    const a = place(actuel);
    const loin = (p) => (sens === "droite" ? p.left - a.right : a.left - p.right);
    const devant = liste.map((n) => [n, place(n)]).filter(([n, p]) => n !== actuel && (sens === "droite" ? p.x > a.x + 1 : p.x < a.x - 1));
    // Sur la même ligne : au moins un tiers de la hauteur en commun.
    const ligne = devant.filter(([, p]) => Math.min(a.bottom, p.bottom) - Math.max(a.top, p.top) > Math.min(a.h, p.h) / 3);
    const barre = !!actuel.closest(".barre");
    const memes = ligne.filter(([n]) => !!n.closest(".barre") === barre);
    const pres = (l) => l.sort((x, y) => (Math.max(0, loin(x[1])) - Math.max(0, loin(y[1]))) || Math.abs(x[1].y - a.y) - Math.abs(y[1].y - a.y))[0];
    if (memes.length) return entrer(pres(memes)[0]);
    // Deux colonnes (Réglages, Bibliothèque) dont les lignes ne se font pas face.
    const ici = zone(actuel);
    if (!ici.matches("[data-colonne], aside, .biblio-droite")) return null;
    const cote = devant.filter(([n, p]) => zone(n) !== ici && !n.closest(".barre") && zone(n).matches("[data-colonne], aside, .biblio-droite") && loin(p) > -4);
    return cote.length ? entrer(cote.sort((x, y) => Math.abs(x[1].y - a.y) - Math.abs(y[1].y - a.y))[0][0]) : null;
  }

  function vertical(liste, sens) {
    if (venu && venu.a === actuel && venu.sens === INVERSE[sens] && liste.includes(venu.de)) return venu.de;
    const a = place(actuel);
    const x = ancre && ancre.pour === actuel ? ancre.x : a.x;
    const ici = zone(actuel);
    const bas = sens === "bas";
    const plus_loin = (l) => l.map((n) => [n, place(n)]).filter(([n, p]) => n !== actuel && (bas ? p.top >= a.bottom - Math.min(a.h, p.h) * 0.4 : p.bottom <= a.top + Math.min(a.h, p.h) * 0.4));
    let devant = plus_loin(liste.filter((n) => zone(n) === ici));
    if (!devant.length) {
      const barre = ici.classList.contains("barre");
      // De la page à la barre, par le haut seulement, sur l'onglet ouvert ; et retour.
      if (!bas && !barre) { const o = liste.find((n) => n.closest(".barre") && n.getAttribute("aria-selected") === "true"); return o || null; }
      if (bas && barre) devant = plus_loin(liste.filter((n) => !n.closest(".barre")));
      if (!devant.length) return null;
    }
    // La ligne la plus proche, puis ce qui est en face dans cette ligne.
    const bord = ([, p]) => (bas ? p.top : -p.bottom);
    const tete = devant.reduce((m, c) => (bord(c) < bord(m) ? c : m));
    const ligne = devant.filter(([, p]) => Math.min(tete[1].bottom, p.bottom) - Math.max(tete[1].top, p.top) > Math.min(tete[1].h, p.h) / 3);
    const l = window.innerWidth;
    const montres = ligne.filter(([, p]) => p.left > -4 && p.right < l + 4);
    const ecart = (p) => Math.max(0, p.left - x, x - p.right);
    const n = (montres.length ? montres : ligne).sort((c, d) => ecart(c[1]) - ecart(d[1]) || Math.abs(c[1].x - x) - Math.abs(d[1].x - x))[0][0];
    ancre = { x, pour: n };
    return entrer(n);
  }

  function deplacer(sens) {
    const liste = candidats();
    if (!actuel || !liste.includes(actuel)) { poser(liste[0]); return !!liste[0]; }
    const debout = sens === "haut" || sens === "bas";
    const de = actuel;
    const n = debout ? vertical(liste, sens) : horizontal(liste, sens);
    if (!n || n === actuel) return false;
    if (!debout) { ancre = null; venu = null; }
    poser(n);
    if (debout) { venu = { de, a: n, sens }; if (ancre) ancre.pour = n; }
    return true;
  }

  // La souris donne le focus à ce qu'elle survole.
  document.addEventListener("pointerover", (e) => {
    if (document.documentElement.dataset.source !== "souris") return;
    const n = e.target.closest("[data-f]");
    if (n && couche().contains(n) && n !== actuel) poser(n, { defiler: false });
  });

  window.focus2 = {
    defileur: null,
    get actuel() { return actuel; },
    poser,
    deplacer,
    /** Après un redessin : le même élément s'il existe encore, sinon le premier. */
    retrouver(cle) {
      const liste = candidats();
      const n = (cle && liste.find((x) => x.dataset.cle === cle)) || liste[0];
      if (n) poser(n, { defiler: true });
    },
    premier(dans) {
      const n = [...(dans || couche()).querySelectorAll("[data-f]")].find(visible);
      if (n) poser(n);
    },
    surChangement(r) { changements.push(r); },
    couche,
  };
})();
