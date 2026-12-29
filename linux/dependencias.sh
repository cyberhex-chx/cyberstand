#!/bin/sh
# O que é preciso para compilar e empacotar numa Ubuntu 24.04. Aceita mais pacotes.
exec sh "$(dirname "$0")/instalar.sh" build-essential cmake clang libclang-dev pkg-config curl ca-certificates file patchelf \
  squashfs-tools desktop-file-utils libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev libgstreamer-plugins-bad1.0-dev \
  gstreamer1.0-plugins-base gstreamer1.0-plugins-good gstreamer1.0-plugins-bad gstreamer1.0-plugins-ugly gstreamer1.0-libav \
  gstreamer1.0-nice gstreamer1.0-gl gstreamer1.0-pulseaudio gstreamer1.0-tools \
  libpipewire-0.3-dev libspa-0.2-dev libgbm-dev libwayland-dev libxkbcommon-dev libegl-dev "$@"
