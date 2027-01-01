# cyberspace.

Um projeto da cyberhex.

Transmite uma janela ou jogo, só com o som dele, direto para os amigos (P2P).
Também transmite a tela inteira, com todo o som do computador menos o do Discord,
ou uma câmera. O som pode levar também outros programas, um aparelho inteiro ou o
microfone (`src/mesa.rs`), e a câmera pode ir num canto (`src/canto.rs`).
Eles assistem pelo navegador ou pelo app, por um link, e quem está no app pode
transmitir na mesma sala. Cada um escolhe quais transmissões ver, várias ao mesmo
tempo se quiser, com volume próprio para cada uma, que fica guardado.

## Usar

    cargo build --release
    ./target/release/cyberstand

Clique na janela para transmitir e em "Convidar", que copia o link da sala. No app
basta o código dela, como `k7m2p-9xq4t`. Trocar de janela não derruba ninguém. O
código é fixo até você o trocar, em Salas; quem o tem entra, a menos que a sala tenha
senha. Dá para criar quantas salas quiser.

Sem interface: `--listar` e `--transmitir <app ou título>`. `--transmitir teste`
envia uma imagem gerada, sem capturar nada nem tocar som. `--assistir <código ou link> [app
ou título]` entra numa sala e, se pedido, transmite nela. `cyberstand <link>` abre
a janela já na sala. `CYBERSTAND_SOM=fakesink` assiste sem tocar som e
`CYBERSTAND_SENHA` traz a senha da sala.
`--fontes` lista o que pode ir no som, e o `--transmitir` aceita ordens pela entrada
(`microfone`, `mudo`, `programa <nome>`, `aparelho`, `pausar`, `camera`, `clipe <arquivo>`,
`rabiscos <segundos>`, `limpar`;
veja `obedecer`). `--atalho <transmitir | pausar | microfone | clipe>` manda a cópia aberta
agir; é o que os atalhos do Hyprland chamam (`src/atalhos.rs`).

O pacote da Microsoft Store sai de `windows/msix.py`, sem assinatura (a Store assina), como
o arquivo `loja-windows` de cada rodada de testes. O passo a passo
do envio está em `windows/LOJA.md`.

Não é preciso abrir portas no roteador. A página do espectador (`web/index.html`)
é publicada em https://cyberhex-chx.github.io/cyberstand/ a cada push. Para usar
outra cópia, informe o endereço em Ajustes (`local` usa a do próprio app).

Para aparecer no menu de aplicativos, ponha o binário no PATH e copie
`linux/cyberstand.desktop` para `~/.local/share/applications/` e
`linux/cyberstand.svg` para `~/.local/share/icons/hicolor/scalable/apps/`.

## Como funciona

- **Captura (Linux):** `ext-image-copy-capture` do compositor, em DMABuf, direto
  para o NVENC. O PID da janela vem do Hyprland; em outro compositor não há som.
- **Áudio (Linux):** nó próprio no PipeWire ligado às saídas dos processos da janela.
- **Som de uma aba:** para o sistema, o navegador inteiro é um programa só. Uma
  janelinha aberta nele (`src/aba.html`) captura a aba escolhida com
  `getDisplayMedia` e entrega o som ao app por uma porta local (`src/aba.rs`).
- **Windows:** Windows Graphics Capture e WASAPI process loopback. Já funcionou
  numa AMD RX 580. Na tela inteira, com o Discord aberto e assistindo
  a alguém, soma o som dos outros programas um a um, porque o Windows só deixa
  excluir um processo.
- **Envio:** codifica uma vez e manda o mesmo H.264 a cada pessoa por WebRTC.
  O upload é o bitrate vezes o número de pessoas. O bitrate recua quando
  alguém perde pacotes, até 30% do escolhido.
- **Segunda qualidade** (`src/leve.rs`), desligada por padrão em Ajustes: codifica a
  mesma imagem também em até 720p, 30 fps e 2,5 Mbps, só enquanto alguém a recebe.
  Quem perde pacotes por uns segundos passa para ela sozinho, e volta quando a
  conexão melhora; quem assiste também pode pedi-la. Cada uma tem o próprio bitrate,
  então uma conexão ruim não piora a imagem dos outros. Se a segunda codificação
  falhar, todos seguem na principal.
