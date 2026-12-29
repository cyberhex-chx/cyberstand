#!/bin/bash
# Espera o trabalho "linux (pacote)" desta rodada guardar o AppImage; falha se ele
# falhar. Assim a máquina se prepara enquanto o pacote é feito, sem ficar parada.
# Olha o trabalho, e não só se o arquivo existe: numa rodada refeita, ainda pode
# haver o da tentativa anterior.
set -euo pipefail
pergunta='[.jobs[] | select(.name | endswith("linux (pacote)"))][0]
  | if . == null then "ainda não começou"
    elif .conclusion then .conclusion
    elif any(.steps[]?; .name == "Guardar o pacote" and .conclusion == "success") then "success"
    else "em andamento" end'
while [ $SECONDS -lt 1500 ]; do
  r=$(gh api "repos/$GITHUB_REPOSITORY/actions/runs/$GITHUB_RUN_ID/jobs?filter=latest&per_page=100" --jq "$pergunta") || r="sem resposta do GitHub"
  case $r in
    success) echo "pacote pronto: $SECONDS s"; exit 0 ;;
    "ainda não começou" | "em andamento" | "sem resposta do GitHub") sleep 8 ;;
    *) echo "o pacote não saiu: $r"; exit 1 ;;
  esac
done
echo "passou de 25 min esperando o pacote ($r)"; exit 1
