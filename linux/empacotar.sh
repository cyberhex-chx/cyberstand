#!/bin/bash
# Monta o AppImage: programa, plugins do GStreamer usados e as bibliotecas deles.
# uso: linux/empacotar.sh <programa> <saida.AppImage>
set -euo pipefail
exe=$(realpath "$1"); saida=$(realpath -m "$2"); raiz=$(realpath "$(dirname "$0")/..")
d=$(mktemp -d)/AppDir; mkdir -p "$d"/{lib,plugins,licencas}
gst=$(pkg-config --variable=pluginsdir gstreamer-1.0)

install -m755 "$exe" "$d/cyberstand"
for p in coreelements app audioconvert audioresample audiotestsrc videotestsrc videoconvertscale videorate opus rtp rtpmanager webrtc \
         nice dtls srtp sctp videoparsersbad openh264 x264 nvcodec va opengl volume replaygain pulseaudio \
         video4linux2 jpeg overlaycomposition isomp4 audioparsers voaacenc; do
  [ -f "$gst/libgst$p.so" ] || { echo "plugin ausente no GStreamer: $p" >&2; exit 1; }
  cp "$gst/libgst$p.so" "$d/plugins/"
done
cp "$(pkg-config --variable=pluginscannerdir gstreamer-1.0)/gst-plugin-scanner" "$d/"

# Estas precisam ser as do computador: falam com o driver de vídeo, com o
# compositor, com o servidor de som ou com o próprio sistema.
do_sistema='^(ld-linux.*|lib(c|m|dl|rt|pthread|resolv|util|gcc_s|stdc\+\+|GL|GLX|EGL|GLdispatch|OpenGL|GLESv2|gbm|drm.*|va.*|pipewire.*|wayland-.*|X.*|xcb.*|xkbcommon.*|vulkan|systemd|udev|asound|pulse.*|expat|z))\.so'
fila=("$d/cyberstand" "$d/gst-plugin-scanner" "$d"/plugins/*.so)
while [ ${#fila[@]} -gt 0 ]; do
  f=${fila[0]}; fila=("${fila[@]:1}")
  while read -r nome caminho; do
    [[ $nome =~ $do_sistema || -e $d/lib/$nome ]] && continue
    [ -f "$caminho" ] || { echo "$f precisa de $nome, que não foi achada" >&2; exit 1; }
    cp -L "$caminho" "$d/lib/$nome"; fila+=("$d/lib/$nome")
  done < <(ldd "$f" | awk '/=>/ {print $1, ($3 == "not" ? "" : $3)}')
done
# O NSS, usado pela criptografia do WebRTC, abre estas por conta própria.
if [ -e "$d/lib/libnss3.so" ]; then
  nss=$(dirname "$(ldconfig -p | awk '/libnss3\.so / {print $NF; exit}')")
  for l in libsoftokn3 libfreebl3 libfreeblpriv3; do cp -L "$nss/$l.so" "$d/lib/"; done
  while read -r nome caminho; do
    [[ $nome =~ $do_sistema || -e $d/lib/$nome ]] || cp -L "$caminho" "$d/lib/$nome"
  done < <(ldd "$d/lib/libsoftokn3.so" "$d/lib/libfreeblpriv3.so" | awk '/=> \// {print $1, $3}')
fi
echo "bibliotecas: $SECONDS s"
patchelf --set-rpath '$ORIGIN/lib' "$d/cyberstand" "$d/gst-plugin-scanner"
patchelf --set-rpath '$ORIGIN/../lib' "$d"/plugins/*.so
patchelf --set-rpath '$ORIGIN' "$d"/lib/*.so*

cp "$raiz/linux/cyberstand.desktop" "$raiz/linux/cyberstand.png" "$d/"
ln -s cyberstand.png "$d/.DirIcon"
cp "$raiz/marca/fontes/OFL.txt" "$d/licencas/fonte-JetBrainsMono-OFL.txt"
cp "$raiz/LICENSE" "$d/licencas/cyberspace-GPL-3.0.txt"
# Uma pergunta só ao dpkg, que lê a base inteira a cada chamada. De cada arquivo vale
# o primeiro pacote que ele disser.
nomes=$(cd "$d" && ls lib plugins | grep '\.so')
{ xargs -d '\n' printf '*/%s\n' <<< "$nomes" | xargs -d '\n' dpkg -S 2>/dev/null || true; } | awk '{n = $NF; sub(/.*\//, "", n)} !(n in visto) {visto[n]; sub(/:.*/, ""); print}' | sort -u > "$d/../pacotes"
while read -r p; do
  [ -f "/usr/share/doc/$p/copyright" ] && cp "/usr/share/doc/$p/copyright" "$d/licencas/$p.txt" || true
done < "$d/../pacotes"
echo "licenças: $SECONDS s"
cat > "$d/AppRun" <<'R'
#!/bin/sh
d=$(dirname "$(readlink -f "$0")")
export GST_PLUGIN_SYSTEM_PATH_1_0="$d/plugins" GST_PLUGIN_PATH_1_0= GST_PLUGIN_SCANNER_1_0="$d/gst-plugin-scanner"
# Registro próprio: o do sistema lista plugins de outra versão.
export GST_REGISTRY_1_0="${XDG_CACHE_HOME:-$HOME/.cache}/cyberstand/plugins-appimage.bin"
mkdir -p "$(dirname "$GST_REGISTRY_1_0")"
exec "$d/cyberstand" "$@"
R
chmod +x "$d/AppRun"

ferramenta=$(mktemp -d)
base=https://github.com/AppImage
curl -sSfL -o "$ferramenta/appimagetool" $base/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage
curl -sSfL -o "$ferramenta/runtime" $base/type2-runtime/releases/download/20251108/runtime-x86_64
sha256sum -c --quiet <<H
ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0  $ferramenta/appimagetool
2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d  $ferramenta/runtime
H
echo "ferramentas: $SECONDS s"
chmod +x "$ferramenta/appimagetool"
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$ferramenta/appimagetool" --runtime-file "$ferramenta/runtime" --no-appstream "$d" "$saida" 2>&1 | tail -3
ls -lh "$saida"; ls "$d/lib" | wc -l
echo "pronto: $SECONDS s"
