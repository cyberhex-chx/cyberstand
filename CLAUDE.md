# cyberspace. (repositório `cyberstand`)

App em Rust (egui + GStreamer) que transmite janela, tela ou câmera direto para os amigos, por
WebRTC. Quem assiste usa o app, a página (`web/index.html`) ou o app do Android, que é a página
numa WebView. Tudo em português: código, commits, testes e textos.

## Onde procurar

Leia só o que a tarefa pede. Não abra por inteiro `src/sala.rs`, `src/ui/mod.rs`,
`src/ui/testes.rs` nem `web/index.html`: ache o nome no mapa, use `grep -n` e leia o trecho.

| Para | Leia |
|---|---|
| achar o arquivo e a função de um assunto | `docs/mapa.md` |
| saber o que existe, o que falta e por que algo é assim | `docs/estado.md` |
| entender como funciona por dentro, limites e segurança | `README.md` (por seção) |
| saber o que mudou em cada versão | `marca/NOTAS.md` |
| testar ou publicar | `docs/testar-e-publicar.md` |
| revisar um PR | agente `revisor`, em `.claude/agents/revisor.md` |

Ignore nas buscas: `terceiros/`, `web/qr/`, `Cargo.lock`, `docs/telas/`.

## Regras que quebram coisas se esquecidas

- **Nomes antigos que ficam:** repositório, binário, `cyberstand://`, endereço da página e assuntos
  do broker. Mudar um deles separa versões ou para a atualização (`docs/estado.md`).
- **App e página falam o mesmo protocolo.** Mudou mensagem, chave ou regra em `src/`, mude também em
  `web/index.html`, e o contrário. Versões 1.5 ainda entram nas salas.
- **Mudou o script da página,** o hash da CSP muda: `cargo test` diz qual usar.
- **Mudou algo em `android/`,** atualize `APK_ATUAL` na página.
- **Teste novo em `testar.yml`** entra também em `testes/aprovada.py`, se for um trabalho novo.
- **Nomes que o Pedro lê no GitHub** dizem o assunto. Ramo novo: `claude/<assunto-em-poucas-palavras>`,
  como `claude/segunda-qualidade`, mesmo que a sessão sugira `claude/project-thread-xxxxxx`; não
  renomeie ramo com PR aberto. Rodada manual de `testar.yml`: preencha `assunto`
  (`docs/testar-e-publicar.md`).
- **`anotar!` nunca recebe** nome de pessoa nem título de janela.
- **Ao rodar o app em teste,** use sempre `CYBERSTAND_CONFIG=<arquivo temporário>`: sem isso ele entra
  nas salas de verdade da pessoa.
- **No computador do Pedro,** avise antes de compilar ou rodar algo pesado.
- **Pergunte antes de publicar,** mesmo com os testes verdes. Push em `main` que toque em `web/`
  publica a página na hora.

Mudou a estrutura, uma decisão ou uma pendência? Atualize `docs/` no mesmo commit.
