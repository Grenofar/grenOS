#!/usr/bin/env node
// Monte le serveur Discord de grenOS d'un coup, par l'API, avec le jeton du bot :
// rôles, salons, mode Communauté, questionnaire d'accueil (Onboarding),
// AutoMod, règles, icône et commandes du bot.
//
//   node --env-file=.env.discord scripts/discord/installer.mjs
//
// .env.discord (ignoré par Git) contient une seule ligne : DISCORD_TOKEN=...
// Le script ne tourne que sur un serveur neuf (2 membres au plus : toi et le
// bot), parce qu'il efface les salons et rôles existants avant de tout créer.
import { readFileSync } from "node:fs";

const JETON = process.env.DISCORD_TOKEN;
const NOM_SERVEUR = process.env.DISCORD_SERVEUR ?? "grenOS";
if (!JETON) {
  console.error("DISCORD_TOKEN manque : mets-le dans .env.discord");
  process.exit(1);
}

const API = "https://discord.com/api/v10";
const pause = (ms) => new Promise((r) => setTimeout(r, ms));

async function api(methode, chemin, corps) {
  for (;;) {
    const r = await fetch(API + chemin, {
      method: methode,
      headers: {
        Authorization: `Bot ${JETON}`,
        "Content-Type": "application/json",
        "User-Agent": "DiscordBot (https://github.com/Grenofar/grenOS, 1.0)",
      },
      body: corps === undefined ? undefined : JSON.stringify(corps),
    });
    if (r.status === 429) {
      const { retry_after } = await r.json();
      await pause((retry_after ?? 1) * 1000 + 250);
      continue;
    }
    if (r.status === 204) return null;
    const json = await r.json().catch(() => null);
    if (!r.ok) {
      throw new Error(`${methode} ${chemin} → ${r.status} ${JSON.stringify(json)}`);
    }
    return json;
  }
}

// Permissions (bits Discord)
const P = {
  voir: 1n << 10n,
  ecrire: 1n << 11n,
  ecrireFils: 1n << 38n,
  creerFils: 1n << 35n,
  reagir: 1n << 6n,
};
const s = (n) => n.toString();

// Identifiants pour les questions d'accueil nouvelles : des « snowflakes » uniques.
let compteur = 0n;
const nouvelId = () =>
  s(((BigInt(Date.now()) - 1420070400000n) << 22n) + compteur++);

// ---------------------------------------------------------------------------

const app = await api("GET", "/applications/@me");
const serveurs = await api("GET", "/users/@me/guilds");
const cible = serveurs.find((g) => g.name === NOM_SERVEUR);
if (!cible) {
  console.error(`Le bot n'est pas sur un serveur nommé « ${NOM_SERVEUR} ».`);
  process.exit(1);
}
const G = cible.id;
const serveur = await api("GET", `/guilds/${G}?with_counts=true`);
if (serveur.approximate_member_count > 2) {
  console.error(
    `« ${NOM_SERVEUR} » a déjà ${serveur.approximate_member_count} membres : ` +
      "je ne touche pas à un serveur habité.",
  );
  process.exit(1);
}
const TOUS = G; // le rôle @everyone a l'identifiant du serveur
console.log(`Serveur ${serveur.name} (${G}), bot ${app.name}, clé publique ${app.verify_key}`);

// Le logo de grenOS, sur le serveur, l'application et le bot
const icone = readFileSync(new URL("./logo.png", import.meta.url));
const logo = `data:image/png;base64,${icone.toString("base64")}`;
await api("PATCH", "/applications/@me", {
  icon: logo,
  description:
    "Le bot de grenOS : /telecharger, /nouveautes, /aide, /grenos. https://grenos.vercel.app",
});
await api("PATCH", "/users/@me", { avatar: logo });
console.log("Logo posé sur l'application et le bot");

// 1. Table rase ---------------------------------------------------------------
// Sur une seconde passe, le mode Communauté protège ses salons : on le coupe
// le temps de tout effacer, l'étape 3 le rallume.
if (serveur.features.includes("COMMUNITY")) {
  await api("PUT", `/guilds/${G}/onboarding`, { enabled: false, prompts: [], default_channel_ids: [], mode: 0 }).catch(() => {});
  await api("PATCH", `/guilds/${G}`, {
    features: serveur.features.filter((f) => f !== "COMMUNITY"),
  });
}
for (const r of await api("GET", `/guilds/${G}/auto-moderation/rules`)) {
  await api("DELETE", `/guilds/${G}/auto-moderation/rules/${r.id}`);
}
for (const c of await api("GET", `/guilds/${G}/channels`)) {
  await api("DELETE", `/channels/${c.id}`);
}
for (const r of await api("GET", `/guilds/${G}/roles`)) {
  if (r.id !== TOUS && !r.managed) await api("DELETE", `/guilds/${G}/roles/${r.id}`);
}
console.log("Salons et rôles par défaut effacés");

