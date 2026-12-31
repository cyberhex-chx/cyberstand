# O .apk abre pelo link, entra na sala e mostra a imagem. Precisa de um emulador ligado.
# uso: bash testes/android.sh <apk> <link da sala>
set -e
. testes/esperar.sh
apk=$1 sala=${2#*#} pacote=io.github.cyberhex_chx.cyberstand
. testes/toque.sh
adb install -r "$apk"
# Na primeira tela cheia o Android a cobre com uma explicação, a qualquer momento.
adb shell settings put secure immersive_mode_confirmations confirmed
# Sem isto, a pergunta do Android cobriria a imagem.
adb shell pm grant $pacote android.permission.POST_NOTIFICATIONS
# Sem link, a lista das salas. A página publicada pode ainda ser a da versão anterior, que pedia um.
adb shell am start -W -n $pacote/.Principal > /dev/null
ate 40 "abre sem link" achar 'Falta o link|Criar uma sala'
adb shell "am start -W -a android.intent.action.VIEW -d 'cyberstand://sala/$sala'" > /dev/null
ate 60 "página aberta" achar 'Entrar|Assistir'
# O padrão de teste traz quadrados brancos, que mudam sem parar, sobre preto.
# O fundo da página é um pouco mais claro que o do vídeo.
imagem() {
  adb exec-out screencap > "$RUNNER_TEMP/t1"; sleep 1; adb exec-out screencap > "$RUNNER_TEMP/t2"
  python3 -I - "$RUNNER_TEMP/t1" "$RUNNER_TEMP/t2" <<'FIM'
import struct, sys
def meio(p):
    b = open(p, 'rb').read(); l, a = struct.unpack('<II', b[:8]); return b[16 + l * 4 * (a // 8):16 + l * 4 * (a * 7 // 8)]
a, b = map(meio, sys.argv[1:])
px = [a[i:i + 3] for i in range(0, len(a) - 4, 388)]
claro, preto = (sum(map(f, px)) / len(px) for f in (lambda p: min(p) > 235, lambda p: max(p) < 7))
print(f'claro {claro:.1%}, preto {preto:.0%}, mudou: {a != b}')
sys.exit(not (claro > .004 and preto > .5 and a != b))
FIM
}
! imagem || { echo "o teste da imagem não distingue nada"; exit 1; }
entrar
assistindo() { tocar 'Assistir' || true; sleep 1; imagem; }
ate 60 "imagem na tela" assistindo
adb exec-out screencap -p > android.png
# A tela cheia fica deitada; voltar sai dela sem sair da sala.
deitado() { [ "$(adb shell dumpsys window displays | grep -oE 'cur=[0-9]+x[0-9]+' | head -1 | awk -F'[=x]' '{print ($2 > $3) ? "sim" : "nao"}')" = "$1" ]; }
cheia() { deitado sim || { adb shell input tap 500 600; tocar 'Tela cheia'; sleep 1; deitado sim; }; }
ate 40 "tela cheia" cheia
adb shell input keyevent BACK
ate 20 "de volta" deitado nao
ate 20 "imagem segue" imagem
! adb logcat -d -b crash | grep -A15 "$pacote"
