# Contributing to grenOS

Thanks for wanting to help! grenOS is a free Linux distribution built on Debian
13 (trixie), with its own desktop written in Rust, a one-click app store
(GrenPlace) and a games launcher (GrenLaunch).

You don't need to know everything below to start. Pick an issue labelled
[`good first issue`](https://github.com/Grenofar/grenOS/labels/good%20first%20issue),
say in a comment that you're taking it, and ask anything you need.

**Language:** most code comments and docs are in French, because the project
started in French. Issues, pull requests and reviews can be in **English or
French**, whichever you prefer.

## Ways to help without writing Rust

- **Test grenOS and tell us what happens.** The
  [VirtualBox machine](https://grenos.vercel.app/download) runs without
  touching your computer. On real hardware, reports about graphics cards,
  Wi-Fi cards and laptops are the most useful. Open an issue with your
  hardware and what worked or didn't.
- **The app catalog** (`linux/data/catalogue.json`): add an app, fix a
  description. You can also suggest an app through the form at
  <https://grenos.vercel.app/grenget>.
- **The games catalog** (`linux/config/includes.chroot/usr/share/grenos/jeux.json`):
  add a game, or update whether a game runs on Linux (anti-cheat status changes
  over time).
- **Translations**: most grenOS windows are only in French today.

## Where things live

| Path | What's in it |
|---|---|
| `linux/natif/` | the taskbar, the desktop, the sound panel: Rust + gtk-rs + x11rb, always running, so they must stay light |
| `linux/ui/` | `grenos-ui`: every big window (Settings, Files, GrenPlace, Games, grenHub, grenPerf, Updates…). `src/<page>.rs` holds the Tauri commands, `web/<page>.js` and `.css` the page |
| `linux/outils/` | the Rust tools: `grenget`, the installer engine, the bridge the windows call |
| `linux/data/catalogue.json` | the GrenPlace app catalog |
| `linux/config/` | the image itself, for Debian `live-build`: package list (`package-lists/grenos.list.chroot`, every line explained), hooks, and everything copied into the system (`includes.chroot/`) |
| `linux/tools/` | the checks (`verif-*.py`) and the packaging scripts |
| `createur/` | the USB stick maker for Windows |
| `apps/web/` | the website and dashboard (Next.js) |
| `kernel/` | the old from-scratch Rust kernel, **stopped since September 17, 2026**: no need to touch it |

The desktop runs on **X11**, with **Openbox** placing the windows and **picom**
as compositor on real hardware (never in a VM or without a graphics card).

## Look at a window without building anything

Every `grenos-ui` window opens in a normal browser, with fake data
(`linux/ui/web/apercu.js`):

```bash
python3 -m http.server 8000 --directory linux/ui/web
```

Then open <http://localhost:8000/#grenplace> (or `#jeux`, `#reglages`,
`#hub`, `#perf`, `#maj`…). After changing the part after `#`, reload the
page.

This is the fastest way to work on a page's look or behaviour.

## Build and test the Rust code

The CI compiles inside Debian trixie. The same commands work on your machine
with Docker, from the repository root:

```bash
docker run --rm -v "$PWD:/work" -w /work/linux/natif rust:1-trixie sh -ec 'apt-get update -qq && apt-get install -y -qq --no-install-recommends libgtk-3-dev build-essential pkg-config && cargo test --release'
```

```bash
docker run --rm -v "$PWD:/work" -w /work/linux/ui rust:1-trixie sh -ec 'apt-get update -qq && apt-get install -y -qq --no-install-recommends libwebkit2gtk-4.1-dev libxdo-dev libssl-dev librsvg2-dev build-essential pkg-config && cargo test'
```

On a Debian or Ubuntu machine, installing those same `-dev` packages lets you
run `cargo test` directly in `linux/natif` or `linux/ui`.

Before opening a pull request, run the checks the CI runs (Python 3, no
dependencies, a few seconds):

```bash
for f in accents catalogue desktop docs fenetres modeles outils recherches shell; do python3 linux/tools/verif-$f.py || echo "FAILED: $f"; done
```

Each check explains in its first lines what it refuses and why.

**The full image** (the ISO and the VirtualBox machine) is built by
GitHub Actions, not on your machine: about an hour, then the image is booted
in QEMU and photographed before anything is published.

## Pull requests

1. Fork the repository and create a branch with a short name
   (`fix/taskbar-clock`, `feat/catalog-cemu`).
2. Keep a pull request **about one thing**. Small and clear gets reviewed fast.
3. In the description, say **what you changed and how you tested it**
   (`cargo test`, the browser preview, a VM, your hardware…).
4. If your change is visible to people using grenOS, add an entry at the
   **top** of `linux/config/includes.chroot/usr/share/grenos/nouveautes.json`
   (the "What's new" list). French is preferred there; if you can't, write it
   in English and the maintainer will translate it.
5. Please **don't change `.github/workflows/`** in a pull request: open an issue
   first.

**About CI:** the workflows don't run automatically on pull requests from
forks yet. The maintainer runs them on your branch before merging, so don't
worry if you see no checks at first.

Commit messages follow `type(scope): summary`, for example
`fix(catalog): Cemu's logo points to its own icon`.

## Security

A security flaw must **not** be reported in a public issue. Use GitHub's
private advisory form:
<https://github.com/Grenofar/grenOS/security/advisories/new>
(details in [`.github/SECURITY.md`](.github/SECURITY.md)).

## Talk to us

- Discord: <https://discord.gg/jpjjDUQgMx>
- Reddit: [r/grenOS](https://www.reddit.com/r/grenOS)
- Or a comment on the issue you're working on.
