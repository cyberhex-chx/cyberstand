# Estado e decisões

Em 1/1/2027. Versão publicada: **2.2.0** (1/1/2027). Detalhe de cada versão: `marca/NOTAS.md`.

## O que existe

- **Transmitir:** janela, tela inteira ou câmera; 720p a 2160p, 30, 60 ou 120 fps. Padrão: 1080p, 60 fps,
  10 Mbps, até 8 pessoas. Som só do jogo, mais programas, aparelho, aba ou microfone. Câmera no canto,
  pausa, clipe de 30 s, rabiscos, atalhos globais, sugestão do jogo aberto.
- **Segunda qualidade:** até 720p, 30 fps e 2,5 Mbps, para quem perde pacotes ou a pede. Desligada por padrão.
- **Assistir:** várias ao mesmo tempo, volume guardado por pessoa e por transmissão, nivelador, três
  arranjos de tela, latência à mostra, zoom. No computador, cada transmissão pode ir para uma janela
  própria, se a pessoa pedir; feito depois da 2.2.0, ainda sem versão publicada.
- **Salas:** nome, senha, foto e cor; código QR; só para aprovados; expulsar trocando o código.
- **Pessoas:** identidade assinada, amigos, bloqueio, quem pode assistir, código de segurança.
- **Android:** salas guardadas, janela flutuante, som com a tela apagada, câmera para até 4 pessoas.

## O que falta

Com o Pedro:
- Trocar o nome do aplicativo para "cyberspace." no portal de desenvolvedor do Discord.
- Próxima versão: `android/` mudou depois da 2.2.0 ("Sair" na notificação fecha a janela flutuante), então suba também `APK_ATUAL`.
- Conferir num celular de verdade: som por 10 minutos com a tela apagada, Bluetooth, convite abrindo no app.
- Conferir com amigos na 2.x: bloquear, pedir para assistir, sala fechada. E rabiscos sobre um jogo no Windows.

Ideias adiadas no plano da 2.0, sem data: convites que expiram, moderadores, repositório com o
nome novo. Só se o app for divulgado: assinatura do Windows, servidor
de sinal próprio, termos de uso, contato para abuso.

Limites conhecidos:
- No Linux só transmite no Hyprland. No Windows, falta ver em placas NVIDIA e Intel de verdade.
- A segunda qualidade só foi testada com codificação por software; falta medir o peso numa placa de verdade.
- Sem servidor de repasse: NAT dos dois lados sem IPv6 pode não conectar, salvo com `turn` próprio.
- Cada pessoa assistindo soma ao upload de quem transmite o bitrate inteiro da qualidade que recebe.
- Janelas separadas com X11 e monitor de 60 Hz: falta medir se uma atrasa a outra, e falta vê-las num
  Windows de verdade. No Windows só a principal espera o monitor; no Wayland, nenhuma.
- No Wayland fora do Hyprland não dá para pôr uma janela separada na frente: lá, em vez de "Mostrar a
  janela", o app oferece trazê-la para a principal.
- No Android não dá para tirar uma pessoa da sala, só trocar o código para todos. Não transmite a tela.
- Na página comum não há amigos nem bloqueados.

## Decisões, e por quê

| Decisão | Motivo |
|---|---|
| O repositório segue `cyberstand` | A 1.5.2 só aceita downloads deste endereço |
| Cada release leva os arquivos com os dois nomes | As versões 1.x procuram `cyberstand-*` |
| Rótulos internos da cifra e dos brokers não mudam | Versões diferentes deixariam de se encontrar |
| `cyberhex-chx.github.io` precisa existir | O `assetlinks.json` dele faz o convite abrir no app do Android |
| Aceitar a 1.5 em toda a 2.x, menos em sala fechada | A 1.x não assina nem segue as regras da sala |
| Salas novas nascem abertas | Uso entre amigos; rever se o app for divulgado |
| Bloqueado vê "lugares ocupados" | Não contar a ele que foi bloqueado |
| Uma identidade para todas as salas | O bloqueio acompanha a pessoa; dá para criar outra |
| Sem botão "denunciar" | Não há quem receba |
| Sem servidor de repasse | O Pedro não pretende ter um; por isso o IP fica visível a quem está na sala |
| GPL-3.0 | Versões derivadas continuam abertas |
| Segunda qualidade desligada | Não se sabe a rede nem a placa de vídeo de quem transmite; codificar duas vezes pesa |
| Rabiscos desligados, e escolhidos junto do que transmitir | A camada por cima do jogo pode incomodar anti-cheat |
| A cor escolhida é aplicada exata | O texto por cima é que vira branco ou preto |
| Câmera do celular até 15 Mbps | Ele codifica uma vez por pessoa; o Pedro preferiu manter |
| Tudo abre na janela principal; separar é um pedido, a cada transmissão | O Pedro quis como opção, e não obrigatório |
| Fechar a janela separada devolve a transmissão à principal | Não se perde a conexão nem o som por engano; "Parar de ver" é outro botão |
| A senha não vai no link nem no QR | Quem acha o link não entra |
