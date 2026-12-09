#!/bin/sh
# Essai de grenos-trousseau dans un trousseau FACTICE : son propre bus D-Bus,
# son propre dossier, de faux secrets. Le trousseau de la machine n'est jamais
# touché.
#
# Le scénario est celui du 8 décembre : un « Default_Keyring » à son propre mot
# de passe, fermé, et un « login » ouvert par la connexion. On ouvre l'ancien
# APRÈS le lancement du programme (comme la fenêtre habituelle), et on vérifie :
# les secrets sont dans login, à l'identique ; login est le trousseau par
# défaut ; l'ancien a disparu, son fichier est gardé à côté.
set -eu
command -v gnome-keyring-daemon >/dev/null || { echo "essai-trousseau : gnome-keyring absent, essai saute"; exit 0; }
command -v dbus-run-session >/dev/null || { echo "essai-trousseau : dbus-run-session absent, essai saute"; exit 0; }

ICI=$(cd "$(dirname "$0")/../.." && pwd)
# En Rust depuis le 9 decembre : compile par scripts/construire-outils.sh, ou
# donne par GRENOS_TROUSSEAU.
PROGRAMME="${GRENOS_TROUSSEAU:-$ICI/linux/config/includes.chroot/usr/lib/grenos/grenos-trousseau}"
case "$PROGRAMME" in /*) ;; *) PROGRAMME="$ICI/$PROGRAMME" ;; esac
[ -x "$PROGRAMME" ] || { echo "essai-trousseau : $PROGRAMME absent (scripts/construire-outils.sh)"; exit 1; }
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
mkdir -p "$TMP/home/.local/share/keyrings" "$TMP/run" "$TMP/bin"
chmod 700 "$TMP/run"
printf '#!/bin/sh\necho "grenos: $*"\n' > "$TMP/bin/grenos-dire"
chmod +x "$TMP/bin/grenos-dire"

# Rien ne doit mener au trousseau de la machine : ni son dossier de contrôle,
# ni son bus (dbus-run-session en ouvre un neuf).
unset GNOME_KEYRING_CONTROL SSH_AUTH_SOCK
export HOME="$TMP/home" XDG_DATA_HOME="$TMP/home/.local/share" \
       XDG_RUNTIME_DIR="$TMP/run" PATH="$TMP/bin:$PATH" PROGRAMME

cat > "$TMP/outil.py" <<'FIN'
import sys
import gi
gi.require_version("Gio", "2.0")
from gi.repository import Gio, GLib
bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
R = "/org/freedesktop/secrets"
def c(chemin, iface, m, p=None, t=None):
    return bus.call_sync("org.freedesktop.secrets", chemin, iface, m, p,
                         GLib.VariantType(t) if t else None, 0, 10000, None).unpack()
def session():
    return c(R, "org.freedesktop.Secret.Service", "OpenSession",
             GLib.Variant("(sv)", ("plain", GLib.Variant("s", ""))), "(vo)")[1]
def prop(chemin, iface, nom):
    return c(chemin, "org.freedesktop.DBus.Properties", "Get", GLib.Variant("(ss)", (iface, nom)), "(v)")[0]
SECRETS = {"Opera Safe Storage": b"cle-opera-factice", "Claude Safe Storage": b"cle-claude-factice"}
action = sys.argv[1]
if action == "remplir":
    s = session()
    for nom, valeur in SECRETS.items():
        props = {"org.freedesktop.Secret.Item.Label": GLib.Variant("s", nom),
                 "org.freedesktop.Secret.Item.Attributes": GLib.Variant("a{ss}", {"application": nom.split()[0].lower()})}
        c(R + "/collection/login", "org.freedesktop.Secret.Collection", "CreateItem",
          GLib.Variant("(a{sv}(oayays)b)", (props, (s, b"", valeur, "text/plain"), True)), "(oo)")
elif action == "ouvrir":
    s = session()
    c(R, "org.gnome.keyring.InternalUnsupportedGuiltRiddenInterface", "UnlockWithMasterPassword",
      GLib.Variant("(o(oayays))", (R + "/collection/" + sys.argv[2], (s, b"", sys.argv[3].encode(), "text/plain"))))
elif action == "alias":
    c(R, "org.freedesktop.Secret.Service", "SetAlias", GLib.Variant("(so)", ("default", R + "/collection/" + sys.argv[2])))
elif action == "verifier":
    s = session()
    defaut = c(R, "org.freedesktop.Secret.Service", "ReadAlias", GLib.Variant("(s)", ("default",)), "(o)")[0]
    collections = prop(R, "org.freedesktop.Secret.Service", "Collections")
    trouves = {}
    for el in prop(R + "/collection/login", "org.freedesktop.Secret.Collection", "Items"):
        trouves[prop(el, "org.freedesktop.Secret.Item", "Label")] = bytes(
            c(el, "org.freedesktop.Secret.Item", "GetSecret", GLib.Variant("(o)", (s,)), "((oayays))")[0][2])
    fautes = []
    if defaut != R + "/collection/login":
        fautes.append(f"defaut = {defaut}")
    if R + "/collection/Default_5fKeyring" in collections:
        fautes.append("l ancien trousseau est encore la")
    for nom, valeur in SECRETS.items():
        if trouves.get(nom) != valeur:
            fautes.append(f"{nom} absent ou different dans login")
    print("\n".join(fautes) if fautes else "ok")
    sys.exit(1 if fautes else 0)
FIN

dbus-run-session -- sh -eu -c '
  set -eu
  # Les démons de L ESSAI seulement : ceux dont l environnement porte notre
  # dossier d exécution factice. Ceux de la session ne sont jamais visés.
  demons() {
    for e in /proc/[0-9]*/environ; do
      d=${e%/environ}
      [ "$(cat "$d/comm" 2>/dev/null)" = gnome-keyring-d ] || continue
      tr "\0" "\n" < "$e" 2>/dev/null | grep -qx "XDG_RUNTIME_DIR=$XDG_RUNTIME_DIR" && echo "${d#/proc/}"
    done
  }
  tuer() { for p in $(demons); do kill "$p" 2>/dev/null || true; done; }
  T=$(dirname "$HOME")
  K="$XDG_DATA_HOME/keyrings"
  # 1. Un trousseau à son propre mot de passe, qu on renomme « Default_Keyring ».
  printf ancien | gnome-keyring-daemon --unlock --components=secrets >/dev/null
  python3 -I "$T/outil.py" remplir
  tuer
  for i in 1 2 3 4 5 6 7 8 9 10; do [ -z "$(demons)" ] && break; sleep 0.5; done
  mv "$K/login.keyring" "$K/Default_Keyring.keyring"
  echo Default_Keyring > "$K/default"
  # 2. La connexion : un « login » neuf, ouvert par le mot de passe de session.
  printf session | gnome-keyring-daemon --unlock --components=secrets >/dev/null
  python3 -I "$T/outil.py" alias Default_5fKeyring
  # 3. Le programme attend l ancien trousseau ; la « fenêtre » l ouvre 3 s après.
  GRENOS_TROUSSEAU_ATTENTE=60 "$PROGRAMME" &
  P=$!
  sleep 3
  python3 -I "$T/outil.py" ouvrir Default_5fKeyring ancien
  wait $P
  # 4. Le verdict.
  python3 -I "$T/outil.py" verifier
  test -f "$K/Default_Keyring.keyring.avant-login" && echo "copie de l ancien fichier : gardee"
  tuer
'
