// Le bot Discord de grenOS.
//
// Discord appelle cette adresse à chaque commande tapée sur le serveur
// (`/telecharger`, `/nouveautes`, `/actualite`...). Rien ne tourne en
// continu : pas de connexion ouverte à garder, donc rien à relancer ni à
// renouveler, et Vercel ne facture rien. Les commandes elles-mêmes sont
// déclarées par scripts/discord/commandes.mjs. Voir docs/discord-bot.md.
import { createPublicKey, verify } from "node:crypto";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

// Clé publique de l'application Discord : elle sert à vérifier que l'appel
// vient bien de Discord. Publique par nature (affichée dans le portail
// développeur), elle peut vivre dans le code.
const CLE_PUBLIQUE =
  process.env.DISCORD_PUBLIC_KEY ?? "81f1c124f27c415321993dabe2ca41b06d9b2a71183e8694da32ffb94edc98cd";

const SITE = "https://grenos.vercel.app";
const DEPOT = "https://github.com/Grenofar/grenOS";
const NOUVEAUTES =
  "https://raw.githubusercontent.com/Grenofar/grenOS/main/linux/config/includes.chroot/usr/share/grenos/nouveautes.json";
const ACTUALITE = `${SITE}/actualite.json`;
const VIOLET = 0x6d5ff0;

// Une clé Ed25519 brute de 32 octets, enveloppée en SPKI pour node:crypto.
const ENTETE_SPKI = Buffer.from("302a300506032b6570032100", "hex");

function signatureValide(corps: string, signature: string, horodatage: string) {
  try {
    const cle = createPublicKey({
      key: Buffer.concat([ENTETE_SPKI, Buffer.from(CLE_PUBLIQUE, "hex")]),
      format: "der",
      type: "spki",
    });
    return verify(
      null,
      Buffer.from(horodatage + corps),
      cle,
      Buffer.from(signature, "hex"),
    );
  } catch {
    return false;
  }
}

type Encart = {
  title: string;
  description?: string;
  url?: string;
  color?: number;
  fields?: { name: string; value: string; inline?: boolean }[];
  footer?: { text: string };
};

function repondre(encart: Encart, privee = false) {
  return Response.json({
    type: 4,
    data: {
      embeds: [{ color: VIOLET, ...encart }],
      flags: privee ? 64 : 0,
    },
  });
}

type Nouveaute = { date: string; genre: string; titre: string; texte: string };

async function dernieresNouveautes(nombre: number): Promise<Nouveaute[]> {
  const reponse = await fetch(NOUVEAUTES, { next: { revalidate: 600 } });
  if (!reponse.ok) return [];
  const json = (await reponse.json()) as { nouveautes?: Nouveaute[] };
  return (json.nouveautes ?? []).slice(0, nombre);
}

// Les sujets de la page /actualite du site, que scripts/discord/actualite.mjs
// recopie aussi dans #nouveautes et #annonces.
type Sujet = {
  id: string;
  genre: "probleme" | "nouveau" | "annonce";
  quand: { fr: string };
  titre: { fr: string };
  texte: { fr: string };
};

async function actualite(): Promise<Sujet[]> {
  const reponse = await fetch(ACTUALITE, { next: { revalidate: 300 } });
  if (!reponse.ok) return [];
  const json = (await reponse.json()) as { sujets?: Sujet[] };
  return json.sujets ?? [];
}

const ICONE = { probleme: "⚠️", nouveau: "✨", annonce: "📢" } as const;

function couper(texte: string, max: number) {
  return texte.length <= max ? texte : texte.slice(0, max - 1).trimEnd() + "…";
}

async function commande(nom: string, options: { name: string; value: unknown }[]) {
  switch (nom) {
    case "telecharger":
      return repondre({
        title: "Télécharger grenOS",
        url: `${SITE}/download`,
        description:
          `L'image ISO est sur **${SITE}/download**.\n\n` +
          "1. Télécharge l'ISO.\n" +
          "2. Copie-la sur une clé USB avec **Ventoy** ou **balenaEtcher**.\n" +
          "3. Démarre le PC sur la clé (touche F12, F2 ou Échap au démarrage).\n\n" +
          "Un souci ? Ouvre un sujet dans le forum **#aide**.",
      });

    case "nouveautes": {
      const nombre = Math.min(
        Math.max(Number(options.find((o) => o.name === "nombre")?.value ?? 3), 1),
        5,
      );
      const liste = await dernieresNouveautes(nombre);
      if (liste.length === 0) {
        return repondre(
          { title: "Nouveautés", description: "Impossible de lire les nouveautés pour l'instant." },
          true,
        );
      }
      return repondre({
        title: "Les dernières nouveautés de grenOS",
        url: `${DEPOT}/commits/main`,
        fields: liste.map((n) => ({
          name: `${n.genre === "correctif" ? "🔧" : "✨"} ${couper(n.titre, 240)}`,
          value: `${couper(n.texte, 900)}\n*${n.date}*`,
        })),
      });
    }

    case "actualite": {
      const sujets = (await actualite()).slice(0, 8);
      if (sujets.length === 0) {
        return repondre(
          { title: "Actualité", description: "Impossible de lire l'actualité pour l'instant." },
          true,
        );
      }
      return repondre({
        title: "Ce qui se passe en ce moment",
        url: `${SITE}/actualite`,
        fields: sujets.map((s) => ({
          name: `${ICONE[s.genre] ?? "📢"} ${couper(s.titre.fr, 240)}`,
          value: `${couper(s.texte.fr, 400)}\n*${s.quand.fr}*`,
        })),
      });
    }

    case "aide":
      return repondre({
        title: "Besoin d'aide ?",
        description:
          "Ouvre un sujet dans le forum **#aide** et donne :\n" +
          "• ton matériel (carte graphique, PC portable ou fixe) ;\n" +
          "• ce que tu as fait, et ce qui s'est passé ;\n" +
          "• une capture d'écran si tu peux.\n\n" +
          `Documentation : ${SITE}/documentation`,
      });

    case "grenos":
      return repondre({
        title: "grenOS",
        url: SITE,
        description:
          "Un système Linux gratuit, basé sur Debian : un bureau écrit pour lui, " +
          "un magasin d'applications en un clic, et tous tes jeux au même endroit.",
        fields: [
          { name: "Site", value: SITE, inline: true },
          { name: "Code source", value: DEPOT, inline: true },
          { name: "Reddit", value: "https://www.reddit.com/r/grenOS", inline: true },
        ],
      });

    default:
      return repondre({ title: "Commande inconnue", description: `/${nom}` }, true);
  }
}

export async function POST(requete: Request) {
  const signature = requete.headers.get("x-signature-ed25519");
  const horodatage = requete.headers.get("x-signature-timestamp");
  const corps = await requete.text();

  if (!signature || !horodatage || !signatureValide(corps, signature, horodatage)) {
    return new Response("signature invalide", { status: 401 });
  }

  const interaction = JSON.parse(corps) as {
    type: number;
    data?: { name: string; options?: { name: string; value: unknown }[] };
  };

  // 1 = PING : Discord vérifie que l'adresse répond.
  if (interaction.type === 1) return Response.json({ type: 1 });

  // 2 = commande slash
  if (interaction.type === 2 && interaction.data) {
    return commande(interaction.data.name, interaction.data.options ?? []);
  }

  return new Response("type d'interaction non géré", { status: 400 });
}
