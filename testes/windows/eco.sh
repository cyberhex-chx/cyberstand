# Assiste no app e transmite a tela, com o Discord aberto: nem ele nem o som do
# que assistimos podem voltar para a sala.
. testes/windows/comum.sh
export CYBERSTAND_SOM=fakesink
$app --transmitir teste > ana.log 2>&1 &
ate 30 "no ar" no_ar ana.log
abrir_discord
ajustes "$RUNNER_TEMP/b.json" Bia
CYBERSTAND_CONFIG=$RUNNER_TEMP/b.json $app --assistir "$(link ana.log)" "tela 1" > bia.log 2>&1 &
ate 60 "vendo a Ana" grep -E 'Ana .*: [1-9][0-9]* fps, .*ligada true' bia.log
ate 20 "Discord e nós fora do som" grep 'áudio: Soma' bia.log
# E continua assim depois de o som ser remontado.
n=$(wc -l < bia.log)
continua() { tail -n +$((n + 1)) bia.log | grep -E 'Ana .*: [1-9][0-9]* fps, .*ligada true'; }
ate 20 "continua vendo" continua
grep -v 'na sala' bia.log | tail -12