- **Sala:** não tem dono nem servidor. Cada app anuncia o que transmite, e quem
  quer ver pede só a ele; o que ninguém escolheu não gasta rede.
- **Recepção no app:** decodifica na placa de vídeo quando há suporte e desenha o
  quadro sem convertê-lo no processador (`src/palco.rs`).
- **Encontro:** brokers MQTT públicos levam só as ofertas de conexão, cifradas
  (AES-256-GCM) com o código da sala. Vídeo e som nunca passam por eles. O código
  tem 50 bits e passa por 600 mil voltas de PBKDF2, para não valer a pena
  adivinhá-lo; os de 22 caracteres, de antes da 1.0, continuam valendo.
- **Senha:** entra na chave, com mais 600 mil voltas, mas não no assunto do broker.
  Quem não a tem ouve que há gente e não entende nada. O link só leva o aviso
  `&senha`. Duas pessoas com a mesma senha errada se entendem entre si, então só quem
  criou a sala, ou quem já o ouviu (`certa`), prova que a senha confere.
- **Identidade** (`src/identidade.rs`): cada instalação, e cada navegador, tem uma chave
  P-256 e assina com ela tudo o que manda. O id de cada abertura sai da chave, então
  ninguém fala por outro. Quem usa a 1.x não assina e aparece como "versão antiga".
- **Em particular:** oferta, resposta, endereços e a senha do `turn` vão cifrados só para
  quem vai se conectar, com ECDH de chaves que duram uma abertura.
- **Regras da sala** (`src/pessoas.rs`): quem a criou assina "só entra quem eu aprovar" e a
  lista de aprovados; os outros repassam e cada app as aplica por conta própria.
- **Presença:** cada abertura do app ganha um id. O campo `c` das mensagens diz que
  dois ids são a mesma cópia, e o antigo sai na hora.
- **Rostos:** cada um anuncia o resumo (SHA-256) da foto e a cor. Quem não tem a
  foto a pede uma vez, e só aceita um JPEG de 256×256, de até 64 KB, que bata com o
  resumo (`src/retrato.rs`). Quem transmite conta às páginas quem o assiste.
- **Rede que bloqueia:** quem assiste insiste até conectar ou cancelar, com portas
  novas a cada 15 s no máximo. O registro dos dois lados diz como terminou:
  "conectou com 4 tentativas, em 38 s" ou "cancelada pela pessoa depois de…".
- **Zoom** (`src/ui/zoom.rs`; na página, `Zoom`): a roda do mouse ou a pinça aproximam a
  imagem onde o ponteiro está, até 8 vezes, e arrastar passeia por ela. Só muda a tela de
  quem assiste; os rabiscos seguem presos à imagem.
- **Janela separada** (`src/ui/soltas.rs`): no app, quem assiste pode pôr uma transmissão em
  janela própria, pelo botão no vídeo ou pelo botão direito. Ela se redesenha e se fecha sem
  depender da principal, que pode ficar minimizada. Fechá-la devolve a imagem à principal.
- **Latência:** quem transmite conta a demora da captura e a ida e volta; quem
  assiste compara os relógios pelos relatórios RTCP (`src/latencia.rs`). A imagem
  de teste traz a hora desenhada, e com ela os testes conferem a conta.

- **Atualização:** lê o último release do GitHub, confere o SHA-256 e instala ao
  fechar (`src/atualizar.rs`). Vale para o instalador do Windows e o AppImage; uma
  cópia compilada à mão só avisa. A tag precisa ser igual à versão do `Cargo.toml`.
- **Jogo aberto:** numa sala e sem transmitir, o app compara as janelas abertas com a
  lista pública de jogos do Discord, baixada uma vez por semana. A comparação é
  local; do Discord só se pede o ícone do jogo achado. Desliga-se nos ajustes.
- **Discord:** fala com o Discord de desktop pelo canal local dele. O botão publica
  o link da sala no perfil, então vem desligado, e some fora da própria sala ou se ela
  tem senha (`src/discord.rs`). O outro botão leva à página sem sala, que oferece o
  app para o sistema de quem a abre.

- **Links `cyberspace://sala/<segredo>`**, e os antigos `cyberstand://`: o instalador e o AppImage os registram.
  Se o app já está aberto, a nova cópia repassa o link a ele (`src/convite.rs`).

