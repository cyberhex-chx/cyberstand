# Mapa do código

Nomes em vez de números de linha, que mudam. Para achar: `grep -n 'fn transmitir' src/sala.rs`.

## Por assunto

| Assunto | App (`src/`) | Página (`web/index.html`) |
|---|---|---|
| Estado da sala, quem está nela | `sala.rs`: `Motor` decide, `Evento` entra, `Painel` sai para a tela | `tratar`, `oi`, `desenhar` |
| Mensagens cifradas, brokers MQTT, código e senha | `sinal.rs`: `Sinal`, `Cofre`, `Horas` | `Mqtt`, `preparar`, `cifrar`, `repetida` |
| Identidade, assinatura, código de segurança | `identidade.rs`: `Identidade`, `Sessao`, `Par`, `conferir` | `fazerSessao`, `assinar`, `conferir`, `codigoDeSeguranca` |
| Amigos, bloqueio, quem pode assistir | `pessoas.rs`; em `Motor`: `pode_ver`, `perguntar`, `decidir`, `mudar_pessoas` | `podeVer`, `decidir`, `mudarRelacao`, `aplicarQuemVe` |
| Sala fechada, aprovar, expulsar, trocar código | `Motor`: `mudar_regras`, `aprovar`, `expulsar`, `contar_o_codigo` | `aprenderRegras`, `mudarDeCodigo`; nas salas criadas no Android: `mudarEntrada`, `bater`, `aprovar`, `trocarCodigo` |
| Transmitir | `Motor::transmitir`, `Captura` (em `sala.rs`), `espectador.rs` | `camera` (só câmera) |
| Segunda qualidade, e quem recebe qual | `leve.rs`: `Leve`, `Juiz`; `Motor::repartir`; `Espectador::enviar_video` | `pedirLeve` |
| Bitrate que recua | `sala.rs`: `Regulador` | `camera` |
| Assistir, decodificar, desenhar | `assistir.rs`, `palco.rs` | `Fonte` |
| Insistir na conexão bloqueada | `Motor::insistir`, `Insistencia`; IP público em `endereco.rs` | `Fonte`, `PRAZO` |
| Latência | `latencia.rs` | `Fonte` |
| Captura de janela e tela, encoder | `plataforma/{linux,windows}.rs`: `listar`, `montar_video` | |
| Som do jogo, da tela, de aparelho | `plataforma/linux_audio.rs`, `plataforma/windows.rs`: `captar` | |
| Mistura do som, microfone, pausa | `mesa.rs`, `ui/mesa.rs` | |
| Som de uma aba do navegador | `aba.rs`, `aba.html` | |
| Câmera, e câmera no canto | `plataforma/camera.rs`, `canto.rs` | `camera` |
| Nivelador e volume guardado | `nivelador.rs`; `pessoas.rs`: `guardar_volume` | `nivelar`, `guardarVolume` |
| Zoom no que se assiste | `ui/zoom.rs`; `palco.rs` desenha só o pedaço à vista | `Zoom` |
| Rabiscos | `riscos.rs`, `ui/rabiscos.rs`; por cima da tela, `camada/` | `Lousa` |
| Clipes de 30 segundos | `clipe.rs` | |
| Foto e cor de pessoa e de sala | `retrato.rs`, `ui/rosto.rs` | `receberFoto`, `rosto`, `recorte`, `mudarCara` |
| Cor do app | `ui/pecas.rs`; `App::vestir_a_cor` | `tons`, `pintarTema` |
| Jogo aberto sugerido | `jogos.rs`, `ui/jogo.rs`, `plataforma/nomes.rs` | |
| Sons de aviso | `avisos.rs` | `NOTAS`, `avisar` |
| Convites, links, código QR | `convite.rs`, `ui/salas.rs` | `lerConvite`, `convidar`, `leitor` |
| Salas guardadas | `config.rs`: `Guardada`; `ui/salas.rs` | `salas`, `listarSalas` (só Android) |
| Ajustes | `config.rs`: `Config` e seus padrões; `ui/ajustes.rs` | `ajuste`, `mostrarAjustes` |
| Arranjo das transmissões na tela | `ui/arranjo.rs` | `grade`, `destaque`, `arrumar` |
| Transmissão em janela própria | `ui/soltas.rs`; `App::soltar`, `recolher`, `desenhar_solta` | |
| Atualização assinada | `atualizar.rs`, `linux/assinar-release.sh` | |
| Discord, bandeja, atalhos | `discord.rs`, `bandeja*.rs`, `atalhos.rs` | |
| Registro para mandar quando falha | `registro.rs` | |
| Linha de comando | `main.rs`: `executar`, `obedecer` | |
| Baixar o app | | `APPS`, `mostrarDownload` |

"Bloqueio" são duas coisas: a pessoa bloqueada é `Relacao::Bloqueada` (`pessoas.rs`); a constante
`BLOQUEIO` (`sala.rs`) é a rede que impede a conexão. Quase todo módulo explica o que faz nas linhas
`//!` do topo: `grep '^//!' src/<arquivo>.rs`.

## Telas do app (`src/ui/`)

`mod.rs` tem o `App`, e `Casa`, que o entrega ao eframe: `lateral`, `barra`, `conteudo`, `pagina_sala`, `palco`, `controles`, `meu_painel`.
`seletor.rs` escolhe o que transmitir, `gente.rs` traz pessoas e pedidos, `icones.rs` os ícones,
`soltas.rs` as transmissões em janela própria, `testes.rs` os testes das telas. Como elas são: `docs/telas/` (imagens da 1.6, antes do nome novo;
abra só a que interessa).

## Android (`android/`)

`Principal.java` abre a página, os links e a janela flutuante; a `Ponte` tem `compartilhar` e
`estado`. `Servico.java` mantém o som com a tela apagada. Na página, o que é só dele está atrás de
`noAndroid`, e fala com o Java por `ponte`.

## Mensagens da sala (campo `t`)

- **Presença:** `oi` (quem chega ou segue aqui), `sala` (o que alguém transmite), `tchau`.
- **Conexão:** `oferta`, `resposta`, `ice`, `refazer`, `cheia`.
- **Entrada:** `senha`, `espera`, `abriu`, `fechou`, `caiu`, `mudou` (o código novo, cifrado para cada um).
- **Resto:** `avatar`, `risco`, `apaga`, `rede` (latência).

Quem recebe no app: `Motor::de_quem_assiste` e `Motor::de_quem_transmite`; na página, `tratar`.
`pronto` e `ilegivel` não viajam: são avisos de `sinal.rs` ao `Motor`.

## Pacotes

`linux/empacotar.sh` (AppImage), `windows/empacotar.py` e `instalador.iss`, `windows/msix.py` (Store,
veja `windows/LOJA.md`), `android/empacotar.sh`. `terceiros/rumqttc` é cópia com uma dependência
atualizada (`terceiros/LEIA.md`).
