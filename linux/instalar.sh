#!/bin/sh
# Instala pacotes numa Ubuntu 24.04. uso: sudo sh linux/instalar.sh <pacotes...>
# Um servidor de pacotes lento já prendeu os testes por 8 minutos: o download que se
# arrasta é cortado e continua de onde parou, noutra conexão. Instalar, só uma vez.
set -e
export DEBIAN_FRONTEND=noninteractive
t=$(date +%s)
passou() { echo "$1: $(($(date +%s) - t)) s"; }
insistir() {
  limite=$1; shift
  for vez in 1 2 3 4; do
    timeout "$limite" "$@" > /dev/null && return
    echo "o apt falhou ou passou de $limite s (tentativa $vez): $2"
  done
  return 1
}
insistir 60 apt-get update -qq -o Acquire::http::Timeout=20
insistir 120 apt-get install -y -qq --no-install-recommends --download-only -o Acquire::http::Timeout=20 "$@"
passou "pacotes baixados"
apt-get install -y -qq --no-install-recommends "$@" > /dev/null
passou "pacotes instalados"