- **Registro:** `src/registro.rs` guarda as duas últimas aberturas do app na pasta
  de cache, sem links de sala, IPs nem nomes. Novas linhas usam `anotar!`; nunca
  passe a ela nome de pessoa ou título de janela.

- **Android** (`android/`): a página oficial numa janela própria, que abre os links
  `cyberstand://` e os convites `https`: o Android confere a posse deles no `assetlinks.json` do
  repositório `cyberhex-chx.github.io`. As salas guardadas, as pessoas e os ajustes são da página, que só os
  mostra dentro do app (`noAndroid` em `web/index.html`) e segue as regras de `src/`. O
  Java faz o que ela não alcança, por uma ponte de dois métodos (`Ponte` em
  `Principal.java`): compartilhar, a janela flutuante e o serviço que mantém o som com a
  tela apagada. Ao mudar algo em `android/`, atualize `APK_ATUAL` na página: é o que avisa
  quem tem o app antigo. Quem transmite a câmera é a própria página (objeto `camera` em
  `web/index.html`), com as mesmas mensagens do app do computador. Cada pessoa
  assistindo é uma codificação à parte, por isso o limite de 4. O `.apk` é feito
  só com as ferramentas do SDK (`android/empacotar.sh`) e a chave de assinatura
  fica nos segredos do repositório; sem a mesma chave o Android recusa atualizar.

## Limites

Se as duas pontas estiverem atrás de NAT simétrico/CGNAT sem IPv6, o P2P pode não
fechar. Preencha `turn` em `~/.config/cyberspace/config.json` para esses casos.

## Segurança

- **Quem tem o link, e a senha se houver, entra na sala**, salvo se ela só aceita quem você
  aprovar. Quem está nela pode ver o seu IP.
- **Pessoas:** o botão direito em alguém bloqueia, adiciona aos amigos, não deixa assistir,
  tira da sala e mostra o código de segurança, que se compara por voz. "Tirar da sala" troca o
  código e conta o novo, em particular, a quem fica.
- **O que isso não faz:** bloquear não apaga o que já foi gravado nem o IP já visto; quem apaga
  os ajustes ou cria outra identidade volta como outra pessoa; quem transmite pela 1.x não
  segue as regras da sala. Pela página, fora do app do Android, não há amigos nem bloqueados.
- **Brokers:** só veem bytes cifrados (AES-GCM, chave derivada do código da sala). Eles
  sabem os IPs de quem se liga e quando. Mensagens repetidas por estranhos são
  descartadas (`Horas` em `src/sinal.rs`).
- **Atualização:** o app confere a assinatura Ed25519 de cada release
  (`src/atualizar.rs`). A tag gera um rascunho, que só é publicado por
  `linux/assinar-release.sh`, no computador de quem tem a chave. Sem essa chave
  ninguém publica uma atualização, então guarde uma cópia dela.
- **Página:** a CSP só deixa rodar o script dela, pelo hash. Mudou o script, um teste
  diz o hash novo.
- **CI:** ações presas por commit; GStreamer, ferramentas e pacotes Python, por hash.
  Uma falha conhecida em qualquer biblioteca reprova a rodada (`deny.toml`).

## Marca

`marca/mago.svg` é o logotipo da cyberhex; dele saem o ícone do Linux, o `.ico` e
a página. `marca/mago-vazado.svg` é o mesmo, só no contorno
branco, para dentro do app. A fonte é a JetBrainsMono Nerd Font (OFL), em
`marca/fontes` só com as letras do português e vizinhas. Quem usava o app com o nome
antigo, Arquibancada, mantém os ajustes e o link da sala.

## Testes

    cargo test
    ARQ_IMAGENS=/tmp cargo test imagens   # imagens da interface, sem abrir janela

## Licença

GPL-3.0 (`LICENSE`): use, estude, mude e repasse; quem distribuir uma versão mudada
entrega o código dela nos mesmos termos. As bibliotecas têm as próprias licenças, que
vão na pasta `licencas` de cada pacote. Em `terceiros/` está o que alteramos dos outros,
e em `web/qr/`, sem nenhuma mudança, jsQR (Apache-2.0) e qrcode-generator (MIT), que leem e
desenham os códigos QR; a página só os baixa quando se pede e confere o hash deles.
