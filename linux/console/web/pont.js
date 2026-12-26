// grenOS Console — le pont vers le système.
//
// Deux mondes, une seule façon d'appeler :
//  * dans grenOS (fenêtre Tauri, plus tard) : les MÊMES commandes que
//    GrenLaunch (linux/ui/src/lance.rs) — lance_vue, lance_jouer,
//    lance_installer, lance_steam_installer, lance_ouvrir — et la fenêtre
//    d'installation commune (`installer`, installer.rs) pour les paquets
//    Debian comme le lanceur Epic. Mêmes noms, mêmes arguments, mêmes
//    événements (lance-progres, lance-fin, installation) : la Console n'a
//    aucun geste à elle, elle dessine autrement ce que GrenLaunch sait faire ;
//  * dans un navigateur (la maquette) : les mêmes appels, SIMULÉS. Chaque
//    action dit ce que grenOS ferait vraiment (le lien steam://, heroic://,
//    com.epicgames.launcher://, la commande flatpak), calculé comme lance.rs
//    le calcule, et rien ne touche la machine.
"use strict";
(function () {
  const TAURI = window.__TAURI__;
  const SIMULE = !TAURI;

  // ------------------------------------------------- les gestes de lance.rs
  // Recopiés de lance.rs pour que la maquette annonce le vrai geste. Si
  // lance.rs change, ces trois fonctions changent avec lui.

  /** Le lien d'Epic : « espace:article:application », deux-points encodés. */
  function lienEpic(id) {
    const m = String(id).split(":");
    const sain = m.length === 3 && m.every((x) => x && /^[A-Za-z0-9_-]+$/.test(x));
    return sain ? `com.epicgames.launcher://apps/${m.join("%3A")}?action=launch&silent=true` : null;
  }

  /** Ce que lance_jouer exécute pour (origine, id), ou une erreur. */
  function gesteJouer(origine, id) {
    if (!id || /\s/.test(id)) throw new Error("identifiant refusé");
    switch (origine) {
      case "steam":
        if (!/^\d+$/.test(id)) throw new Error("appid refusé");
        return `steam://rungameid/${id}`;
      case "heroic-legendary": return `heroic://launch?appName=${id}&runner=legendary`;
      case "heroic-gog": return `heroic://launch?appName=${id}&runner=gog`;
      case "epic": {
        const l = lienEpic(id);
        if (!l) throw new Error("identifiant Epic refusé");
        return l;
      }
      case "flatpak": return `flatpak run ${id}`;
      case "nuage":
        if (!id.startsWith("https://")) throw new Error("adresse refusée");
        return `chromium --app=${id}`;
      default: throw new Error("origine inconnue");
    }
  }

  /** La même garde que lance_installer : un identifiant Flathub plausible. */
  function flatpakPermis(identifiant) {
    return identifiant.split(".").length >= 3 && /^[A-Za-z0-9._-]+$/.test(identifiant);
  }

  // ------------------------------------------------------------ simulation
  // Une bibliothèque de démonstration : quelques jeux de chaque origine, pour
  // essayer tous les chemins. Les identifiants Epic sont inventés (« simule »)
  // — les vrais viennent de installations.jsonl sur la machine.
  const DEMO_BIBLIOTHEQUE = [
    { id: "284160", nom: "BeamNG.drive", origine: "steam", taille_go: 38.2 },
    { id: "730", nom: "Counter-Strike 2", origine: "steam", taille_go: 33.1 },
    { id: "413150", nom: "Stardew Valley", origine: "steam", taille_go: 0.7 },
    { id: "simule:rocket-league:Sugar", nom: "Rocket League", origine: "epic", taille_go: 23.4 },
    { id: "simule-gog-witcher3", nom: "The Witcher 3 (GOG)", origine: "heroic-gog", taille_go: 0 },
    { id: "org.vinegarhq.Sober", nom: "Roblox", origine: "flatpak", taille_go: 0 },
    { id: "net.supertuxkart.SuperTuxKart", nom: "SuperTuxKart", origine: "flatpak", taille_go: 0 },
  ];
  const DEMO_COMPTE = [
    { id: "620", nom: "Portal 2", origine: "steam-compte", taille_go: 0 },
    { id: "440", nom: "Team Fortress 2", origine: "steam-compte", taille_go: 0 },
    { id: "105600", nom: "Terraria", origine: "steam-compte", taille_go: 0 },
  ];

  // Des amis de démonstration (pseudos inventés). En vrai : voir
  // console_amis plus bas.
  const DEMO_AMIS = [
    { id: "s1", pseudo: "NovaFox", plateforme: "steam", etat: "jeu", jeu: "Rocket League", appid: 252950, depuis: 25 },
    { id: "e1", pseudo: "Kiwi_Turbo", plateforme: "epic", etat: "jeu", jeu: "Fortnite", depuis: 50 },
    { id: "s2", pseudo: "PixelMoon", plateforme: "steam", etat: "jeu", jeu: "Counter-Strike 2", appid: 730, depuis: 8 },
    { id: "s3", pseudo: "lea", plateforme: "steam", etat: "en-ligne" },
    { id: "e2", pseudo: "Max_42", plateforme: "epic", etat: "en-ligne" },
    { id: "s4", pseudo: "Orbite", plateforme: "steam", etat: "absent", depuis: 40 },
    { id: "e3", pseudo: "Sam.R", plateforme: "epic", etat: "hors-ligne", depuis: 180 },
    { id: "s5", pseudo: "Grisou", plateforme: "steam", etat: "hors-ligne", depuis: 1440 },
  ];

  const ecoutes = {};
  function emettre(evenement, charge) {
    (ecoutes[evenement] || []).forEach((r) => r(charge));
  }

  const sim = {
    catalogue: null,
    flatpaks: new Set(["com.valvesoftware.Steam", "com.heroicgameslauncher.hgl", "org.vinegarhq.Sober", "net.supertuxkart.SuperTuxKart"]),
    epic: false,
    console: { version: "0.8.0", publiee: "0.8.1" },
    grenos: { disponibles: 12, flatpak: 2, arme: false, nouveautes_a_venir: [{ titre: "Mode jeu : le PC démarre sur la Console, sans passer par le bureau" }] },
    navigateur: "grenos",
    arriere: [
      { cle: "steam", nom: "Steam", genre: "lanceur", detail: "Ouvert en arrière-plan" },
      { cle: "epic", nom: "Epic Games", genre: "lanceur", detail: "Ouvert en arrière-plan" },
      { cle: "f:1", nom: "Discord", genre: "appli", detail: "Ouverte" },
    ],
    muet: false,
    wifi: { on: true, liste: [
      { nom: "Maison", force: 82, protege: true, connecte: true, connu: true },
      { nom: "Maison 5G", force: 64, protege: true, connecte: false, connu: true },
      { nom: "Voisin", force: 41, protege: true, connecte: false, connu: false },
      { nom: "Café", force: 22, protege: false, connecte: false, connu: false }], ancien: ["Vacances"] },
    bt: { on: true, liste: [
      { adresse: "AA:BB:CC:00:00:01", nom: "Manette sans fil", connecte: true, apparie: true, genre: "manette", forme: "", son: "", micro: "" },
      { adresse: "AA:BB:CC:00:00:02", nom: "Casque du salon", connecte: false, apparie: true, genre: "audio", forme: "casque", son: "", micro: "" }] },
    son: { sorties: [["analogique", "Haut-parleurs"], ["hdmi", "Télé (HDMI)"]], sortie: "analogique", volume: 60, muet: false, micros: [["usb", "Micro USB"]], micro: "usb" },
    ecrans: [{ nom: "DP-0", reference: "Écran 27 pouces", principal: true, taille: "2560x1440", taux: "144.00", modes: [
      { taille: "2560x1440", taux: [{ hz: 144, brut: "144.00" }, { hz: 60, brut: "60.00" }] },
      { taille: "1920x1080", taux: [{ hz: 144, brut: "144.00" }, { hz: 120, brut: "120.00" }, { hz: 60, brut: "60.00" }] },
      { taille: "1280x720", taux: [{ hz: 60, brut: "60.00" }] }] }],
    applications: [["flatpak", "org.gimp.GIMP", "GIMP", "Retoucher des images", "412 Mo"], ["flatpak", "com.spotify.Client", "Spotify", "Musique", "310 Mo"], ["apt", "audacity", "Audacity", "Enregistrer et couper du son", "48 Mo"]]
      .map(([source, identifiant, nom, description, taille]) => ({ source, identifiant, nom, description, version: "1.0", taille, installation: source === "flatpak" ? "system" : "", icone: "", entrees: [] })),
    bibliotheque: DEMO_BIBLIOTHEQUE.map((b) => ({ ...b, image: null })),
    compte: DEMO_COMPTE.map((b) => ({ ...b, image: null })),
  };

  async function catalogue() {
    if (!sim.catalogue) {
      // La maquette lit le vrai catalogue de GrenLaunch (apercu.py le sert
      // sous /catalogue/jeux.json, tel qu'il est dans le dépôt).
      const r = await fetch("/catalogue/jeux.json");
      sim.catalogue = await r.json();
    }
    return sim.catalogue;
  }

  /** La même vue que lance_vue, calculée sur la bibliothèque simulée. */
  async function vueSimulee() {
    const c = await catalogue();
    const ids = (o) => new Set(sim.bibliotheque.filter((b) => b.origine === o).map((b) => b.id));
    const steamIds = ids("steam"), heroicIds = ids("heroic-legendary"), epicIds = ids("epic");
    const steamOk = sim.flatpaks.has("com.valvesoftware.Steam");
    const heroicOk = sim.flatpaks.has("com.heroicgameslauncher.hgl");
    const plateformes = c.plateformes.map((p) => ({ ...p,
      installe: sim.flatpaks.has(p.identifiant) || (p.cle === "epic" && sim.epic) }));
    const jeux = c.jeux.map((j) => {
      let installe = false;
      if (j.source === "flatpak") installe = sim.flatpaks.has(j.identifiant);
      else if (j.source === "steam") installe = steamIds.has(String(j.steam));
      else if (j.source === "epic") installe = epicIds.has(j.identifiant);
      else if (j.source === "heroic") installe = heroicIds.has(j.identifiant)
        || [...epicIds].some((e) => e.endsWith(`:${j.identifiant}`)) || steamIds.has(String(j.steam));
      return { ...j, installe };
    });
    const bibliotheque = sim.bibliotheque.filter((b) => b.origine !== "flatpak" || sim.flatpaks.has(b.id));
    for (const j of jeux) {
      if (j.source === "flatpak" && j.installe && !bibliotheque.some((b) => b.id === j.identifiant)) {
        bibliotheque.push({ id: j.identifiant, nom: j.nom, origine: "flatpak", taille_go: 0, image: null });
      }
    }
    bibliotheque.sort((a, b) => a.nom.localeCompare(b.nom, "fr"));
    return { plateformes, jeux, bibliotheque, compte: sim.compte.slice(), steam: steamOk, heroic: heroicOk, epic: sim.epic };
  }

  /** flatpak install, en faux : une barre qui monte, puis l'arrivée. */
  function installationFlatpakSimulee(identifiant) {
    let part = 0;
    emettre("lance-progres", { identifiant, part: 2, texte: "Préparation…" });
    const minuteur = setInterval(() => {
      part = Math.min(100, part + 7 + Math.round(Math.random() * 9));
      emettre("lance-progres", { identifiant, part, texte: `Téléchargement ${part} %` });
      if (part >= 100) {
        clearInterval(minuteur);
        sim.flatpaks.add(identifiant);
        emettre("lance-fin", { identifiant, bien: true, texte: "Installé." });
      }
    }, 280);
  }

  /** Steam installe le jeu de son côté ; il arrive dans la bibliothèque. */
  function installationSteamSimulee(appid) {
    const id = String(appid);
    const c = sim.catalogue;
    const deCompte = sim.compte.find((b) => b.id === id);
    const deCatalogue = c && c.jeux.find((j) => String(j.steam) === id);
    const nom = (deCompte && deCompte.nom) || (deCatalogue && deCatalogue.nom) || `Jeu ${id}`;
    setTimeout(() => {
      sim.compte = sim.compte.filter((b) => b.id !== id);
      if (!sim.bibliotheque.some((b) => b.origine === "steam" && b.id === id)) {
        sim.bibliotheque.push({ id, nom, origine: "steam", taille_go: 12, image: null });
      }
      emettre("bibliotheque-changee", { nom });
    }, 4000);
  }

  const compteSimule = () => sim.discord
    ? { connecte: true, pseudo: "Léa", avatar: null, serveurs: [{ id: "100000000000000001", nom: "Les copains", en_ligne: 6 }, { id: "100000000000000002", nom: "Speedrun France", en_ligne: 214 }] }
    : { connecte: false, pseudo: null, avatar: null, serveurs: [] };

  async function appelSimule(commande, a = {}) {
    await new Promise((r) => setTimeout(r, 120));
    switch (commande) {
      case "lance_vue": return vueSimulee();
      case "lance_jouer": {
        const geste = gesteJouer(a.origine, a.id);
        sim.ouvert = { origine: a.origine, id: a.id };
        return { geste };
      }
      case "console_jeu_ouvert":
        // En vrai : /proc (« SteamLaunch AppId=… » de Steam, `flatpak ps`,
        // les processus lancés par Heroic ou le lanceur Epic).
        return { jeu: sim.ouvert || null };
      case "console_annuler": sim.ouvert = null; return null;
      case "console_reveil_pret": return { usb: true, autorise: localStorage.getItem("console.reveil-manette") !== "0", sans_fil: false };
      case "console_fermer_jeu": {
        const o = sim.ouvert;
        sim.ouvert = null;
        const g = !o ? "" : o.origine === "flatpak" ? `flatpak kill ${o.id}` : o.origine === "steam" ? `kill -TERM (groupe du reaper « SteamLaunch AppId=${o.id} »)` : "kill -TERM (le processus du jeu)";
        return { geste: g };
      }
      case "console_bureau":
        return { geste: "la fenêtre de la Console se cache : le bureau grenOS, ouvert dessous, reprend" };
      case "console_demarrage":
        if (a.choix) localStorage.setItem("console.demarrage", a.choix);
        return { choix: localStorage.getItem("console.demarrage") || "grenos",
          geste: a.choix === "console" ? "~/.config/grenos/demarrage = console" : a.choix ? "~/.config/grenos/demarrage retiré" : undefined };
      case "console_amis":
        // En vrai (amis.rs) : la liste que Steam garde sur ce PC, et la
        // mini-fiche publique de chacun. Aucune clé, rien à taper.
        if (sim.steamAbsent) return { comptes: [{ plateforme: "steam", connecte: false, message: "Connecte-toi une fois dans Steam : tes amis arrivent ici tout seuls." }], amis: [], moi: null };
        return { comptes: [{ plateforme: "steam", connecte: true }, { plateforme: "epic", connecte: true, message: "Les amis Epic ne sont pas encore dans la Console." }], amis: DEMO_AMIS, moi: { code: "123456789", pseudo: "lea" } };
      case "console_ami_chercher":
        if (!/^\d[\d ]*$/.test(String(a.code).trim())) throw new Error("Un code ami, ce sont des chiffres : il est dans Steam, Amis → Ajouter un ami.");
        return { id: "s9", pseudo: "Comète", plateforme: "steam", etat: "en-ligne" };
      case "console_ami_ecrire": case "console_ami_ajouter": case "console_steam_pret": case "console_vibrer": case "console_manettes": return null;
      case "lance_installer":
        if (!flatpakPermis(a.identifiant)) throw new Error("identifiant refusé");
        installationFlatpakSimulee(a.identifiant);
        return { geste: `flatpak install --system -y --noninteractive flathub ${a.identifiant}` };
      case "lance_steam_installer":
        if (!Number.isInteger(a.appid)) throw new Error("appid refusé");
        installationSteamSimulee(a.appid);
        return { geste: `steam://install/${a.appid}` };
      case "lance_ouvrir": {
        const g = { steam: "steam://open/games", heroic: "heroic", epic: "EpicGamesLauncher" }[a.plateforme];
        if (!g) throw new Error("plateforme inconnue");
        return { geste: g };
      }
      case "installer": {
        // La fenêtre d'installation commune (installer.rs), pour un paquet
        // Debian : ici seulement le lanceur Epic.
        let part = 0;
        const m = setInterval(() => {
          part = Math.min(100, part + 12);
          emettre("installation", { cle: a.cle, part, texte: part < 100 ? `Téléchargement ${part} %` : "Installé." });
          if (part >= 100) {
            clearInterval(m);
            if (a.identifiant === "epic-games-launcher") sim.epic = true;
            emettre("installation", { cle: a.cle, fin: true, bien: true });
          }
        }, 300);
        return { geste: `apt-get install ${a.identifiant}` };
      }
      case "console_reveil_manette":
        // Voir reveil.js : en vrai, l'assistant du paquet, par pkexec.
        return { geste: `pkexec /usr/lib/grenos-console/grenos-console-reveil ${a.actif ? "activer" : "desactiver"}`, actif: !!a.actif };
      case "console_etat":
        return { installe: true, version: sim.console.version };
      case "console_maj_etat":
        return { version: sim.console.version, console: a.chercher && sim.console.publiee !== sim.console.version ? sim.console.publiee : null, console_connue: a.chercher, grenos: { ...sim.grenos } };
      // Les réglages du PC (parametres.js) : mêmes réponses que Paramètres.
      case "connexions_etat": {
        const w = sim.wifi.on && sim.wifi.liste.find((r) => r.connecte);
        return { lien: { connecte: !!w, par: w ? "Wi-Fi" : "", nom: w ? w.nom : "" }, wifi_nom: w ? w.nom : "", wifi_la: true, wifi_on: sim.wifi.on, bt_la: true, bt_on: sim.bt.on };
      }
      case "connexions_wifi_liste": await new Promise((r) => setTimeout(r, 700)); return sim.wifi.liste.map((r) => ({ ...r }));
      case "connexions_wifi_enregistres": return [...sim.wifi.liste.filter((r) => r.connu).map((r) => r.nom), ...sim.wifi.ancien];
      case "connexions_wifi_radio": sim.wifi.on = a.actif; return null;
      case "connexions_wifi_connecter": {
        await new Promise((r) => setTimeout(r, 1200));
        const r = sim.wifi.liste.find((x) => x.nom === a.nom);
        // Dans la maquette, le mot de passe est « motdepasse ».
        if (r.protege && !r.connu && a.motDePasse !== "motdepasse") throw new Error("Mot de passe refusé.");
        sim.wifi.liste.forEach((x) => { x.connecte = x === r; });
        r.connu = true;
        return `Connecté à ${a.nom}.`;
      }
      case "connexions_wifi_deconnecter": sim.wifi.liste.forEach((x) => { x.connecte = false; }); return `Déconnecté de ${a.nom}.`;
      case "connexions_wifi_oublier":
        sim.wifi.ancien = sim.wifi.ancien.filter((n) => n !== a.nom);
        sim.wifi.liste.filter((x) => x.nom === a.nom).forEach((x) => { x.connu = false; x.connecte = false; });
        return `${a.nom} est oublié : son mot de passe est effacé.`;
      case "connexions_bt_liste": return sim.bt.liste.map((x) => ({ ...x }));
      case "connexions_bt_radio": sim.bt.on = a.actif; return null;
      case "connexions_bt_adaptateur": return { etat: "marche", nom: "", pilote: "", version: "" };
      case "connexions_bt_chercher":
        await new Promise((r) => setTimeout(r, 4000));
        if (!sim.bt.liste.some((x) => x.adresse.endsWith("03"))) sim.bt.liste.push({ adresse: "AA:BB:CC:00:00:03", nom: "Enceinte", connecte: false, apparie: false, genre: "audio", forme: "enceinte", son: "", micro: "" });
        return null;
      case "connexions_bt_lier": case "connexions_bt_delier": case "connexions_bt_sortie": case "connexions_bt_micro": case "connexions_bt_oublier": {
        await new Promise((r) => setTimeout(r, 900));
        const x = sim.bt.liste.find((y) => y.adresse === a.adresse);
        if (commande === "connexions_bt_oublier") { sim.bt.liste = sim.bt.liste.filter((y) => y !== x); return `${a.nom} est oublié.`; }
        if (commande === "connexions_bt_delier") { x.connecte = false; x.son = ""; return `Déconnecté de ${a.nom}.`; }
        if (commande === "connexions_bt_lier") { x.apparie = true; x.connecte = true; if (x.genre === "audio") x.son = "ici"; return `Connecté à ${a.nom}.`; }
        return "Fait.";
      }
      case "connexions_bt_reparer": return "Réparé.";
      case "console_son": return { ...sim.son };
      case "console_son_regler":
        if (a.geste === "volume") sim.son.volume = Number(a.valeur); else if (a.geste === "muet") sim.son.muet = a.valeur === "oui"; else sim.son[a.geste] = a.valeur;
        return { ...sim.son };
      case "console_ecrans": return sim.ecrans.map((e) => ({ ...e }));
      case "console_ecran_essayer": Object.assign(sim.ecrans.find((e) => e.nom === a.nom), { taille: a.taille, taux: a.brut }); return null;
      case "console_ecran_garder": return null;
      case "console_reglage_ouvrir": return { geste: { tout: "grenos-parametres", reseau: "nm-connection-editor", melangeur: "pavucontrol" }[a.cle] };
      case "reglages_applications": return { applications: sim.applications.slice(), livrees: [], livrees_entrees: [] };
      case "reglages_desinstaller_apercu": return a.source === "flatpak" ? { avec: [], donnees: true, taille_donnees: "120 Mo" } : { avec: ["audacity-data"], donnees: false };
      case "reglages_desinstaller":
        await new Promise((r) => setTimeout(r, 1800));
        sim.applications = sim.applications.filter((x) => x.identifiant !== a.identifiant);
        sim.flatpaks.delete(a.identifiant);
        return { fait: "Désinstallée.", souci: "", raccourcis: 0 };
      case "console_maj_tout": {
        let part = 0;
        const m = setInterval(() => {
          part = Math.min(100, part + 14);
          emettre("maj-tout-avance", { part, texte: `Téléchargement : ${Math.ceil(part * 0.12)} sur 12.` });
          if (part < 100) return;
          clearInterval(m);
          sim.grenos = { ...sim.grenos, flatpak: 0, arme: true };
          const neuve = sim.console.publiee !== sim.console.version;
          sim.console.version = sim.console.publiee;
          emettre("maj-tout-fin", { console: neuve || null, version: neuve ? sim.console.publiee : null, grenos: true, texte: "12 paquet(s) prêt(s). Redémarre pour les installer." });
        }, 260);
        return { geste: "pkexec /usr/lib/grenos-console/maj-tout" };
      }
      case "maj_redemarrer": return { geste: "systemctl reboot" };
      case "console_suivre": case "console_oublier": case "console_prete": case "console_montrer": case "console_attente_voir": case "console_volet_forme": case "console_souris_taille":
        return null;
      case "console_lanceur":
        return { geste: a.ouvrir ? { steam: "steam://open/games", heroic: "heroic", epic: "EpicGamesLauncher" }[a.cle] : undefined };
      case "console_arriere": return sim.arriere.map((x) => ({ ...x, jeu: !!sim.ouvert && sim.ouvert.origine.startsWith(x.cle) }));
      case "console_arriere_voir": return null;
      case "console_arriere_fermer":
        await new Promise((r) => setTimeout(r, 900));
        sim.arriere = sim.arriere.filter((x) => x.cle !== a.cle);
        return null;
      // L'écran de connexion (connexion.html) : le mot de passe de la maquette est « jeu ».
      case "connexion_etat": return { comptes: [{ nom: "lea", affiche: "Léa", ouvert: false }], choisi: "lea", veille: true, eteindre: true };
      case "connexion_essayer": setTimeout(() => emettre(a.mot === "jeu" ? "connexion-ouverte" : "connexion-refusee", null), 600); return null;
      case "connexion_repondre": case "connexion_alimentation": return null;
      case "console_discord":
        // En vrai : le widget public du serveur choisi (widget.json de Discord).
        return { serveur: "1", nom: "Les copains (démo)", en_ligne: 5, message: null, membres: [
          { pseudo: "NovaFox", statut: "online", jeu: "Rocket League", salon: "Vocal 1" },
          { pseudo: "lea", statut: "online", jeu: null, salon: "Vocal 1" },
          { pseudo: "Kiwi_Turbo", statut: "dnd", jeu: "Fortnite", salon: null },
          { pseudo: "Orbite", statut: "idle", jeu: null, salon: null },
          { pseudo: "Max_42", statut: "online", jeu: null, salon: null },
        ] };
      case "console_discord_relier": sim.discord = true; await new Promise((r) => setTimeout(r, 1200)); return compteSimule();
      case "console_discord_compte": return compteSimule();
      case "console_discord_delier": sim.discord = false; return null;
      case "console_discord_serveur":
        if (!/^\d{17,20}$/.test(String(a.id || "").trim())) throw new Error("Un identifiant de serveur Discord fait 17 à 20 chiffres (clic droit sur le serveur → Copier l'identifiant).");
        return null;
      case "console_navigateurs": return { choisi: sim.navigateur, liste: [
        { cle: "grenos", nom: "Navigateur de la Console", installe: true, flatpak: null },
        { cle: "opera", nom: "Opera", installe: true, flatpak: "com.opera.Opera" },
        { cle: "firefox", nom: "Firefox", installe: true, flatpak: "org.mozilla.firefox" },
        ...[["chrome", "Google Chrome", "com.google.Chrome"], ["brave", "Brave", "com.brave.Browser"]].map(([cle, nom, f]) => ({ cle, nom, installe: sim.flatpaks.has(f), flatpak: f }))] };
      case "console_navigateur_choisir": sim.navigateur = a.cle; return null;
      case "console_ouvrir_web":
        if (!/^https:\/\/\S+$/.test(a.url || "")) throw new Error("Adresse refusée.");
        return null;
      case "console_applications": return [["spotify", "Spotify", "com.spotify.Client"], ["youtube", "YouTube", null], ["discord", "Discord", "com.discordapp.Discord"], ["twitch", "Twitch", null], ["netflix", "Netflix", null], ["primevideo", "Prime Video", null], ["deezer", "Deezer", "dev.aunetx.deezer"]]
        .map(([cle, nom, f]) => { const la = cle === "discord" || (f && sim.flatpaks.has(f)); return { cle, nom, installee: true, ouverte: cle === "discord", flatpak: la ? null : f, web: !la }; });
      case "console_page_ouverte": return false;
      case "console_application": case "console_steam": case "console_souris_vitesse": case "console_page_reprendre": case "console_page_fermer":
      case "console_clavier_texte": case "console_clavier_touche": case "console_clavier_fermer":
        return null;
      case "console_discord_ici": return { ouvert: true, vocal: true, muet: sim.muet };
      case "console_discord_micro": sim.muet = !sim.muet; return { ouvert: true, vocal: true, muet: sim.muet };
      case "console_eteindre": return { geste: "systemctl poweroff" };
      case "console_journal":
        return null;
      case "console_veille":
        return { geste: "systemctl suspend" };
      case "console_desinstaller":
        // Voir ../parametres/carte-mode-jeu.js : la même commande que Paramètres.
        return { geste: "apt-get purge -y grenos-console ; rm -rf ~/.local/share/grenos-console ~/.cache/grenos-console" };
      case "console_quitter":
        return { geste: "retour au bureau grenOS (la session Openbox reprend)" };
      default:
        throw new Error(`commande inconnue : ${commande}`);
    }
  }

  window.pont = {
    SIMULE,
    gesteJouer,
    lienEpic,
    async appeler(commande, args) {
      if (SIMULE) return appelSimule(commande, args);
      return TAURI.core.invoke(commande, args || {});
    },
    ecouter(evenement, rappel) {
      if (SIMULE) { (ecoutes[evenement] = ecoutes[evenement] || []).push(rappel); return; }
      TAURI.event.listen(evenement, (e) => rappel(e.payload));
    },
  };
})();
