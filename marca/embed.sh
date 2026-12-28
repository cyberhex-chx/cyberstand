#!/bin/sh
# Gera web/embed.png a partir de marca/embed.html com o Firefox, sem abrir janela.
cd "$(dirname "$0")" || exit 1
perfil=$(mktemp -d)
firefox --headless --no-remote --profile "$perfil" --window-size 1200,630 --screenshot "$perfil/embed.png" "file://$PWD/embed.html" >/dev/null 2>&1
magick "$perfil/embed.png" -crop 1200x630+0+0 +repage -strip +dither -colors 200 PNG8:../web/embed.png
rm -rf "$perfil"
