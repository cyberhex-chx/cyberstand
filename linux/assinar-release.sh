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
mkdir "$d/release" "$d/testado"
gh release download "$tag" -R $repo -D "$d/release" & gh run download "$rodada" -R $repo -p 'final-*' -D "$d/testado" & wait
publica=$(sed -n 's/^const CHAVE: &str = "\(.*\)";/\1/p' src/atualizar.rs)
[ "$(openssl pkey -in "$chave" -pubout -outform DER | tail -c 32 | base64)" = "$publica" ] || { echo "a chave não é a que o app espera" >&2; exit 1; }
for f in cyberstand-windows-x64.exe cyberstand-linux-x86_64.AppImage cyberstand-android.apk; do
  cmp "$d/release/$f" "$d"/testado/*/"$f"
  h=$(sha256sum "$d/release/$f" | cut -d' ' -f1)
  printf 'cyberstand 1\n%s\n%s\n%s\n' "$f" "${tag#v}" "$h" > "$d/texto"
  openssl pkeyutl -sign -rawin -inkey "$chave" -in "$d/texto" -out "$d/crua"
  base64 -w0 "$d/crua" > "$d/$f.assinatura"
done
gh release upload "$tag" -R $repo "$d"/*.assinatura --clobber
gh release edit "$tag" -R $repo --draft=false --latest
