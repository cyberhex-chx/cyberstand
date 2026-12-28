# Captura a tela inteira e abre o Discord no meio: o som dele precisa sair.
. testes/windows/comum.sh
# De quebra, sem o cursor.
sed -i 's/{/{"cursor":false,/' "$CYBERSTAND_CONFIG"
$app --transmitir "tela 1" > c.log 2>&1 &
ate 30 "no ar" no_ar c.log
ate 10 "som da tela" grep 'áudio: TudoMenos' c.log
[ "$(grep -c 'áudio: TudoMenos' c.log)" = 1 ]
abrir_discord
pid=$(pid_do_discord)
ate 20 "Discord (pid $pid) fora do som" grep "áudio: TudoMenos($pid)" c.log
node testes/navegador.mjs "$edge" "$(link c.log)" --sem-som
grep 'áudio:' c.log
[ "$(grep -c 'áudio: TudoMenos' c.log)" = 2 ]