// 2. Rôles ------------------------------------------------------------------
const roles = {};
async function role(cle, name, color, hoist = false) {
  roles[cle] = (await api("POST", `/guilds/${G}/roles`, {
    name, color, hoist, mentionable: false, permissions: "0",
  })).id;
}
await role("modo", "Modération", 0x6d5ff0, true);
await role("fr", "Français", 0x3b82f6);
await role("en", "English", 0x22c55e);
await role("joueur", "Joueur", 0xf97316);
await role("debutant", "Découvre Linux", 0x14b8a6);
await role("dev", "Développeur", 0xa855f7);
await role("beta", "Testeur bêta", 0xeab308);
await role("nvidia", "NVIDIA", 0x76b900);
await role("amd", "AMD", 0xed1c24);
await role("intel", "Intel", 0x0071c5);
console.log("Rôles créés");

// 3. Salons -----------------------------------------------------------------
const salons = {};
const lectureSeule = [{ id: TOUS, type: 0, deny: s(P.ecrire | P.creerFils | P.ecrireFils) }];
const reserve = (...cles) => [
  { id: TOUS, type: 0, deny: s(P.voir) },
  ...cles.map((c) => ({ id: roles[c], type: 0, allow: s(P.voir) })),
];

async function salon(cle, corps) {
  const c = await api("POST", `/guilds/${G}/channels`, corps);
  if (cle) salons[cle] = c.id;
  return c.id;
}
const categorie = (name, permission_overwrites) =>
  salon(null, { name, type: 4, permission_overwrites });

// Le mode Communauté exige un salon de règles et un salon pour les annonces de
// Discord avant tout le reste ; les annonces et forums n'existent qu'ensuite.
const accueil = await categorie("📌 Accueil");
await salon("regles", {
  name: "règles", type: 0, parent_id: accueil,
  topic: "Les règles du serveur. / Server rules.",
  permission_overwrites: lectureSeule,
});
const staff = await categorie("🔒 Staff", reserve("modo"));
await salon("mods", { name: "mods", type: 0, parent_id: staff, topic: "Entre modérateurs." });

const actuel = await api("GET", `/guilds/${G}`);
await api("PATCH", `/guilds/${G}`, {
  features: [...new Set([...(actuel.features ?? []), "COMMUNITY"])],
  verification_level: 1, // adresse e-mail vérifiée
  explicit_content_filter: 2, // analyse les images de tout le monde
  default_message_notifications: 1, // seulement les mentions
  rules_channel_id: salons.regles,
  public_updates_channel_id: salons.mods,
  safety_alerts_channel_id: salons.mods,
  preferred_locale: "fr",
  description:
    "La communauté de grenOS, un système Linux gratuit basé sur Debian : aide, nouveautés, captures et idées.",
  icon: logo,
});
console.log("Mode Communauté activé");

await salon("annonces", {
  name: "annonces", type: 5, parent_id: accueil,
  topic: "Les nouvelles versions et les grandes nouvelles de grenOS.",
  permission_overwrites: lectureSeule,
});
await salon("arrivees", {
  name: "arrivées", type: 0, parent_id: accueil,
  topic: "Dis bonjour aux nouveaux ! 👋",
});

const discussion = await categorie("💬 Discussion");
await salon("general", {
  name: "général", type: 0, parent_id: discussion,
  topic: "On parle de grenOS, de Linux et du reste.",
});
await salon("presentations", {
  name: "présentations", type: 0, parent_id: discussion,
  topic: "Présente-toi : d'où tu viens, ton PC, ce que tu fais avec grenOS.",
});
await salon("captures", {
  name: "captures", type: 0, parent_id: discussion,
  topic: "Montre ton bureau grenOS ! Une capture par message, c'est mieux.",
});
await salon("idees", {
  name: "idées", type: 15, parent_id: discussion,
  topic: "Une idée pour grenOS ? Un sujet par idée. Vote avec 👍.",
  default_reaction_emoji: { emoji_name: "👍" },
  available_tags: [
    { name: "Bureau", emoji_name: "🖥️" },
    { name: "Applications", emoji_name: "📦" },
    { name: "Jeux", emoji_name: "🎮" },
    { name: "Site", emoji_name: "🌐" },
    { name: "Acceptée", emoji_name: "✅", moderated: true },
  ],
});
await salon("hors-sujet", {
  name: "hors-sujet", type: 0, parent_id: discussion,
  topic: "Tout ce qui n'a rien à voir avec grenOS.",
});

