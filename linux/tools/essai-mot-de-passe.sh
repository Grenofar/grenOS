#!/bin/sh
# Le mot de passe de la machine (1er janvier 2027) : les vrais grenos-compte,
# grenos-sans-mdp et grenos-exiger-mdp, sur un faux disque, avec de faux
# chpasswd, getent, passwd et grenos-ui. Rien de cette machine n'est touché.
#   sh linux/tools/essai-mot-de-passe.sh
set -u
RACINE="$(cd "$(dirname "$0")/.." && pwd)"
L="$RACINE/config/includes.chroot/usr/lib/grenos"
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
FAUTES=0; CAS=0
juste() { # nom, attendu, obtenu
    CAS=$((CAS + 1))
    if [ "$2" = "$3" ]; then echo "  [ok] $1"; else
        echo "  [FAUTE] $1 : attendu « $2 », obtenu « $3 »"; FAUTES=$((FAUTES + 1)); fi
}
mkdir -p "$T/bin" "$T/m/usr/share/xgreeters" "$T/run"
export T GRENOS_PATH="$T/bin:/usr/bin:/bin" GRENOS_RACINE="$T/m" GRENOS_LIGNE="$T/cmdline" GRENOS_SANS_MDP="$L/grenos-sans-mdp"
SUDO="$T/m/etc/sudoers.d/grenos-identite"; DM="$T/m/etc/lightdm/lightdm.conf"
disque() { echo "BOOT_IMAGE=/vmlinuz quiet" > "$T/cmdline"; }
cle() { echo "BOOT_IMAGE=/vmlinuz boot=live quiet" > "$T/cmdline"; }

# lea administre, tom non. Leurs empreintes sont dans $T/shadow ; les membres du
# groupe, dans $T/groupe.
cat > "$T/bin/getent" <<'FAUX'
#!/bin/sh
case "$1 $2" in
    "passwd lea") echo "lea:x:1000:1000::/home/lea:/bin/bash" ;;
    "passwd tom") echo "tom:x:1001:1001::/home/tom:/bin/bash" ;;
    "shadow "*) grep "^$2:" "$T/shadow" ;;
    "group sudo") echo "sudo:x:27:lea" ;;
    "group grenos-cle") echo "grenos-cle:x:991:" ;;
    "group grenos-sans-mdp") echo "grenos-sans-mdp:x:990:$(paste -sd, "$T/groupe")" ;;
    *) exit 2 ;;
