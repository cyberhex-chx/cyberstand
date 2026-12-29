# Instala, abre, atualiza de verdade e desinstala.
. testes/windows/comum.sh
export MSYS2_ARG_CONV_EXCL='*'
chave='HKCU\Software\Classes\cyberstand'
./cyberstand-windows-x64.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART
d="$(cygpath "$LOCALAPPDATA")/Programs/cyberstand"
"$d/cyberstand.exe" --listar | head -3
reg query "$chave\\shell\\open\\command" | grep -F 'cyberstand.exe" "%1"'
# Este mesmo instalador faz papel de versão nova.
h=$(sha256sum cyberstand-windows-x64.exe | cut -d' ' -f1)
echo '{"tag_name":"v99.0.0","assets":[{"name":"cyberstand-windows-x64.exe","digest":"sha256:'$h'","browser_download_url":"http://127.0.0.1:8123/cyberstand-windows-x64.exe"},{"name":"cyberstand-windows-x64.exe.assinatura","browser_download_url":"http://127.0.0.1:8123/assinatura"}]}' > latest.json
assinar_teste cyberstand-windows-x64.exe $h assinatura
python -m http.server 8123 --bind 127.0.0.1 > /dev/null 2>&1 &
ate 20 "servidor" curl -sf http://127.0.0.1:8123/latest.json
rm "$d/LEIA-ME.txt"
CYBERSTAND_ATUALIZACAO=http://127.0.0.1:8123/latest.json "$d/cyberstand.exe" --atualizar | cat
ate 60 "atualização instalada" test -e "$d/LEIA-ME.txt"
terminou() { ! tasklist | grep -i 'cyberstand-99'; }
ate 60 "instalador encerrado" terminou
"$d/cyberstand.exe" --versao | tr -d '\r' | grep -x "$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
"$d/unins000.exe" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART
sumiu() { [ ! -e "$d/cyberstand.exe" ] && ! reg query "$chave"; }
ate 60 "desinstalado" sumiu
