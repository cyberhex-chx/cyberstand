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

# anunciar <pasta> <versão> <arquivo...>: faz de conta que os arquivos da pasta são um
# release, servido em 127.0.0.1:8123. Assina com uma chave feita agora e a passa ao app
# em CYBERSTAND_CHAVE.
anunciar() {
  # Caminho relativo: o openssl do Windows não entende /tmp.
  local pasta=$1 versao=$2 d h f itens=; shift 2; d=$(mktemp -d ./chave.XXXX)
  openssl genpkey -algorithm ed25519 -out "$d/k"
  for f in "$@"; do
    h=$(sha256sum "$pasta/$f" | cut -d' ' -f1)
    printf 'cyberstand 1\n%s\n%s\n%s\n' "$f" "$versao" "$h" > "$d/t"
    openssl pkeyutl -sign -rawin -inkey "$d/k" -in "$d/t" -out "$d/s"
    base64 "$d/s" | tr -d '\r\n' > "$pasta/$f.assinatura"
    itens+=',{"name":"'$f'","digest":"sha256:'$h'","browser_download_url":"http://127.0.0.1:8123/'$f'"},{"name":"'$f'.assinatura","browser_download_url":"http://127.0.0.1:8123/'$f'.assinatura"}'
  done
  echo '{"tag_name":"v'"$versao"'","assets":['"${itens#,}"']}' > "$pasta/latest.json"
  export CYBERSTAND_CHAVE CYBERSTAND_ATUALIZACAO=http://127.0.0.1:8123/latest.json
  # Uma chave que comece com "/" pareceria um caminho ao bash do Windows, que o traduziria.
  export MSYS2_ENV_CONV_EXCL=CYBERSTAND_CHAVE
  CYBERSTAND_CHAVE=$(openssl pkey -in "$d/k" -pubout -outform DER | tail -c 32 | base64 | tr -d '\r\n')
  rm -r "$d"
}
servir() { "$1" -m http.server 8123 --bind 127.0.0.1 -d "$2" > /dev/null 2>&1 & ate 20 "servidor" curl -sf http://127.0.0.1:8123/latest.json; }
versao_daqui() { sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1; }
# a_1_5 <arquivo> <sha256>: a última versão com o nome antigo, como foi publicada.
a_1_5() {
  curl -sSfL --retry 3 -o "velho-$1" "https://github.com/cyberhex-chx/cyberstand/releases/download/v1.5.2/$1"
  echo "$2 *velho-$1" | sha256sum -c
}
