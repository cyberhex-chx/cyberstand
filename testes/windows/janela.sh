# Captura uma janela de verdade e as miniaturas do seletor.
. testes/windows/comum.sh
notepad.exe &
tem_notepad() { $app --listar | grep -i notepad; }
ate 30 "janela aberta" tem_notepad
$app --listar | cat
# A janela aparece na lista um instante antes de ter conteúdo.
miniaturas() { $app --miniaturas > mini.txt && grep -i '^notepad.*média' mini.txt && grep '^[0-9]*×.*média' mini.txt; }
ate 20 "miniaturas" miniaturas
cat mini.txt
$app --transmitir notepad > j.log 2>&1 &
ate 30 "no ar" no_ar j.log
node testes/navegador.mjs "$edge" "$(link j.log)" --sem-som
# A câmera no canto da janela, pelo caminho de verdade, na placa de vídeo.
export CYBERSTAND_CONFIG=$RUNNER_TEMP/canto.json
ajustes "$CYBERSTAND_CONFIG" Canto
(ate 30 "no ar com câmera" no_ar c.log >&2; echo "camera camera:teste"; sleep 90) | $app --transmitir notepad > c.log 2>&1 &
ate 40 "câmera ligada" grep 'ordem: camera' c.log
CAMERA=1 node testes/navegador.mjs "$edge" "$(link c.log)" --sem-som
# Um jogo em tela cheia se minimiza quando se vem ao app. A transmissão espera por ele.
export CYBERSTAND_CONFIG=$RUNNER_TEMP/minimizada.json
ajustes "$CYBERSTAND_CONFIG" Minimizada
bloco=$(tem_notepad | head -1 | cut -f1)
mostrar() { powershell -NoProfile -Command "(Add-Type -PassThru -Name J -Namespace T -MemberDefinition '[DllImport(\"user32.dll\")] public static extern bool ShowWindow(IntPtr h, int c);')::ShowWindow([IntPtr]$bloco, $1)"; }
mostrar 6
$app --transmitir "$bloco" > m.log 2>&1 &
ate 30 "esperando a janela" grep 'esperando .* voltar' m.log
sleep 3
nao grep 'transmitindo' m.log
mostrar 9
ate 20 "começou sozinha" grep 'transmitindo' m.log
ate 20 "com imagem" grep -E '^[1-9][0-9]* fps' m.log