const aide = await categorie("🆘 Aide");
await salon("aide", {
  name: "aide", type: 15, parent_id: aide,
  topic:
    "Un sujet par problème. Donne ton matériel, ce que tu as fait et ce qui s'est passé, avec une capture si possible.",
  available_tags: [
    { name: "Installation", emoji_name: "💿" },
    { name: "Pilotes", emoji_name: "🔌" },
    { name: "Jeux", emoji_name: "🎮" },
    { name: "Applications", emoji_name: "📦" },
    { name: "Wi-Fi / réseau", emoji_name: "📶" },
    { name: "Résolu", emoji_name: "✅" },
  ],
});
await salon("bugs", {
  name: "bugs", type: 15, parent_id: aide,
  topic: "Un bug ? Un sujet par bug : ce que tu faisais, ce qui s'est passé, ce que tu attendais.",
  available_tags: [
    { name: "Bureau", emoji_name: "🖥️" },
    { name: "GrenShell", emoji_name: "⌨️" },
    { name: "GrenLaunch", emoji_name: "🎮" },
    { name: "Mises à jour", emoji_name: "🔄" },
    { name: "Corrigé", emoji_name: "✅", moderated: true },
  ],
});

const jeux = await categorie("🎮 Jeux", reserve("joueur"));
await salon("jeux", { name: "jeux", type: 0, parent_id: jeux, topic: "À quoi tu joues sur grenOS ?" });
await salon("grenlaunch", {
  name: "grenlaunch", type: 0, parent_id: jeux,
  topic: "GrenLaunch, Steam, Heroic, jeux en nuage : astuces et compatibilité.",
});

const beta = await categorie("🧪 Bêta", reserve("beta"));
await salon("beta-tests", {
  name: "bêta-tests", type: 0, parent_id: beta,
  topic: "Les images bêta de grenos.vercel.app/beta : ce qui marche, ce qui casse.",
});

const dev = await categorie("🛠️ Développement", reserve("dev"));
await salon("dev", {
  name: "dev", type: 0, parent_id: dev,
  topic: "Le code de grenOS : github.com/Grenofar/grenOS",
});

const english = await categorie("🌍 English", reserve("en"));
await salon("english", {
  name: "english", type: 0, parent_id: english,
  topic: "Chat in English about grenOS. Help questions go to #aide, in English is fine.",
});

const vocal = await categorie("🔊 Vocal");
await salon("vocal", { name: "Salon vocal", type: 2, parent_id: vocal });
await salon("vocal-jeux", {
  name: "Jeux", type: 2, parent_id: vocal, permission_overwrites: reserve("joueur"),
});
console.log("Salons créés");

await api("PATCH", `/guilds/${G}`, {
  system_channel_id: salons.arrivees,
  system_channel_flags: 0b1010, // pas de messages de boost ni de conseils
});

// 4. Questionnaire d'accueil -------------------------------------------------
const option = (title, emoji_name, role_ids = [], channel_ids = [], description) => ({
  id: nouvelId(), title, emoji_name, role_ids, channel_ids,
  ...(description ? { description } : {}),
});
await api("PUT", `/guilds/${G}/onboarding`, {
  enabled: true,
  mode: 0,
  default_channel_ids: [
    salons.regles, salons.annonces, salons.arrivees, salons.general,
    salons.presentations, salons.captures, salons.idees, salons["hors-sujet"],
    salons.aide, salons.bugs, salons.vocal,
  ],
  prompts: [
    {
      id: nouvelId(), type: 0, title: "Quelle langue parles-tu ? / Which language do you speak?",
      single_select: false, required: true, in_onboarding: true,
      options: [
        option("Français", "🇫🇷", [roles.fr]),
        option("English", "🇬🇧", [roles.en], [salons.english]),
      ],
    },
    {
      id: nouvelId(), type: 0, title: "Qu'est-ce qui t'amène ici ?",
      single_select: false, required: false, in_onboarding: true,
      options: [
        option("Jouer", "🎮", [roles.joueur], [salons.jeux, salons.grenlaunch, salons["vocal-jeux"]],
          "Les jeux sous grenOS, GrenLaunch, le jeu en nuage"),
        option("Je découvre Linux", "🐣", [roles.debutant], [],
          "Pas de question bête : on t'aide"),
        option("Tester les versions bêta", "🧪", [roles.beta], [salons["beta-tests"]],
          "Essayer les images avant tout le monde"),
        option("Contribuer au code", "🛠️", [roles.dev], [salons.dev],
          "Le développement de grenOS"),
      ],
    },
    {
      id: nouvelId(), type: 0, title: "Quelle carte graphique as-tu ?",
      single_select: true, required: false, in_onboarding: true,
      options: [
        option("NVIDIA", "🟩", [roles.nvidia]),
        option("AMD", "🟥", [roles.amd]),
        option("Intel", "🟦", [roles.intel]),
      ],
    },
  ],
});
console.log("Questionnaire d'accueil en place");

