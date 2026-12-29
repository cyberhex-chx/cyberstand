# O pacote da Microsoft Store, assinado só para este teste: instala, captura uma
# janela, transmite com som, abre pelo link e guarda os ajustes no lugar certo.
. testes/windows/comum.sh
powershell -ExecutionPolicy Bypass -File testes/windows/instalar-msix.ps1
app="$(cygpath "$LOCALAPPDATA")/Microsoft/WindowsApps/cyberstand.exe"
"$app" --versao | tr -d '\r' | grep -x "$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
# Quem atualiza é a Store: nem com uma versão nova anunciada o app baixa algo.
CYBERSTAND_ATUALIZACAO=http://127.0.0.1:9/nada "$app" --atualizar | tee at.log
grep -q EmDia at.log
# Janela de verdade.
notepad.exe &
tem_notepad() { "$app" --listar | grep -i notepad; }
ate 30 "janela aberta" tem_notepad
"$app" --transmitir notepad > j.log 2>&1 &
ate 30 "no ar" no_ar j.log
node testes/navegador.mjs "$edge" "$(link j.log)" --sem-som
# Som, microfone, câmera, pausa e clipe, pelo mesmo caminho do outro pacote.
export CYBERSTAND_CONFIG=$RUNNER_TEMP/mesa.json
ajustes "$CYBERSTAND_CONFIG" Mesa
node testes/mesa.mjs "$edge" "$app"
# O link do navegador abre o app instalado, já dentro da sala.
unset CYBERSTAND_CONFIG
export MSYS2_ARG_CONV_EXCL='*'
aberto() { tasklist /FI "IMAGENAME eq cyberstand.exe" | grep -i cyberstand; }
taskkill /F /IM cyberstand.exe > /dev/null 2>&1 || true
fechou() { ! aberto; }
ate 10 "fechado" fechou
powershell -Command "Start-Process 'cyberstand://sala/AAECAwQFBgcICQoLDA0ODw'"
ate 30 "aberto pelo link" aberto
registro=$(find "$(cygpath "$LOCALAPPDATA")/Packages" -path '*cyberstand*' -name atual.txt 2>/dev/null | head -1)
[ -n "$registro" ] || registro="$(cygpath "$LOCALAPPDATA")/cyberstand/registro/atual.txt"
ate 20 "registro diz de onde veio" grep -F "(Microsoft Store)" "$registro"
sleep 3
aberto
