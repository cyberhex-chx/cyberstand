#!/bin/sh
# O que o AppImage usa do sistema, para os testes de uso: vídeo, tela e som. Sem
# nada de compilar nem o GStreamer, como no computador de quem o baixa.
exec sh "$(dirname "$0")/instalar.sh" libpipewire-0.3-0t64 pipewire pipewire-bin wireplumber dbus-daemon libglib2.0-bin desktop-file-utils \
  libegl1 libgl1 libgles2 libglx0 libopengl0 libegl-mesa0 libgl1-mesa-dri libglx-mesa0 libgbm1 libdrm2 libva2 libva-drm2 libva-x11-2 libva-wayland2 \
  libwayland-client0 libwayland-cursor0 libwayland-egl1 libwayland-server0 libxkbcommon0 libxkbcommon-x11-0 \
  libx11-6 libx11-xcb1 libxcursor1 libxi6 libxrandr2 libxext6 libxfixes3 libxdamage1 libxv1 \
  libpulse0 libpulse-mainloop-glib0 libasound2t64 libudev1 libgudev-1.0-0
