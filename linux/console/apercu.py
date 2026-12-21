#!/usr/bin/env python3
"""grenOS Console — servir la maquette sur un port local, pour l'essayer dans
un navigateur avec une manette (API Gamepad).

    python3 linux/console/apercu.py            # http://127.0.0.1:8770
    python3 linux/console/apercu.py 9000

Sert linux/console/web/, plus deux choses prises dans le dépôt tel qu'il est :
  /catalogue/jeux.json  le catalogue de GrenLaunch
  /polices/…            les polices de l'interface de grenOS
Rien n'est écrit, rien n'est lancé : les actions de la maquette sont simulées
(voir web/pont.js). N'écoute que sur 127.0.0.1.
"""
import functools
import http.server
import pathlib
import sys

ICI = pathlib.Path(__file__).resolve().parent
LINUX = ICI.parent
WEB = ICI / "web"
CORRESPONDANCES = {
    "/catalogue/jeux.json": LINUX / "config/includes.chroot/usr/share/grenos/jeux.json",
}
POLICES = LINUX / "ui/web/polices"


class Gestion(http.server.SimpleHTTPRequestHandler):
    def translate_path(self, chemin):
        propre = chemin.split("?", 1)[0].split("#", 1)[0]
        if propre in CORRESPONDANCES:
            return str(CORRESPONDANCES[propre])
        if propre.startswith("/polices/"):
            nom = pathlib.PurePosixPath(propre).name
            return str(POLICES / nom)
        return super().translate_path(chemin)

    def end_headers(self):
        # La maquette change souvent : jamais de cache.
        self.send_header("Cache-Control", "no-store")
        super().end_headers()

    def log_message(self, *a):
        pass


def main():
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 8770
    gestion = functools.partial(Gestion, directory=str(WEB))
    with http.server.ThreadingHTTPServer(("127.0.0.1", port), gestion) as serveur:
        print(f"grenOS Console (maquette) : http://127.0.0.1:{port}", flush=True)
        serveur.serve_forever()


if __name__ == "__main__":
    main()