esac
FAUX
cat > "$T/bin/id" <<'FAUX'
#!/bin/sh
case "$*" in "-nG lea") echo "lea sudo audio" ;; "-nG tom") echo "tom audio" ;; -un) echo lea ;; -u) echo 1000 ;; *) exit 1 ;; esac
FAUX
cat > "$T/bin/chpasswd" <<'FAUX'
#!/bin/sh
[ -n "${REFUS:-}" ] && exit 1
IFS= read -r l; echo "$l" > "$T/recu"; c=${l%%:*}
grep -v "^$c:" "$T/shadow" > "$T/s"; echo "$c:\$y\$j9T\$empreinte:1::::::" >> "$T/s"; mv "$T/s" "$T/shadow"
FAUX
cat > "$T/bin/passwd" <<'FAUX'
#!/bin/sh
[ "$1" = -d ] || exit 1
grep -v "^$2:" "$T/shadow" > "$T/s"; echo "$2::1::::::" >> "$T/s"; mv "$T/s" "$T/shadow"
FAUX
printf '#!/bin/sh\necho "$2 $3" >> "$T/ajouts"; echo "$3" >> "$T/groupe"; sort -u "$T/groupe" -o "$T/groupe"\n' > "$T/bin/usermod"
printf '#!/bin/sh\ngrep -vx "$2" "$T/groupe" > "$T/g"; mv "$T/g" "$T/groupe"\n' > "$T/bin/gpasswd"
printf '#!/bin/sh\n[ -z "${VISUDO_REFUSE:-}" ]\n' > "$T/bin/visudo"
printf '#!/bin/sh\nexit 0\n' > "$T/bin/grenos-dire"
chmod +x "$T"/bin/*

neuf() { # une machine d'avant : sans mot de passe
    disque; rm -rf "$T/m/etc"; mkdir -p "$T/m/etc/sudoers.d" "$T/m/etc/lightdm/lightdm.conf.d"; : > "$T/groupe"
    printf 'lea::1::::::\ntom:$y$tom:1::::::\n' > "$T/shadow"
    echo "lea ALL=(ALL) NOPASSWD: ALL" > "$SUDO"
    printf '[Seat:*]\nautologin-user=lea\ngreeter-session=lightdm-gtk-greeter\n' > "$DM"
    sh "$L/grenos-sans-mdp"
}
compte() { sh "$L/grenos-compte" "$@" 2>&1; }

echo "Une machine d'avant, sans mot de passe"
neuf
juste "elle garde son administration : personne n est enferme dehors" "lea ALL=(ALL) NOPASSWD: ALL" "$(cat "$SUDO")"
juste "et elle est reperee" lea "$(cat "$T/groupe")"

echo "Creer le mot de passe"
printf 'un : mot "$HOME" é\n' | compte definir lea auto
juste "chpasswd recoit le mot tel quel" 'lea:un : mot "$HOME" é' "$(cat "$T/recu")"
juste "l administration le demande" "lea ALL=(ALL) ALL" "$(cat "$SUDO")"
juste "sudo n accepte que ce mode" 440 "$(stat -c %a "$SUDO")"
juste "la session s ouvre toujours seule, comme avant" "autologin-user=lea" "$(grep autologin-user= "$DM")"
juste "elle n est plus dans le groupe : polkit demande aussi" "" "$(cat "$T/groupe")"
juste "aucun fichier a moitie ecrit" "" "$(find "$T/m" -name '*.neuf')"
compte ouverture lea demander
juste "ouverture : demander" 0 "$(grep -c autologin "$DM")"
juste "le compte reste liste a l ecran de connexion" 1 "$(grep -c greeter-hide-users=false "$DM")"
juste "l administration ne bouge pas" "lea ALL=(ALL) ALL" "$(cat "$SUDO")"
compte ouverture lea auto
juste "ouverture : auto" "autologin-user=lea" "$(grep autologin-user= "$DM")"
echo "autre" | compte definir lea
juste "sans rien preciser, la session le demande" 0 "$(grep -c autologin "$DM")"

echo "Ce qui echoue ne change rien"
neuf; AVANT=$(cat "$SUDO" "$DM")
juste "un mot vide" "1 $AVANT" "$(echo | compte definir lea >/dev/null; echo "$? $(cat "$SUDO" "$DM")")"
juste "chpasswd refuse : l administration reste, sinon on est dehors" "1 $AVANT" "$(echo x | REFUS=1 compte definir lea >/dev/null; echo "$? $(cat "$SUDO" "$DM")")"
juste "une regle sudo invalide n est jamais posee" "$(cat "$SUDO")" "$(echo x | VISUDO_REFUSE=1 compte definir lea >/dev/null; cat "$SUDO")"
juste "un compte inconnu" 1 "$(echo x | compte definir zoe >/dev/null; echo $?)"
for nom in 'lea ALL' '../lea' '-d' 'lea
root'; do
    juste "un nom qui n en est pas un" 2 "$(echo x | compte definir "$nom" >/dev/null; echo $?)"
done
juste "un troisieme mot inconnu" 2 "$(echo x | compte definir lea toujours >/dev/null; echo $?)"

echo "Un second compte"
neuf; echo x | compte definir tom
juste "changer son mot de passe n en fait pas un administrateur" "lea ALL=(ALL) NOPASSWD: ALL" "$(cat "$SUDO")"

echo "Effacer"
neuf; echo x | compte definir lea
juste "un grenOS installe refuse" "1 lea ALL=(ALL) ALL" "$(compte effacer lea >/dev/null; echo "$? $(cat "$SUDO")")"
cle; compte effacer lea
juste "la cle d essai accepte" "lea ALL=(ALL) NOPASSWD: ALL" "$(cat "$SUDO")"

echo "Un mot de passe pose dans un terminal"
neuf; printf 'lea:$y$autre:1::::::\n' > "$T/shadow"; sh "$L/grenos-sans-mdp" >/dev/null
juste "l administration le demande au demarrage suivant" "lea ALL=(ALL) ALL" "$(cat "$SUDO")"
for verrou in '!' '*' '!$y$autre' '!*'; do
    neuf; printf 'lea:%s:1::::::\n' "$verrou" > "$T/shadow"; sh "$L/grenos-sans-mdp" >/dev/null
    juste "compte verrouille ($verrou) : sa regle reste" "lea ALL=(ALL) NOPASSWD: ALL" "$(cat "$SUDO")"
done
neuf; cle; printf 'lea:$y$autre:1::::::\n' > "$T/shadow"; sh "$L/grenos-sans-mdp" >/dev/null
juste "sur la cle, rien ne change" "lea ALL=(ALL) NOPASSWD: ALL" "$(cat "$SUDO")"
neuf; cle; : > "$T/ajouts"; sh "$L/grenos-sans-mdp"
juste "la cle d essai a son groupe a elle" "grenos-cle lea" "$(cat "$T/ajouts")"
neuf; : > "$T/ajouts"; : > "$T/groupe"; sh "$L/grenos-sans-mdp"
juste "un disque installe a le sien, bien plus etroit" "grenos-sans-mdp lea" "$(cat "$T/ajouts")"
neuf; printf 'lea ALL=(ALL) NOPASSWD: /usr/bin/truc\n' > "$SUDO"; printf 'lea:$y$autre:1::::::\n' > "$T/shadow"; sh "$L/grenos-sans-mdp" >/dev/null
juste "une regle ecrite a la main n est pas a nous" "lea ALL=(ALL) NOPASSWD: /usr/bin/truc" "$(cat "$SUDO")"

echo "La fenetre « Cree ton mot de passe »"
printf '#!/bin/sh\necho "$*" >> "$T/fenetres"\n[ -n "${CREE:-}" ] && : > "$T/groupe"\n[ -n "${TARD:-}" ] && : > "$XDG_RUNTIME_DIR/grenos-mdp-plus-tard"\nexit 0\n' > "$T/bin/grenos-ui"
printf '#!/bin/sh\n[ -n "${BUREAU:-}" ]\n' > "$T/bin/pgrep"; chmod +x "$T/bin/grenos-ui" "$T/bin/pgrep"
exiger() { : > "$T/fenetres"; env PATH="$T/bin:/usr/bin:/bin" XDG_RUNTIME_DIR="$T/run" GRENOS_PAUSE=0.2 "$@" timeout 2 sh "$L/grenos-exiger-mdp"; echo "$? $(sort -u "$T/fenetres")"; }
neuf; juste "elle s ouvre, et s arrete une fois cree" "0 mot-de-passe" "$(exiger CREE=1)"
neuf; juste "tant que ce n est pas fait, elle revient" "124 mot-de-passe" "$(exiger A=1)"
neuf; juste "« Plus tard » la laisse partir" "0 mot-de-passe" "$(exiger TARD=1)"
neuf; : > "$T/run/grenos-mdp-plus-tard"; juste "et la session suivante redemande" "0 mot-de-passe" "$(exiger CREE=1)"
neuf; cle; juste "jamais sur la cle" "0 " "$(exiger A=1)"
neuf; : > "$T/groupe"; juste "jamais si le mot de passe existe" "0 " "$(exiger A=1)"
neuf; juste "dans la Console, elle attend le bureau" "124 " "$(exiger GRENOS_SESSION_CONSOLE=1)"
neuf; juste "le bureau ouvert, elle vient" "0 mot-de-passe" "$(exiger GRENOS_SESSION_CONSOLE=1 BUREAU=1 CREE=1)"

echo "$CAS cas, $FAUTES faute(s)"
[ "$FAUTES" = 0 ]
