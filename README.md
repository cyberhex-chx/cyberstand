# Arquibancada

Transmite uma janela ou jogo, só com o som dele, direto para os amigos (P2P).
Eles assistem pelo navegador, por um link.

## Usar

    cargo build --release
    ./target/release/arquibancada

Clique na janela para transmitir e em "Copiar link da sala". Trocar de janela
não derruba ninguém. O link é fixo até você usar "Trocar o link da sala"; quem
tem o link entra.

Sem interface: `--listar` e `--transmitir <app ou título>`. `--transmitir teste`
envia uma imagem gerada, sem capturar nada nem tocar som.

Não é preciso abrir portas no roteador. A página do espectador (`web/index.html`)
é publicada em https://ignis-iso.github.io/arquibancada/ a cada push. Para usar
outra cópia, informe o endereço em Ajustes (`local` usa a do próprio app).

Para aparecer no menu de aplicativos, ponha o binário no PATH e copie
`linux/arquibancada.desktop` para `~/.local/share/applications/` e
`linux/arquibancada.svg` para `~/.local/share/icons/hicolor/scalable/apps/`.

## Como funciona

- **Captura (Linux):** `ext-image-copy-capture` do compositor, em DMABuf, direto
  para o NVENC. O PID da janela vem do Hyprland; em outro compositor não há som.
- **Áudio (Linux):** nó próprio no PipeWire ligado às saídas dos processos da janela.
- **Windows:** Windows Graphics Capture e WASAPI process loopback. Ainda não
  testado em uma máquina real.
- **Envio:** codifica uma vez e manda o mesmo H.264 a cada pessoa por WebRTC.
  O upload é o bitrate vezes o número de pessoas. O bitrate recua quando
  alguém perde pacotes, até 30% do escolhido.
- **Encontro:** brokers MQTT públicos levam só as ofertas de conexão, cifradas
  (AES-256-GCM) com o segredo do link. Vídeo e som nunca passam por eles.

## Limites

Se as duas pontas estiverem atrás de NAT simétrico/CGNAT sem IPv6, o P2P pode não
fechar. Preencha `turn` em `~/.config/arquibancada/config.json` para esses casos.

## Testes

    cargo test
    ARQ_IMAGENS=/tmp cargo test imagens   # imagens da interface, sem abrir janela
