# O app do Android transmite a câmera e o do computador assiste.
# uso: bash testes/android-camera.sh <apk feito com PAGINA=http://localhost:8000/> <cyberstand>
set -e
. testes/esperar.sh
apk=$1 app=$2 pacote=io.github.cyberhex_chx.cyberstand
. testes/toque.sh
python3 -m http.server 8000 --bind 127.0.0.1 -d web > /dev/null 2>&1 & paginas=$!
adb reverse tcp:8000 tcp:8000 > /dev/null
sala=$(python3 -c 'import secrets; c=lambda: "".join(secrets.choice("0123456789abcdefghjkmnpqrstvwxyz") for _ in range(5)); print(c() + "-" + c())')
adb uninstall $pacote > /dev/null 2>&1 || true
adb install "$apk"
adb shell "am start -W -a android.intent.action.VIEW -d 'cyberstand://sala/$sala'" > /dev/null
ate 60 "página aberta" achar 'Entrar'
entrar
ate 30 "botão da câmera" tocar 'Transmitir câmera'
# O Android pergunta à pessoa; o app não pode transmitir sem isso.
ate 20 "o Android pede permissão" tocar 'While using the app|Durante o uso'
ate 30 "câmera no ar" achar 'No ar|assistindo'
echo '{"nome":"Bia","copia":"bia"}' > "$RUNNER_TEMP/b.json"
CYBERSTAND_SOM=fakesink CYBERSTAND_CONFIG=$RUNNER_TEMP/b.json timeout 90 "$app" --assistir "http://localhost:8000/#$sala" > vendo.log 2>&1 &
ate 40 "computador vendo a câmera" grep -E 'Celular.*[1-9][0-9]* fps, .*ligada true' vendo.log
adb exec-out screencap -p > android-camera.png
ate 20 "parar" tocar 'Parar'
ate 20 "saiu do ar" achar 'Transmitir câmera'
grep -a fps vendo.log | tail -2
! adb logcat -d -b crash | grep -A15 "$pacote"
kill $paginas
