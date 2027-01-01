<div align="center">

<img src="docs/captures/logo.png" alt="Logo de grenOS" width="120">

# grenOS

### Ton ordinateur, enfin à toi.

**Un système Linux gratuit basé sur Debian : un bureau écrit pour lui, un magasin d’applis en un clic, et tous tes jeux au même endroit.**

[![CI](https://img.shields.io/github/actions/workflow/status/Grenofar/grenOS/linux.yml?branch=main&label=CI&logo=github)](https://github.com/Grenofar/grenOS/actions/workflows/linux.yml)
[![Version](https://img.shields.io/github/v/release/Grenofar/grenOS?label=version&color=0a7bbb)](https://github.com/Grenofar/grenOS/releases/latest)
[![Site](https://img.shields.io/badge/site-grenos.vercel.app-111111?logo=vercel&logoColor=white)](https://grenos.vercel.app)
[![Discord](https://img.shields.io/badge/Discord-rejoindre-5865F2?logo=discord&logoColor=white)](https://discord.gg/jpjjDUQgMx)
[![Reddit](https://img.shields.io/badge/Reddit-r%2FgrenOS-FF4500?logo=reddit&logoColor=white)](https://www.reddit.com/r/grenOS)
[![TikTok](https://img.shields.io/badge/TikTok-%40grnfrscripts-000000?logo=tiktok&logoColor=white)](https://www.tiktok.com/@grnfrscripts)
[![Portfolio](https://img.shields.io/badge/portfolio-grnfr.vercel.app-8A2BE2)](https://grnfr.vercel.app)

<a href="https://grenos.vercel.app/download"><img src="https://img.shields.io/badge/⬇_Télécharger_grenOS_·_gratuit_·_1,6_Go-ec4899?style=for-the-badge" alt="Télécharger grenOS" height="42"></a>

[Site](https://grenos.vercel.app) · [Tout ce qu’il y a dedans](https://grenos.vercel.app/about) · [Documentation](https://grenos.vercel.app/documentation) · [English](README.md)

<br>

<img src="docs/captures/hero.webp" alt="grenOS : GrenLaunch, GrenPlace et les Réglages" width="100%">

</div>

<br>

## Pourquoi grenOS ?

<table>
<tr>
<td align="center" width="25%"><h3>🎮</h3><b>Tous tes jeux</b><br><sub>Steam, Epic, GOG, Roblox, Minecraft, émulateurs, dans un seul lanceur</sub></td>
<td align="center" width="25%"><h3>🛍️</h3><b>Applis en un clic</b><br><sub>417 applis dans le magasin, vérifiées à la source</sub></td>
<td align="center" width="25%"><h3>✨</h3><b>Ton prénom suffit</b><br><sub>Ton prénom, un mot de passe, et c’est prêt : aucune partition à choisir</sub></td>
<td align="center" width="25%"><h3>🔒</h3><b>Zéro télémétrie</b><br><sub>Tes données restent sur ta machine</sub></td>
</tr>
</table>

grenOS est fait pour toute la maison. Si tu n’es pas informaticien, tu n’as jamais besoin d’ouvrir un terminal. Si tu l’es, c’est **Debian trixie** dessous : `apt`, systemd et tous les tutoriels Linux marchent tels quels.

<br>

## 🎮 GrenLaunch : tous tes jeux au même endroit

<img src="docs/captures/grenlaunch.webp" alt="GrenLaunch" width="100%">

Steam, Epic et GOG par Heroic, Roblox par Sober, Minecraft, les émulateurs et le jeu en ligne. Un jeu installé dans Steam apparaît tout seul, et **chacun des 190 jeux du catalogue dit clairement s’il tourne sous Linux**, y compris ceux bloqués par un anti-triche.

<br>

## 🛍️ GrenPlace : le magasin d’applis

<table>
<tr>
<td width="55%"><img src="docs/captures/grenplace.webp" alt="GrenPlace"></td>
<td width="45%">

**417 applis, un clic sur « Installer ».**

Jeux, bureautique, création, internet, développement, IA… Chaque appli vient directement de Flathub ou de Debian : rien n’est stocké chez nous.

Tu préfères le terminal ? `grenget install discord` fait la même chose en une ligne.

</td>
</tr>
</table>

## 🎨 Un bureau écrit pour lui, pas un thème de plus

<table>
<tr>
<td width="45%">

La barre des tâches, le menu, le bureau, l’explorateur et les réglages sont **écrits pour grenOS** : la barre et le bureau en Rust natif, les grandes fenêtres en Rust et WebKit.

- Barre des tâches façon Windows **ou** dock flottant
- Jour et nuit, six couleurs d’accent
- Un thème « Performance » pour les petites machines
- Pas besoin de carte 3D : la souris reste fluide

</td>
<td width="55%"><img src="docs/captures/reglages.webp" alt="Réglages de grenOS"></td>
</tr>
</table>

## 🛠️ Tout ce qu’il faut, rien de plus

<table>
<tr>
<td width="50%" align="center"><img src="docs/captures/preparer-materiel.webp" alt="Préparer le matériel"><br><b>Préparer le matériel</b><br><sub>Trouve ton processeur, ta carte graphique et tes disques, et installe le pilote NVIDIA pour toi.</sub></td>
<td width="50%" align="center"><img src="docs/captures/mises-a-jour.webp" alt="Mises à jour"><br><b>Mises à jour</b><br><sub>Téléchargées en fond et installées au redémarrage, jamais pendant que tu travailles.</sub></td>
</tr>
<tr>
<td width="50%" align="center"><img src="docs/captures/grenai.webp" alt="GrenAI"><br><b>GrenAI</b><br><sub>Un assistant avec le modèle que tu choisis, qui peut tourner entièrement sur ton ordinateur.</sub></td>
<td width="50%">

**Et aussi**

- ⚡ **grenPerf** : la mémoire et le processeur appli par appli, « Libérer la RAM », un mode jeu réversible
- 💻 **grensh** : un terminal aux commandes lisibles (`Installer-App`, `Afficher-Systeme`) avec la complétion par Tab, et bash dessous
- 🔐 **Secure Boot peut rester activé** : shim signé par Microsoft, GRUB et noyau signés par Debian
- 🖥️ Démarre en **BIOS et en UEFI**

</td>
</tr>
</table>

<br>

## 🚀 L’essayer en 3 étapes

| Étape | Comment |
|---|---|
| **1. Télécharger** | La **[machine VirtualBox](https://grenos.vercel.app/download)** pour essayer sans rien toucher, l’**ISO** pour une clé USB, ou le **créateur de clé** pour Windows qui fait tout pour toi. |
| **2. Taper ton prénom** | Le premier écran demande un prénom : il devient ton compte et ton dossier personnel. Puis un mot de passe, qui protège ton PC. |
| **3. Le bureau s’ouvre** | Les mises à jour arrivent ensuite toutes seules : tu ne retélécharges jamais grenOS. |

<div align="center">

<a href="https://grenos.vercel.app/download"><img src="https://img.shields.io/badge/⬇_Télécharger_grenOS_·_gratuit_·_sans_compte-ec4899?style=for-the-badge" alt="Télécharger grenOS" height="42"></a>

</div>

### ✅ Vérifié avant chaque version

Chaque image est **construite, démarrée et photographiée par une machine** avant d’être publiée : le bureau s’ouvre, le démarrage UEFI passe, la mise à jour s’installe, et elle démarre sans disque ni carte réseau. Sans ces cinq preuves, elle ne sort pas.

### 💻 Vu fonctionner sur de vrais PC

- **Le Wi-Fi** fonctionne : se connecter, retenir le réseau, s’y reconnecter seul.
- **L’installation sur un disque** fonctionne, NVMe compris, et la machine installée reçoit les mises à jour.

### 💡 À savoir avant de télécharger

- **Essaie d’abord depuis la clé** : tu verras tout de suite si ton Wi-Fi, ton son et ton écran marchent, sans rien installer. Une carte Wi-Fi rare ou toute récente peut encore manquer de pilote.
- **Sauvegarde tes fichiers** avant d’installer, comme pour n’importe quel système. La machine VirtualBox, elle, ne risque rien.

<br>

> **Ton grenOS date d’avant le 2 décembre 2026 et ne trouve plus de mises à jour ?** Ouvre un terminal et lance ces deux lignes, une seule fois :
> ```bash
> curl -fsSLo passer.sh https://raw.githubusercontent.com/Grenofar/grenOS/main/scripts/passer-a-github.sh
> sudo sh passer.sh
> ```
> Elles changent l’adresse des mises à jour, vérifient la clé, puis mettent ton PC à jour.

## 💬 Rejoindre la communauté

<div align="center">

[![Discord](https://img.shields.io/badge/Discord-Rejoindre_le_serveur-5865F2?style=for-the-badge&logo=discord&logoColor=white)](https://discord.gg/jpjjDUQgMx)
[![Reddit](https://img.shields.io/badge/Reddit-r%2FgrenOS-FF4500?style=for-the-badge&logo=reddit&logoColor=white)](https://www.reddit.com/r/grenOS)
[![TikTok](https://img.shields.io/badge/TikTok-%40grnfrscripts-000000?style=for-the-badge&logo=tiktok&logoColor=white)](https://www.tiktok.com/@grnfrscripts)

Un bug, une idée ? [Ouvre une issue](https://github.com/Grenofar/grenOS/issues). Envie d’aider ? Lis le [guide pour contribuer](docs/CONTRIBUER.md).

### ⭐ Si grenOS te donne envie de l’essayer, mets-lui une étoile : ça aide d’autres gens à le trouver.

</div>

<br>

<details>
<summary><b>Pour les développeurs : comment le dépôt est rangé</b></summary>

<br>

| Dossier | Ce qu’il contient |
|---|---|
| [`linux/`](linux/) | l’image grenOS : la configuration Debian live-build, le bureau en Rust natif, les applis |
| [`createur/`](createur/) | le créateur de clé USB pour Windows |
| [`apps/web/`](apps/web/) | le site et son tableau de bord (Next.js) |
| [`agents/`](agents/), [`worker/`](worker/) | l’équipe d’agents IA qui aide à construire grenOS |
| [`docs/`](docs/) | architecture, décisions, spécifications |

grenOS est construit avec des agents IA comme outils, supervisés depuis un site, et jugé par la CI seule : [comment marche la fabrique](docs/FABRIQUE.md).

</details>

## Licence

grenOS © 2026 Grenofar. Logiciel libre sous [GNU GPL v3 ou ultérieure](LICENSE) : tu peux l’utiliser, l’étudier, le partager et le modifier, à condition que ce que tu redistribues reste sous la même licence, avec son code source, et garde la mention du droit d’auteur. Le pilote de l’adaptateur Xbox ([`linux/adaptateur-xbox/`](linux/adaptateur-xbox/)) est en GPL-2.0-or-later, comme xow dont il est la réécriture. Les programmes et polices que grenOS embarque gardent leur propre licence.
