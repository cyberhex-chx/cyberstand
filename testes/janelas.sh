#!/bin/bash
# As janelas separadas, de verdade, num compositor sem monitor: nada aparece na
# sessão de quem roda. Precisa do sway e do grim.
set -eu
pasta=$(mktemp -d); chmod 700 "$pasta"
printf 'output HEADLESS-1 resolution 1600x900\n' > "$pasta/sway.conf"
unset DISPLAY WAYLAND_DISPLAY HYPRLAND_INSTANCE_SIGNATURE SWAYSOCK
export XDG_RUNTIME_DIR=$pasta SWAYSOCK=$pasta/sway.sock
WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 "${SWAY:-sway}" -c "$pasta/sway.conf" > "$pasta/sway.log" 2>&1 &
sway=$!
trap 'kill $sway 2> /dev/null; wait $sway 2> /dev/null || true; rm -rf "$pasta"' EXIT
for _ in $(seq 100); do [ -S "$pasta/wayland-1" ] && break; sleep 0.1; done
[ -S "$pasta/wayland-1" ] || { cat "$pasta/sway.log"; exit 1; }
WAYLAND_DISPLAY=wayland-1 CYBERSTAND_COMPOSITOR_DE_TESTE=HEADLESS-1 CYBERSTAND_CONFIG=$pasta/config.json \
  cargo test --locked janela_separada_vive -- --ignored --nocapture | tee "$pasta/teste.log"
grep -q '1 passed' "$pasta/teste.log"
echo "janelas separadas: OK"
