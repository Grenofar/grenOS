<div align="center">

<img src="docs/captures/logo.png" alt="grenOS logo" width="120">

# grenOS

### Your computer, finally yours.

**A free Linux system built on Debian: a desktop written for it, a one-click app store, and all your games in one place.**

[![CI](https://img.shields.io/github/actions/workflow/status/Grenofar/grenOS/linux.yml?branch=main&label=CI&logo=github)](https://github.com/Grenofar/grenOS/actions/workflows/linux.yml)
[![Version](https://img.shields.io/github/v/release/Grenofar/grenOS?label=version&color=0a7bbb)](https://github.com/Grenofar/grenOS/releases/latest)
[![Site](https://img.shields.io/badge/site-grenos.vercel.app-111111?logo=vercel&logoColor=white)](https://grenos.vercel.app)
[![Discord](https://img.shields.io/badge/Discord-join-5865F2?logo=discord&logoColor=white)](https://discord.gg/jpjjDUQgMx)
[![Reddit](https://img.shields.io/badge/Reddit-r%2FgrenOS-FF4500?logo=reddit&logoColor=white)](https://www.reddit.com/r/grenOS)
[![TikTok](https://img.shields.io/badge/TikTok-%40grnfrscripts-000000?logo=tiktok&logoColor=white)](https://www.tiktok.com/@grnfrscripts)
[![Portfolio](https://img.shields.io/badge/portfolio-grnfr.vercel.app-8A2BE2)](https://grnfr.vercel.app)

<a href="https://grenos.vercel.app/download"><img src="https://img.shields.io/badge/⬇_Download_grenOS_·_free_·_1.6_GB-ec4899?style=for-the-badge" alt="Download grenOS" height="42"></a>

[Website](https://grenos.vercel.app) · [What's inside](https://grenos.vercel.app/about) · [Documentation](https://grenos.vercel.app/documentation) · [Français](README.fr.md)

<br>

<img src="docs/captures/hero.webp" alt="grenOS: GrenLaunch, GrenPlace and Settings" width="100%">

</div>

<br>

## Why grenOS?

<table>
<tr>
<td align="center" width="25%"><h3>🎮</h3><b>All your games</b><br><sub>Steam, Epic, GOG, Roblox, Minecraft, emulators, in one launcher</sub></td>
<td align="center" width="25%"><h3>🛍️</h3><b>One-click apps</b><br><sub>417 apps in the store, checked at the source</sub></td>
<td align="center" width="25%"><h3>✨</h3><b>Just type your name</b><br><sub>Your name, a password, and you are ready: no partition to choose</sub></td>
<td align="center" width="25%"><h3>🔒</h3><b>Zero telemetry</b><br><sub>Your data stays on your machine</sub></td>
</tr>
</table>

grenOS is for the whole household. If you are not a techie, you never have to open a terminal. If you are, it's **Debian trixie** underneath: `apt`, systemd and every Linux tutorial work as they are.

<br>

## 🎮 GrenLaunch: all your games, one place

<img src="docs/captures/grenlaunch.webp" alt="GrenLaunch" width="100%">

Steam, Epic and GOG through Heroic, Roblox through Sober, Minecraft, emulators and cloud gaming. A game you install in Steam shows up on its own, and **each of the 190 games in the catalog says plainly whether it runs on Linux**, including the ones blocked by anti-cheat.

<br>

## 🛍️ GrenPlace: the app store

<table>
<tr>
<td width="55%"><img src="docs/captures/grenplace.webp" alt="GrenPlace"></td>
<td width="45%">

**417 apps, one click on “Install”.**

Games, office, creation, internet, development, AI… Every app comes straight from Flathub or Debian: nothing is stored on our side.

Prefer the terminal? `grenget install discord` does the same thing in one line.

</td>
</tr>
</table>

## 🎨 A desktop written for it, not re-skinned

<table>
<tr>
<td width="45%">

The taskbar, the menu, the desktop, the file explorer and the settings are **written for grenOS**: the taskbar and desktop in native Rust, the big windows in Rust and WebKit.

- Windows-style taskbar **or** floating dock
- Day and night, six accent colors
- A “Performance” theme for small machines
- No 3D card needed: the mouse stays smooth

</td>
<td width="55%"><img src="docs/captures/reglages.webp" alt="grenOS Settings"></td>
</tr>
</table>

## 🛠️ Everything you need, nothing more

<table>
<tr>
<td width="50%" align="center"><img src="docs/captures/preparer-materiel.webp" alt="Prepare hardware"><br><b>Prepare hardware</b><br><sub>Finds your processor, graphics card and disks, and installs the NVIDIA driver for you.</sub></td>
<td width="50%" align="center"><img src="docs/captures/mises-a-jour.webp" alt="Updates"><br><b>Updates</b><br><sub>Downloaded in the background and installed at restart, never while you work.</sub></td>
</tr>
<tr>
<td width="50%" align="center"><img src="docs/captures/grenai.webp" alt="GrenAI"><br><b>GrenAI</b><br><sub>An assistant with the model you choose, which can run entirely on your computer.</sub></td>
<td width="50%">

**And also**

- ⚡ **grenPerf**: memory and CPU app by app, “Free up RAM”, a reversible game mode
- 💻 **grensh**: a terminal with readable commands (`Installer-App`, `Afficher-Systeme`) and Tab completion, with bash underneath
- 🔐 **Secure Boot can stay on**: Microsoft-signed shim, Debian-signed GRUB and kernel
- 🖥️ Boots in **BIOS and UEFI**

</td>
</tr>
</table>

<br>

## 🚀 Try it in 3 steps

| Step | How |
|---|---|
| **1. Download** | The **[VirtualBox machine](https://grenos.vercel.app/download)** to try it without touching anything, the **ISO** for a USB stick, or the **USB stick maker** for Windows that does everything for you. |
| **2. Type your name** | The first screen asks for a name: it becomes your account and your home folder. Then a password, which protects your PC. |
| **3. The desktop opens** | Updates then arrive on their own: you never download grenOS again. |

<div align="center">

<a href="https://grenos.vercel.app/download"><img src="https://img.shields.io/badge/⬇_Download_grenOS_·_free_·_no_account-ec4899?style=for-the-badge" alt="Download grenOS" height="42"></a>

</div>

### ✅ Tested before every release

Every image is **built, booted and photographed by a machine** before it is published: the desktop opens, UEFI boot passes, the update installs, and it boots with no disk and no network card. Without those five proofs, it is not released.

### 💻 Seen working on real PCs

- **Wi-Fi** works: connect, remember the network, reconnect on its own.
- **Installing to a disk** works, NVMe included, and the installed machine receives updates.

### 💡 Good to know before you download

- **Try it from the USB stick first**: you see right away whether your Wi-Fi, sound and screen work, with nothing installed. A rare or brand-new Wi-Fi card may still lack a driver.
- **Back up your files** before installing, as with any system. The VirtualBox machine is safe.

<br>

> **Installed grenOS before 2 December 2026 and it no longer finds updates?** Open a terminal and run these two lines, once:
> ```bash
> curl -fsSLo passer.sh https://raw.githubusercontent.com/Grenofar/grenOS/main/scripts/passer-a-github.sh
> sudo sh passer.sh
> ```
> They change the update address, check the key, then update your PC.

## 💬 Join the community

<div align="center">

[![Discord](https://img.shields.io/badge/Discord-Join_the_server-5865F2?style=for-the-badge&logo=discord&logoColor=white)](https://discord.gg/jpjjDUQgMx)
[![Reddit](https://img.shields.io/badge/Reddit-r%2FgrenOS-FF4500?style=for-the-badge&logo=reddit&logoColor=white)](https://www.reddit.com/r/grenOS)
[![TikTok](https://img.shields.io/badge/TikTok-%40grnfrscripts-000000?style=for-the-badge&logo=tiktok&logoColor=white)](https://www.tiktok.com/@grnfrscripts)

Found a bug or have an idea? [Open an issue](https://github.com/Grenofar/grenOS/issues). Want to help? Read the [contributor guide](docs/CONTRIBUER.md).

### ⭐ If grenOS makes you want to try it, give it a star: it helps other people find it.

</div>

<br>

<details>
<summary><b>For developers: how this repository is organized</b></summary>

<br>

| Folder | What's in it |
|---|---|
| [`linux/`](linux/) | the grenOS image: Debian live-build config, the native Rust desktop, the apps |
| [`createur/`](createur/) | the USB stick maker for Windows |
| [`apps/web/`](apps/web/) | the website and its dashboard (Next.js) |
| [`agents/`](agents/), [`worker/`](worker/) | the AI agent team that helps build grenOS |
| [`docs/`](docs/) | architecture, decisions, specs |

grenOS is built with AI agents as tools, supervised from a website, and judged by CI alone: [how the factory works](docs/FABRIQUE.md).

</details>

## License

grenOS © 2026 Grenofar. Free software under the [GNU GPL v3 or later](LICENSE): you may use, study, share and modify it, as long as what you redistribute stays under the same license, with its source code, and keeps the copyright notice. The Xbox adapter driver ([`linux/adaptateur-xbox/`](linux/adaptateur-xbox/)) is GPL-2.0-or-later, like xow, which it rewrites. The programs and fonts grenOS ships keep their own licenses.
