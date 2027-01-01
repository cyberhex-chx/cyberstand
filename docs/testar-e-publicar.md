# Testar e publicar

## Testar

    cargo test                            # unidade, telas e hash da página
    cargo test <nome> -- --test-threads=1 # só o que mudou
    ARQ_IMAGENS=/tmp cargo test imagens   # imagens das telas, sem abrir janela

Para compilar numa Ubuntu 24.04: `linux/dependencias.sh`. Os roteiros de ponta a ponta estão em
`testes/`, e cada um diz no começo o que confere e como se chama:

| Mudou | Rode |
|---|---|
| pessoas, sala fechada, convivência com a 1.5.2 | `pessoas.mjs` |
| identidade | `identidade.mjs` |
| senha | `senha.mjs` |
| foto, plateia, conexão que insiste | `avatar.mjs` |
| rabiscos | `rabiscos.mjs`, `camada.sh` |
| som, microfone, pausa, câmera no canto | `mesa.mjs`, `aba.mjs` |
| segunda qualidade, troca de qualidade por pessoa | `leve.mjs` (usa `iptables`, com `sudo`) |
| câmera pela página | `camera.mjs` |
| telas do Android | `celular.mjs`; num emulador, `android*.sh` |
| arranjos, zoom, botão de baixar | `arranjos.mjs`, `baixar.mjs` |
| janelas separadas | `janelas.sh` (usa `sway`, `grim`, `openbox` e `xdotool`) |
| atualização | `da-1.5.sh`, `windows/instalador.sh` |

Variáveis de teste: `CYBERSTAND_CONFIG` (sempre, com arquivo temporário), `CYBERSTAND_SOM=fakesink`,
`CYBERSTAND_SENHA`.

No GitHub, `testar.yml` roda 13 trabalhos em push para `main` ou ramos `v*`. Outros ramos e pull
requests não disparam nada sozinhos: use `workflow_dispatch`, dizendo em `assunto` o que a rodada
testa. Ele vira o título dela na lista:

    gh api repos/cyberhex-chx/cyberstand/actions/workflows/testar.yml/dispatches \
      -f ref=<ramo> -f 'inputs[assunto]=Segunda qualidade: troca automática na página (PR 4)'

Diga a mudança e, se for repetição, o que mudou desde a anterior. "Testar" ou "correções" não servem.

Em push, o título é o do commit. Ao juntar um PR, use o título dele no commit de junção
(`commit_title`), e não "Merge pull request #N from ...".

## Publicar uma versão

1. Suba a versão em `Cargo.toml` e `Cargo.lock`, e as novidades em `marca/NOTAS.md`. Mudou `android/`, também `APK_ATUAL`.
2. Envie a um ramo `v*` e espere os 13 trabalhos. Um vermelho, não publica.
3. Pergunte se pode publicar. Com o sim, leve o mesmo commit a `main` e crie a tag `vX.Y.Z`, igual à do `Cargo.toml`. `release.yml` reaproveita
   a rodada aprovada e faz um rascunho com 6 arquivos.
4. `linux/assinar-release.sh vX.Y.Z` assina e publica. Só roda no computador do Pedro, onde está a chave.
   Mudou `APK_ATUAL`? Leve o commit a `main` só depois deste passo: a página vai ao ar na hora e anunciaria um
   `.apk` que ainda não dá para baixar. A tag pode apontar para o commit do ramo.
5. Confira as assinaturas, a página no ar e um dos pacotes baixado.

Mudança só na página não precisa de versão: testes verdes e push em `main`, que já a publica.

**Pergunte antes de publicar,** mesmo com os testes verdes: alguém pode querer pôr mais alguma coisa na
versão. Vale também para a página. Decidido pelo Pedro em 1/1/2027, no lugar do combinado de 30/12/2026.