// 5. AutoMod -----------------------------------------------------------------
const bloquer = [{ type: 1, metadata: { custom_message: "Message bloqué par la modération automatique." } }];
await api("POST", `/guilds/${G}/auto-moderation/rules`, {
  name: "Spam", event_type: 1, trigger_type: 3, actions: bloquer, enabled: true,
});
await api("POST", `/guilds/${G}/auto-moderation/rules`, {
  name: "Mentions en masse", event_type: 1, trigger_type: 5,
  trigger_metadata: { mention_total_limit: 5, mention_raid_protection_enabled: true },
  actions: bloquer, enabled: true,
});
await api("POST", `/guilds/${G}/auto-moderation/rules`, {
  name: "Insultes et contenu sexuel", event_type: 1, trigger_type: 4,
  trigger_metadata: { presets: [1, 2, 3] },
  actions: bloquer, enabled: true,
});
console.log("AutoMod en place");

// 6. Premiers messages ------------------------------------------------------
const VIOLET = 0x6d5ff0;
const regles = await api("POST", `/channels/${salons.regles}/messages`, {
  embeds: [
    {
      color: VIOLET,
      title: "📜 Les règles",
      description: [
        "**1. Respecte tout le monde.** Pas d'insultes, de harcèlement ni de discrimination.",
        "**2. Pas de spam ni de pub** sans l'accord de la modération.",
        "**3. Les demandes d'aide vont dans le forum #aide**, un sujet par problème.",
        "**4. Pas de contenu choquant, illégal ou piraté.**",
        "**5. Ne partage jamais de mot de passe, de jeton ou d'information personnelle**, ni les tiens ni ceux des autres.",
        "**6. Français ou anglais**, les deux sont bienvenus.",
        "",
        "La modération peut retirer un message ou exclure quelqu'un qui ne respecte pas ces règles.",
      ].join("\n"),
    },
    {
      color: VIOLET,
      title: "📜 Rules",
      description: [
        "**1. Respect everyone.** No insults, harassment or discrimination.",
        "**2. No spam or ads** without the moderators' approval.",
        "**3. Help requests go to the #aide forum**, one post per problem.",
        "**4. No shocking, illegal or pirated content.**",
        "**5. Never share passwords, tokens or personal information.**",
        "**6. French or English**, both are welcome.",
      ].join("\n"),
    },
  ],
});
await api("PUT", `/channels/${salons.regles}/pins/${regles.id}`);

const annonce = await api("POST", `/channels/${salons.annonces}/messages`, {
  embeds: [
    {
      color: VIOLET,
      title: "Bienvenue sur le Discord de grenOS !",
      url: "https://grenos.vercel.app",
      description: [
        "grenOS est un système Linux gratuit, basé sur Debian : un bureau écrit pour lui, un magasin d'applications en un clic, et tous tes jeux au même endroit.",
        "",
        "• **Télécharger** : https://grenos.vercel.app/download",
        "• **Code source** : https://github.com/Grenofar/grenOS",
        "• **Reddit** : https://www.reddit.com/r/grenOS",
        "",
        "Tape **/telecharger**, **/nouveautes**, **/aide** ou **/grenos** dans n'importe quel salon.",
      ].join("\n"),
    },
  ],
});
await api("PUT", `/channels/${salons.annonces}/pins/${annonce.id}`);
console.log("Règles et annonce publiées");

// 7. Commandes du bot ---------------------------------------------------------
await api("PUT", `/applications/${app.id}/guilds/${G}/commands`, [
  { name: "telecharger", description: "Où et comment télécharger grenOS" },
  {
    name: "nouveautes", description: "Les dernières nouveautés de grenOS",
    options: [{
      type: 4, name: "nombre", description: "Combien (1 à 5)",
      required: false, min_value: 1, max_value: 5,
    }],
  },
  { name: "aide", description: "Comment demander de l'aide" },
  { name: "grenos", description: "C'est quoi grenOS ? Les liens utiles" },
]);
console.log("Commandes du bot déclarées");
console.log("\nTerminé.");
