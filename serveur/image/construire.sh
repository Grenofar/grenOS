#!/bin/sh
# L'image de grenOS Serveur : l'ISO d'installation et l'image Docker.
#
#   sh serveur/image/construire.sh <dossier des .deb> <dossier de sortie> [iso|docker|tout]
#
# Sans être administrateur : mmdebstrap travaille dans un espace à lui
# (« unshare »). En root (un conteneur de la CI), il prend le mode root.
# Outils : mmdebstrap, squashfs-tools, xorriso, mtools, dosfstools, grub-pc-bin.
#
# CE QUI REND L'IMAGE PETITE : Debian « essential » et rien de plus, puis une
# liste écrite à la main. Pas de dbus, pas de logind, pas de NetworkManager,
# pas de serveur SSH qui attend, pas de Python.
set -eu
ici=$(cd "$(dirname "$0")/.." && pwd)
debs=$(cd "$1" && pwd)
mkdir -p "$2"; sortie=$(cd "$2" && pwd)
quoi=${3:-tout}
version=$(tr -d '[:space:]' < "$ici/VERSION")
T=$(mktemp -d "${TMPDIR:-/tmp}/grenos-serveur.XXXXXX"); chmod 755 "$T"
trap 'rm -rf "$T"' EXIT
MIROIR=${MIROIR:-http://deb.debian.org/debian}
printf 'deb %s trixie main non-free-firmware\ndeb %s trixie-updates main non-free-firmware\ndeb http://security.debian.org/debian-security trixie-security main non-free-firmware\n' "$MIROIR" "$MIROIR" > "$T/sources.list"

racine() { # sortie.tar, paquets, crochets…
  s=$1 p=$2; shift 2
  mmdebstrap --mode="${MODE:-auto}" --variant=essential --quiet --format=tar \
    --aptopt='APT::Install-Recommends "false"' --aptopt='Acquire::Languages "none"' \
    --dpkgopt="$ici/systeme/os/dpkg.conf" --include="$p" \
    --customize-hook="mkdir -p \"\$1/tmp/debs\"; cp $debs/grenos-serveur_${version}_amd64.deb \"\$1/tmp/debs/\"" \
    --customize-hook='chroot "$1" sh -c "dpkg -i /tmp/debs/*.deb && rm -rf /tmp/debs"' \
    "$@" \
    --customize-hook='rm -rf "$1"/var/log/*.log "$1"/var/log/apt "$1"/var/cache/debconf/*-old "$1"/var/lib/dpkg/*-old; : > "$1/etc/machine-id"' \
    trixie "$s" "$T/sources.list"
}

COMMUN=apt,bash,ca-certificates,dropbear-bin,debian-archive-keyring,nano-tiny,less,sudo

if [ "$quoi" != docker ]; then
  # login et passwd : le mot de passe à l'écran. dhcpcd : l'adresse ET les DNS,
  # en un seul programme. Les firmware : les cartes réseau courantes.
  MACHINE=systemd-sysv,udev,kmod,login,passwd,libpam-runtime,util-linux,mount,e2fsprogs,dosfstools,fdisk,procps,iproute2,iputils-ping,dhcpcd,systemd-timesyncd,initramfs-tools,zstd,linux-image-amd64,grub-pc-bin,grub-efi-amd64-bin,grub-efi-amd64-signed,shim-signed,grub2-common,efibootmgr,console-setup,kbd,keyboard-configuration,firmware-realtek,firmware-bnx2,firmware-bnx2x,intel-microcode,amd64-microcode,apparmor
  racine "$T/racine.tar" "$COMMUN,$MACHINE,live-boot,live-boot-initramfs-tools,squashfs-tools" \
    --customize-hook="install -m 755 $ici/image/installateur \"\$1/usr/local/sbin/installateur\"" \
    --customize-hook="install -m 644 $ici/image/grenos-installateur.service \"\$1/etc/systemd/system/\"" \
    --customize-hook='chroot "$1" systemctl enable --quiet grenos-installateur.service dhcpcd.service' \
    --customize-hook='printf "XKBMODEL=\"pc105\"\nXKBLAYOUT=\"fr\"\nXKBVARIANT=\"\"\nXKBOPTIONS=\"\"\nBACKSPACE=\"guess\"\n" > "$1/etc/default/keyboard"' \
    --customize-hook='echo serveur > "$1/etc/hostname"' \
    --customize-hook='chroot "$1" passwd -d root >/dev/null' \
    --customize-hook='chroot "$1" update-initramfs -u -k all' \
    --customize-hook="copy-out /boot $T" \
    --customize-hook="copy-out /usr/lib/shim/shimx64.efi.signed /usr/lib/shim/mmx64.efi.signed /usr/lib/grub/x86_64-efi-signed/gcdx64.efi.signed $T"

  I=$T/iso; mkdir -p "$I/live" "$I/boot/grub" "$I/.disk"
  mv "$T"/boot/vmlinuz-* "$I/live/vmlinuz"; mv "$T"/boot/initrd.img-* "$I/live/initrd"
  # Sans les noms de périphériques : mksquashfs les refuserait hors de root.
  # « / » à root et en 755 : sans le dire, il prend le compte qui construit,
  # et le serveur SSH refuse alors toutes les clés.
  sqfstar -root-uid 0 -root-gid 0 -root-mode 755 -quiet -no-progress -comp zstd -Xcompression-level 19 -b 1M "$I/live/filesystem.squashfs" 'dev/*' < "$T/racine.tar"
  rm "$T/racine.tar"
  echo "grenOS Serveur $version" > "$I/.disk/info"
  cat > "$I/boot/grub/grub.cfg" <<'G'
set timeout=5
set default=0
serial --unit=0 --speed=115200
terminal_input console serial
terminal_output console serial
menuentry "Installer grenOS Serveur / Install grenOS Server" {
  linux /live/vmlinuz boot=live quiet loglevel=3 systemd.mask=getty@tty1.service systemd.mask=serial-getty@ttyS0.service
  initrd /live/initrd
}
menuentry "Par le port serie / Over the serial port" --hotkey=s {
  linux /live/vmlinuz boot=live quiet loglevel=3 systemd.mask=getty@tty1.service systemd.mask=serial-getty@ttyS0.service console=tty0 console=ttyS0,115200
  initrd /live/initrd
}
G
  # BIOS : notre GRUB. UEFI : ceux de Debian, signés — le Secure Boot reste
  # allumé.
  grub-mkimage -O i386-pc-eltorito -d /usr/lib/grub/i386-pc -p /boot/grub -o "$I/boot/grub/bios.img" \
    biosdisk iso9660 part_gpt part_msdos normal configfile linux search search_label serial terminal echo test ls
  # FAT12, le choix de mkfs.vfat à cette taille : en FAT32, l'UEFI refusait.
  truncate -s 6M "$T/efi.img"; mkfs.vfat -n GRENOS_EFI "$T/efi.img" >/dev/null
  mmd -i "$T/efi.img" ::/EFI ::/EFI/BOOT
  mcopy -i "$T/efi.img" "$T/shimx64.efi.signed" ::/EFI/BOOT/BOOTX64.EFI
  mcopy -i "$T/efi.img" "$T/gcdx64.efi.signed" ::/EFI/BOOT/grubx64.efi
  mcopy -i "$T/efi.img" "$T/mmx64.efi.signed" ::/EFI/BOOT/mmx64.efi
  # Les mêmes en fichiers ordinaires, et l'empreinte de chacun : le créateur de
  # clé (createur/) COPIE l'ISO sur une clé FAT32 puis relit tout. Sans EFI/ ici,
  # la clé ne démarrerait pas. Pas bios.img : xorriso y écrit en l'ajoutant.
  mkdir -p "$I/EFI/boot"
  cp "$T/shimx64.efi.signed" "$I/EFI/boot/bootx64.efi"
  cp "$T/gcdx64.efi.signed" "$I/EFI/boot/grubx64.efi"
  cp "$T/mmx64.efi.signed" "$I/EFI/boot/mmx64.efi"
  (cd "$I" && find . -type f ! -name bios.img ! -name sha256sum.txt -exec sha256sum {} + > sha256sum.txt)
  ISO=$sortie/grenos-serveur-$version-amd64.iso
  xorriso -as mkisofs -quiet -r -J -V GRENOS_SERVEUR -o "$ISO" \
    --grub2-mbr /usr/lib/grub/i386-pc/boot_hybrid.img -partition_offset 16 --mbr-force-bootable \
    -append_partition 2 C12A7328-F81F-11D2-BA4B-00A0C93EC93B "$T/efi.img" -appended_part_as_gpt \
    -c boot.cat -b boot/grub/bios.img -no-emul-boot -boot-load-size 4 -boot-info-table --grub2-boot-info \
    -eltorito-alt-boot -e '--interval:appended_partition_2:all::' -no-emul-boot "$I"
  ls -l "$ISO"
fi

if [ "$quoi" != iso ]; then
  racine "$T/docker.tar" "$COMMUN"
  python3 "$ici/image/docker.py" "$T/docker.tar" "$version" "$sortie/grenos-serveur-$version-docker.tar.gz"
fi
