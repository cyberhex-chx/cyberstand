# A 1.5.2 publicada se atualiza sozinha para este pacote e mantém os ajustes. É o que
# prova que ninguém fica para trás. uso: bash testes/da-1.5.sh <este AppImage>
set -eo pipefail
. testes/esperar.sh
novo=$(realpath "$1") f=cyberstand-linux-x86_64.AppImage
a_1_5 $f 97afa04e9a1dd90e66b09871229d3a38505d132051cd9cba719a48132615821e
d=$(mktemp -d); mkdir "$d/release" "$d/casa"
# Os dois nomes, como em release.yml.
cp "$novo" "$d/release/$f"; cp "$novo" "$d/release/cyberspace-${f#*-}"
mv velho-$f "$d/meu.AppImage"; chmod +x "$d/meu.AppImage"
anunciar "$d/release" "$(versao_daqui)" $f cyberspace-${f#*-}
servir python3 "$d/release"; servidor=$!
export HOME=$d/casa XDG_CONFIG_HOME=$d/casa/.config XDG_CACHE_HOME=$d/casa/.cache APPIMAGE_EXTRACT_AND_RUN=1
mkdir -p "$XDG_CONFIG_HOME/cyberstand"
echo '{"nome":"Ana","segredo":"k7m2p-9x01t","kbps":2345}' > "$XDG_CONFIG_HOME/cyberstand/config.json"
"$d/meu.AppImage" --versao | grep -x 1.5.2
"$d/meu.AppImage" --atualizar
cmp "$d/meu.AppImage" "$novo"
"$d/meu.AppImage" --versao | grep -x "$(versao_daqui)"
"$d/meu.AppImage" --transmitir teste > da15.log 2>&1 & app=$!
ate 40 "a mesma sala depois de atualizar" grep -q '#k7m2p-9x01t' da15.log
kill $app $servidor
grep -q '"kbps": 2345' "$XDG_CONFIG_HOME/cyberspace/config.json"
# O da 1.5 fica, para quem voltar a ela.
grep -q '2345' "$XDG_CONFIG_HOME/cyberstand/config.json"
echo "da 1.5: tudo certo"
