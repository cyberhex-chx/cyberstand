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
# O link do navegador abre o app instalado e chega inteiro a ele. Esta máquina não
# tem OpenGL, então a janela em si não abre: só esse erro é aceito.
unset CYBERSTAND_CONFIG
export MSYS2_ARG_CONV_EXCL='*'
taskkill /F /IM cyberstand.exe > /dev/null 2>&1 || true
registros() { find "$(cygpath "$LOCALAPPDATA")" -path '*cyberspace/registro/atual.txt' 2>/dev/null; }
sleep 1
registros | while read -r f; do rm "$f"; done
powershell -Command "Start-Process 'cyberspace://sala/AAECAwQFBgcICQoLDA0ODw'"
abriu() { registros | xargs -d '\n' cat | grep -E 'placa:|opengl'; }
ate 30 "aberto pelo link" abriu
registros | xargs -d '\n' cat | tee link.log
grep -F '(Microsoft Store)' link.log
! grep 'encerrado com erro' link.log | grep -v opengl
