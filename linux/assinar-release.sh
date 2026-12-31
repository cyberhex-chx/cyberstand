#!/bin/bash
# Assina um release em rascunho e o publica. Roda no computador de quem tem a
# chave, nunca no GitHub. uso: linux/assinar-release.sh v1.2.2
# A chave: ~/Backups/cyberstand-assinatura/chave.pem, ou CHAVE_RELEASE.
set -euo pipefail
tag=$1 repo=cyberhex-chx/cyberstand chave=${CHAVE_RELEASE:-$HOME/Backups/cyberstand-assinatura/chave.pem}
cd "$(dirname "$0")/.."
# O rascunho precisa ter exatamente o que os testes aprovaram para este commit.
commit=$(git rev-parse "$tag^{commit}")
rodada=$(GITHUB_REPOSITORY=$repo python3 testes/aprovada.py "$commit" | sed -n 's/^rodada=//p')
if [ -z "$rodada" ]; then
  # Sem rodada anterior, o próprio release testou.
  rodada=$(gh run list -R $repo --workflow release.yml --commit "$commit" --status success --limit 1 --json databaseId -q '.[0].databaseId')
fi
[ -n "$rodada" ] || { echo "nenhuma rodada aprovada para $commit" >&2; exit 1; }
d=$(mktemp -d); trap 'rm -r "$d"' EXIT
# Baixa só o que foi testado. Do rascunho basta o hash que o GitHub calculou de cada
# arquivo; release.yml já os comparou byte a byte. Assina-se o hash feito aqui: se o
# rascunho tivesse outro arquivo, o app o recusaria.
gh run download "$rodada" -R $repo -p 'final-*' -p 'testado-*' -D "$d/testado"
gh release view "$tag" -R $repo --json assets -q '.assets[] | "\(.name) \(.digest)"' > "$d/rascunho"
publica=$(sed -n 's/^const CHAVE: &str = "\(.*\)";/\1/p' src/atualizar.rs)
[ "$(openssl pkey -in "$chave" -pubout -outform DER | tail -c 32 | base64)" = "$publica" ] || { echo "a chave não é a que o app espera" >&2; exit 1; }
arquivos="cyberstand-android.apk cyberstand-linux-x86_64.AppImage cyberstand-windows-x64.exe"
# Cada um com os dois nomes: sem o antigo, as versões 1.x nunca mais se atualizariam.
nomes="${arquivos//cyberstand-/cyberspace-} $arquivos"
# Nada além deles, a não ser assinaturas de uma tentativa interrompida.
[ "$(cut -d' ' -f1 "$d/rascunho" | grep -v '\.assinatura$' | LC_ALL=C sort | xargs)" = "$nomes" ] || { echo "o rascunho tem arquivos demais ou de menos:" >&2; cat "$d/rascunho" >&2; exit 1; }
usados=("$d"/testado/testado-*/testado.sha256)
[ ${#usados[@]} = 3 ] || { echo "faltam os hashes do que os testes usaram" >&2; exit 1; }
for t in "${usados[@]}"; do (cd "$d/testado/final-linux-$commit" && sha256sum -c --strict --quiet "$t") || { echo "o AppImage não é o que os testes usaram" >&2; exit 1; }; done
for f in $nomes; do
  h=$(sha256sum "$d"/testado/final-*/"cyberstand-${f#*-}" | cut -d' ' -f1)
  grep -qxF "$f sha256:$h" "$d/rascunho" || { echo "$f do rascunho não é o testado" >&2; exit 1; }
  printf 'cyberstand 1\n%s\n%s\n%s\n' "$f" "${tag#v}" "$h" > "$d/texto"
  openssl pkeyutl -sign -rawin -inkey "$chave" -in "$d/texto" -out "$d/crua"
  base64 -w0 "$d/crua" > "$d/$f.assinatura"
done
gh release upload "$tag" -R $repo "$d"/*.assinatura --clobber
gh release edit "$tag" -R $repo --draft=false --latest
