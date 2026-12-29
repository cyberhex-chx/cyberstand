# Para os testes do GitHub: `. testes/esperar.sh`
# Se o teste falhar, mostra o que os programas escreveram.
trap 'r=$?; [ $r = 0 ] || tail -n 30 ./*.log 2>/dev/null; exit $r' EXIT

# ate <limite em segundos> <o que se espera> <comando...>
# Continua assim que o comando der certo; falha se passar do limite.
ate() {
  local comeco=$SECONDS limite=$1 oque=$2; shift 2
  until "$@" > /dev/null 2>&1; do
    [ $((SECONDS - comeco)) -lt "$limite" ] || { echo "passou de $limite s esperando: $oque"; return 1; }
    sleep 0.2
  done
  echo "$oque: $((SECONDS - comeco)) s"
}

# Transmissor pronto: já mostrou o link e está ligado a um broker.
no_ar() { grep -q '^http' "$1" && grep -q 'sinal true' "$1"; }
link() { grep -m1 '^http' "$1"; }
# ajustes <arquivo> <nome>
ajustes() { echo '{"nome":"'"$2"'","pagina":"local","altura_max":480,"fps":30,"kbps":2000}' > "$1"; }
nao() { ! "$@"; }

# assinar_teste <nome> <sha256> <saida>: assina a versão 99.0.0 com uma chave feita
# agora, e diz ao app, em CYBERSTAND_CHAVE, para aceitá-la.
assinar_teste() {
  # Caminho relativo: o openssl do Windows não entende /tmp.
  local d; d=$(mktemp -d ./chave.XXXX)
  openssl genpkey -algorithm ed25519 -out "$d/k"
  printf 'cyberstand 1\n%s\n99.0.0\n%s\n' "$1" "$2" > "$d/t"
  openssl pkeyutl -sign -rawin -inkey "$d/k" -in "$d/t" -out "$d/s"
  base64 "$d/s" | tr -d '\r\n' > "$3"
  export CYBERSTAND_CHAVE; CYBERSTAND_CHAVE=$(openssl pkey -in "$d/k" -pubout -outform DER | tail -c 32 | base64 | tr -d '\r\n')
  rm -r "$d"
}
