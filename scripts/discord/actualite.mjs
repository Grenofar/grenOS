#!/usr/bin/env node
// Recopie l'actualité du site (https://grenos.vercel.app/actualite) sur Discord.
//
//   node --env-file=.env.discord scripts/discord/actualite.mjs            # poste ce qui manque
//   node --env-file=.env.discord scripts/discord/actualite.mjs --essai    # montre sans poster
//   node --env-file=.env.discord scripts/discord/actualite.mjs --sans-mention
//
// Le site publie ses sujets dans /actualite.json, chacun avec un `id` stable.
// Ce script ne garde aucun état : il relit les derniers messages du bot dans
// les salons, où chaque encart porte « actualite:<id> » en pied, et ne poste
// que les sujets qu'il n'y trouve pas. Le relancer ne double donc rien.
//
// Une nouveauté va dans #nouveautes (mention 🔔 Nouveautés), une annonce ou un
// problème dans #annonces (mention 🔔 Annonces). Il part à chaque push de
// lib/actualite.ts sur le site (sa tâche discord-actualite.yml), et la tâche
// .github/workflows/discord-actualite.yml d'ici repasse toutes les 30 minutes
// pour le cas où cet envoi aurait raté.
// Voir docs/discord-bot.md.

import { readFileSync } from "node:fs";

const JETON = process.env.DISCORD_TOKEN;
if (!JETON) {
  console.error("DISCORD_TOKEN manque : mets-le dans .env.discord (ou en secret GitHub)");
  process.exit(1);
}
const ESSAI = process.argv.includes("--essai");
const SANS_MENTION = process.argv.includes("--sans-mention");

const API = "https://discord.com/api/v10";
const SITE = "https://grenos.vercel.app";
const SOURCE = process.env.ACTUALITE_SOURCE ?? `${SITE}/actualite.json`;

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
    const json = r.status === 204 ? null : await r.json().catch(() => null);
    if (!r.ok) throw new Error(`${methode} ${chemin} : ${r.status} ${JSON.stringify(json)}`);
    return json;
  }
}

// Les salons et rôles se retrouvent par leur nom : l'installateur les recrée
// avec de nouveaux identifiants, le nom, lui, reste.
const STYLE = {
  nouveau: { salon: "nouveautes", role: "Nouveautés", couleur: 0x4ade80, icone: "✨", nom: "Nouveau" },
  annonce: { salon: "annonces", role: "Annonces", couleur: 0x60a5fa, icone: "📢", nom: "Annonce" },
  probleme: { salon: "annonces", role: "Annonces", couleur: 0xff6b6b, icone: "⚠️", nom: "Problème" },
};
// « ✨│nouveautés » → « nouveautes » : sans l'icône ni les accents.
const nu = (nom) => nom.split("│").pop().trim().normalize("NFD").replace(/\p{M}/gu, "");

function lien(href) {
  return href.startsWith("http") ? href : SITE + href;
}

function encart(s) {
  const st = STYLE[s.genre] ?? STYLE.annonce;
  const lignes = [s.texte.fr];
  if (s.bouton) lignes.push("", `👉 [${s.bouton.fr}](${lien(s.bouton.href)})`);
  return {
    color: st.couleur,
    author: { name: `${st.icone} ${st.nom} · ${s.quand.fr}${s.touche ? ` · ${s.touche.fr}` : ""}` },
    title: s.titre.fr.slice(0, 256),
    url: `${SITE}/actualite`,
    description: lignes.join("\n").slice(0, 4000),
    footer: { text: `actualite:${s.id}` },
  };
}

// Une adresse, ou un fichier : la tâche du site, lancée à chaque push de
// lib/actualite.ts, passe le JSON qu'elle vient d'en tirer, sans attendre
// que Vercel ait déployé.
async function lireSource() {
  if (!/^https?:/.test(SOURCE)) return JSON.parse(readFileSync(SOURCE, "utf8"));
  const reponse = await fetch(SOURCE, { headers: { "Cache-Control": "no-cache" } });
  if (!reponse.ok) throw new Error(`${SOURCE} : HTTP ${reponse.status}`);
  return reponse.json();
}
const { sujets } = await lireSource();
console.log(`${sujets.length} sujet(s) sur ${SOURCE}`);

const moi = await api("GET", "/users/@me");
const [serveur] = await api("GET", "/users/@me/guilds");
const salons = await api("GET", `/guilds/${serveur.id}/channels`);
const roles = await api("GET", `/guilds/${serveur.id}/roles`);
const salon = (nom) => salons.find((c) => nu(c.name) === nom);
const role = (nom) => roles.find((r) => r.name.replace(/^\S+\s/, "") === nom);

// Ce qui est déjà posté : les 100 derniers messages du bot dans chaque salon.
const dejaPostes = new Set();
for (const nom of new Set(Object.values(STYLE).map((s) => s.salon))) {
  const c = salon(nom);
  if (!c) throw new Error(`salon #${nom} introuvable`);
  for (const m of await api("GET", `/channels/${c.id}/messages?limit=100`)) {
    if (m.author?.id !== moi.id) continue;
    for (const e of m.embeds ?? []) {
      const id = e.footer?.text?.match(/^actualite:(.+)$/)?.[1];
      if (id) dejaPostes.add(id);
    }
  }
}

// Du bas de la page vers le haut : sur Discord, le plus récent arrive en dernier.
const aPoster = sujets.filter((s) => !dejaPostes.has(s.id)).reverse();
if (aPoster.length === 0) {
  console.log("Rien de nouveau : Discord est à jour.");
  process.exit(0);
}

for (const s of aPoster) {
  const st = STYLE[s.genre] ?? STYLE.annonce;
  const c = salon(st.salon);
  const r = role(st.role);
  console.log(`${ESSAI ? "[essai] " : ""}#${st.salon} ← ${s.id} : ${s.titre.fr}`);
  if (ESSAI) continue;
  const mention = !SANS_MENTION && r;
  await api("POST", `/channels/${c.id}/messages`, {
    content: mention ? `<@&${r.id}>` : undefined,
    allowed_mentions: { roles: mention ? [r.id] : [] },
    embeds: [encart(s)],
  });
}
console.log(`${aPoster.length} sujet(s) ${ESSAI ? "à poster" : "posté(s)"}.`);
