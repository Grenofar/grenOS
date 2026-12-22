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
  let parRust = false; // Rust lit la manette : ses gestes seuls comptent
  let absorber = true; // ce qui est tenu maintenant ne vaut pas un appui

  function lire() {
    const maintenant = performance.now();
    const liste = navigator.getGamepads ? [...navigator.getGamepads()].filter(Boolean) : [];
    manettes = liste;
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
  window.addEventListener("gamepadconnected", (e) => { changerSource("manette"); connexions.forEach((r) => r(e.gamepad, true)); });
  window.addEventListener("gamepaddisconnected", (e) => connexions.forEach((r) => r(e.gamepad, false)));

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
    /** Écouter Rust, qui dit aussi combien de manettes il lit. */
    brancher(pont) {
      const lues = (n) => { parRust = n > 0; };
      pont.ecouter("console-manettes", lues);
      pont.ecouter("console-geste", (nom) => { parRust = true; injecter(nom); });
      if (!pont.SIMULE) pont.appeler("console_manettes", {}).then(lues).catch(() => {});
    },
    get source() { return source; },
    get manettes() { return manettes; },
    /** Faire vibrer, si la manette le sait (Chromium : dual-rumble). */
    vibrer(ms = 60, force = 0.4) {
      if (document.documentElement.dataset.vibrations === "non") return;
      for (const m of manettes) {
        const v = m.vibrationActuator;
        if (v && v.playEffect) v.playEffect("dual-rumble", { duration: ms, strongMagnitude: force, weakMagnitude: force }).catch(() => {});
      }
    },
  };
})();

// ------------------------------------------------------------------ le focus
// Une navigation « spatiale » : depuis l'élément qui a le focus, une direction
// mène au plus proche dans ce sens. Seuls comptent les éléments marqués
// [data-f] de la couche du dessus (une fenêtre ouverte cache la page en
// dessous). Un conteneur [data-groupe] se souvient de son dernier élément :
// revenir sur une rangée de jeux retombe sur le jeu qu'on y avait laissé.
(function () {
  let actuel = null;
  const changements = [];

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
    const g = n.closest("[data-groupe]");
    if (g) g._dernier = n;
    if (defiler) {
      // La page peut défiler elle-même (rangées en carrousel, marges sous la
      // barre du haut) : sinon, le navigateur s'en charge.
      if (window.focus2 && window.focus2.defileur) window.focus2.defileur(n);
      else n.scrollIntoView({ block: "nearest", inline: "nearest", behavior: document.documentElement.dataset.source === "souris" ? "auto" : "smooth" });
    }
    changements.forEach((r) => r(n));
  }

  function centre(r) { return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; }

  function deplacer(sens) {
    const liste = candidats();
    if (!actuel || !liste.includes(actuel)) { poser(liste[0]); return !!liste[0]; }
    const a = actuel.getBoundingClientRect();
    const ca = centre(a);
    let meilleur = null, score = Infinity;
    // Deux colonnes côte à côte (Réglages) : haut et bas restent dans la
    // sienne, au lieu de sauter dans l'autre quand elle est finie.
    const colonne = sens === "haut" || sens === "bas" ? actuel.closest("[data-colonne]") : null;
    for (const n of liste) {
      if (n === actuel) continue;
      const autre = colonne && n.closest("[data-colonne]");
      if (autre && autre !== colonne) continue;
      const r = n.getBoundingClientRect();
      const c = centre(r);
      const horizontal = sens === "gauche" || sens === "droite";
      // Dans le bon sens ?
      const devant = { droite: c.x > ca.x + 1, gauche: c.x < ca.x - 1, bas: c.y > ca.y + 1, haut: c.y < ca.y - 1 }[sens];
      if (!devant) continue;
      // La distance dans le sens du geste, bord à bord…
      const avance = { droite: r.left - a.right, gauche: a.left - r.right, bas: r.top - a.bottom, haut: a.top - r.bottom }[sens];
      // … et l'écart sur le côté : nul si les deux se chevauchent sur l'autre axe.
      const chevauche = horizontal
        ? Math.min(a.bottom, r.bottom) - Math.max(a.top, r.top) > 0
        : Math.min(a.right, r.right) - Math.max(a.left, r.left) > 0;
      const ecart = chevauche ? 0 : horizontal ? Math.abs(c.y - ca.y) : Math.abs(c.x - ca.x);
      const s = Math.max(0, avance) + ecart * 2.2 + (avance < -4 ? 400 : 0);
      if (s < score) { score = s; meilleur = n; }
    }
    if (!meilleur) return false;
    // Entrer dans une autre rangée : on y reprend où on l'avait laissée.
    const g = meilleur.closest("[data-groupe]");
    if (g && g !== actuel.closest("[data-groupe]") && g._dernier && liste.includes(g._dernier) && (sens === "haut" || sens === "bas")) {
      meilleur = g._dernier;
    }
    poser(meilleur);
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
