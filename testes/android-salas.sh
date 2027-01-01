# As salas guardadas, o botão voltar, a janela flutuante e o som com a tela apagada.
# uso: bash testes/android-salas.sh <apk feito com PAGINA=http://localhost:8000/> <cyberstand>
set -e
. testes/esperar.sh
apk=$1 app=$2 pacote=io.github.cyberhex_chx.cyberstand
. testes/toque.sh
python3 -m http.server 8000 --bind 127.0.0.1 -d web > /dev/null 2>&1 & paginas=$!
ajustes "$RUNNER_TEMP/dona.json" Dona
CYBERSTAND_SOM=fakesink CYBERSTAND_CONFIG=$RUNNER_TEMP/dona.json "$app" --transmitir teste > dona.log 2>&1 & dona=$!
trap 'r=$?; kill $paginas $dona 2> /dev/null; [ $r = 0 ] || { tail -n 12 dona.log | cut -c1-400; adb exec-out screencap -p > android-salas.png; adb logcat -d | grep -E "chromium.*CONSOLE|AndroidRuntime" | tail -n 20; }; exit $r' EXIT
adb reverse tcp:8000 tcp:8000 > /dev/null
adb uninstall $pacote > /dev/null 2>&1 || true
adb install "$apk"
adb shell pm grant $pacote android.permission.POST_NOTIFICATIONS
adb shell cmd statusbar collapse; adb logcat -c; adb logcat -b crash -c
abrir() { adb shell am start -W -n $pacote/.Principal > /dev/null; }
na_frente() { adb shell dumpsys activity activities | grep -m1 -E 'topResumedActivity' | grep -q $pacote; }
servico() { adb shell dumpsys activity services $pacote | grep -q 'isForeground=true'; }
# Quem transmite repete como está cada pessoa a cada segundo.
assistindo() { grep -a 'fps, ' dona.log | tail -n 1 | grep -q 'assistindo: true'; }
quadros() { adb shell dumpsys media.audio_flinger | sed -n 's/^ *Frames written: //p' | sort -n | tail -n 1; }

abrir
ate 60 "lista das salas" achar 'Criar uma sala'
ate 30 "no ar" no_ar dona.log
sala=$(link dona.log); sala=${sala#*#}
# O link do convite, tocado em outro app. Este .apk não tem a chave que o site reconhece: a confirmação é dada aqui.
adb shell pm set-app-links --package $pacote 1 cyberhex-chx.github.io
adb shell "am start -W -a android.intent.action.VIEW -c android.intent.category.BROWSABLE -d 'https://cyberhex-chx.github.io/cyberstand/#$sala'" > convite.log
grep -q "$pacote/.Principal" convite.log
ate 60 "página da sala" achar 'Seu nome'
entrar
ate 30 "pessoas na sala" achar 'Pessoas \(2\)'
nao assistindo
ate 30 "assistir" tocar 'Assistir'
ate 30 "imagem" assistindo
ate 20 "serviço ligado" servico

# Sair do app deixa só a janelinha, com a imagem andando.
adb shell input keyevent HOME
flutua() { adb shell dumpsys activity activities | grep -q 'mode=pinned'; }
ate 20 "janela flutuante" flutua
sleep 2; adb exec-out screencap -p > android-flutuante.png; sleep 1; adb exec-out screencap -p > "$RUNNER_TEMP/f2.png"
nao cmp -s android-flutuante.png "$RUNNER_TEMP/f2.png"
nao achar 'Transmitir câmera'

# Tela apagada e aparelho em repouso: a conexão e o som continuam.
adb shell input keyevent SLEEP; adb shell dumpsys deviceidle force-idle > /dev/null
sleep 5; antes=$(quadros); linhas=$(grep -ac 'fps, ' dona.log); sleep 55
adb shell dumpsys power | grep -q 'mWakefulness=Asleep'
servico
tail -n +0 dona.log | grep -a 'fps, ' | tail -n +$((linhas + 1)) > sono.log
echo "tela apagada: $(grep -c 'assistindo: true' sono.log) de $(wc -l < sono.log) vezes assistindo, som de $antes a $(quadros)"
[ "$(wc -l < sono.log)" -gt 5 ] && nao grep -q 'assistindo: false' sono.log
[ $(($(quadros) - antes)) -gt 1500000 ]
adb shell dumpsys deviceidle unforce > /dev/null; adb shell input keyevent WAKEUP; adb shell wm dismiss-keyguard

# "Sair" na notificação deixa a sala e desliga o serviço.
# Logo depois de a tela acender, o Android pode ignorar o pedido de abrir as notificações.
sair() { tocar 'Sair' || { adb shell cmd statusbar expand-notifications; return 1; }; }
ate 30 "sair pela notificação" sair
adb shell cmd statusbar collapse
ate 20 "parou de assistir" nao assistindo
ate 20 "serviço desligado" nao servico
# Se ela ficasse, o app reaberto podia voltar espremido no lugar dela, sem receber toques.
ate 20 "janela flutuante fechada" nao flutua

# A sala ficou guardada: um toque entra, sem perguntar nada nem assistir sozinho.
abrir
# O nome dela também estava na tela da sala, que às vezes ainda aparece: só vale o toque na lista.
da_lista() { achar 'Pessoas \(2\)' || { achar 'Criar uma sala' && tocar 'Dona'; return 1; }; }
ate 60 "de volta à sala" da_lista
nao assistindo
# Fechar a janelinha no X é parar de assistir, e não só de ver.
tocar 'Assistir'; ate 30 "imagem de novo" assistindo
adb shell input keyevent HOME; ate 20 "janela flutuante de novo" flutua; sleep 2
# Num servidor lento, os botões dela demoram e o toque pode não pegar.
# O toque no meio pode abrir o app em tela cheia, que também não é flutuar: volta a flutuar antes de insistir.
ampliada() { na_frente && nao flutua && { adb shell input keyevent HOME; ate 10 "flutua outra vez" flutua || true; }; }
fechar_no_x() {
  ampliada && return 1
  flutua || return 0
  read -r x1 y1 x2 y2 < <(adb shell dumpsys activity activities | grep -oE 'mBounds=Rect\([0-9]+, [0-9]+ - [0-9]+, [0-9]+\)' | grep -v 'Rect(0, 0' | head -n 1 | tr -c '0-9\n' ' ')
  adb shell "input tap $(((x1 + x2) / 2)) $(((y1 + y2) / 2)); sleep 1.2; input tap $((x2 - 64)) $((y1 + 64))"
  sleep 3
  nao ampliada && nao flutua
}
ate 60 "fechada no X" fechar_no_x
ate 20 "fechada, para de assistir" nao assistindo
ate 20 "sem serviço" nao servico
abrir
ate 30 "ainda na sala" achar 'Pessoas \(2\)'
tocar 'Pessoas \(2\)'
ate 20 "lista de pessoas" achar 'Opções de Dona'
adb shell input keyevent BACK
ate 20 "voltar fecha a lista" nao achar 'Opções de Dona'
achar 'Transmitir câmera' > /dev/null
adb shell input keyevent BACK
ate 20 "voltar sai da sala" achar 'Criar uma sala'
adb shell pm grant $pacote android.permission.CAMERA
ate 20 "ler código QR" tocar 'Ler código QR'
ate 30 "câmera do leitor" achar 'Aponte para o código QR'
adb shell input keyevent BACK
ate 20 "voltar fecha o leitor" nao achar 'Aponte para o código QR'
adb shell input keyevent BACK
ate 20 "voltar sai do app" nao na_frente
! adb logcat -d -b crash | grep -A15 "$pacote"
