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
