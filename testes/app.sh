# Assiste no app: latência estimada confere com a real, e quem cai e reabre não
# aparece duas vezes. uso: bash testes/app.sh <cyberstand> <link>
set -e
. testes/esperar.sh
app=$1 sala=$2 pasta=${RUNNER_TEMP:-$(mktemp -d)}
export CYBERSTAND_SOM=fakesink
echo '{"nome":"Bia","copia":"bia"}' > "$pasta/b.json"
echo '{"nome":"Caio","copia":"caio"}' > "$pasta/c.json"
CYBERSTAND_CONFIG=$pasta/b.json timeout 90 "$app" --assistir "$sala" > bia.log 2>&1 &
caio() { CYBERSTAND_CONFIG=$pasta/c.json exec "$app" --assistir "$sala" > caio.log 2>&1; }
caio & caio=$!
ate 40 "vendo a Ana" grep -E '[1-9][0-9]* fps, .*ligada true' bia.log
ate 20 "Bia vê o Caio" grep 'na sala:.*Caio' bia.log
# Queda sem despedida, como quando o programa trava.
kill -9 $caio
n=$(wc -l < bia.log)
caio & caio=$!
ate 30 "Caio de volta" grep -E '[1-9][0-9]* fps, .*ligada true' caio.log
sleep 3
tail -n +$((n + 1)) bia.log | grep 'na sala' | sort | uniq -c
! tail -n +$((n + 1)) bia.log | grep 'Caio.*Caio'
confere() { tail -n 9 bia.log | awk '/latência/ {e=$3-$6; if (e<0) e=-e; if (e<=30) ok=1} END {exit !ok}'; }
ate 15 "latência confere" confere
grep latência bia.log | tail -2
kill $caio %1 2>/dev/null || true
