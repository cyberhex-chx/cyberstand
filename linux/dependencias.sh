#!/bin/sh
# O que é preciso para compilar e empacotar numa Ubuntu 24.04.
set -e
t=$(date +%s); passou() { echo "$1: $(($(date +%s) - t)) s"; }
apt-get update -qq
passou 'lista de pacotes'
apt-get install -y -qq --no-install-recommends build-essential cmake clang libclang-dev pkg-config curl ca-certificates file patchelf \
  squashfs-tools desktop-file-utils libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev libgstreamer-plugins-bad1.0-dev \
  gstreamer1.0-plugins-base gstreamer1.0-plugins-good gstreamer1.0-plugins-bad gstreamer1.0-plugins-ugly gstreamer1.0-libav \
  gstreamer1.0-nice gstreamer1.0-gl gstreamer1.0-pulseaudio gstreamer1.0-tools \
  libpipewire-0.3-dev libspa-0.2-dev libgbm-dev libwayland-dev libxkbcommon-dev libegl-dev >/dev/null
passou 'pacotes instalados'
awk '{split($2,h,":"); s=h[1]*3600+h[2]*60+h[3]; if (NR>1 && s-a>=1) print "DPKG " s-a " s depois de: " l; a=s; l=$0}' /var/log/dpkg.log | tail -40
