# Enviar à Microsoft Store

O pacote sai pronto de cada rodada de testes (`loja-windows`). Falta só a identidade.

1. Crie a conta de desenvolvedor no Partner Center (partner.microsoft.com) e reserve o nome **cyberstand.**
2. Em "Identidade do produto", copie para `windows/loja.json`: `Package/Identity/Name` em `nome`, `Package/Identity/Publisher` em `editor` e `PublisherDisplayName` em `editor_visivel`.
3. Mande a mudança para o GitHub, espere os testes e baixe `loja-windows` da rodada.
4. Num envio novo, suba o `.msix` (sem assinatura mesmo: a Store assina) e preencha com os textos abaixo.

Depois, cada versão nova é um envio novo com o `.msix` dela.

**Privacidade:** https://cyberhex-chx.github.io/cyberstand/privacidade.html

**Por que `runFullTrust`** (o formulário pede em inglês):
> cyberstand is a desktop (Win32) application packaged as MSIX. It needs full trust to capture the window chosen by the user, to capture the audio of only that application through WASAPI process loopback, to register optional global hotkeys, and to talk to the local Discord client when the user turns that on.

**Descrição curta:** Transmita uma janela ou jogo, só com o som dele, direto para os amigos.

**Descrição:**
> Escolha a janela do jogo, mande o link e pronto: os amigos assistem pelo navegador, sem instalar nada, ou pelo próprio app. O som é só o do jogo. O Discord fica de fora.
>
> - Janela, tela inteira ou câmera, até 4K e 120 quadros por segundo
> - Escolha o que vai no som: outros programas, um aparelho inteiro, o microfone
> - A sua câmera num canto da imagem
> - Pausa que congela a imagem sem derrubar ninguém
> - Os últimos 30 segundos salvos em vídeo com um clique ou um atalho
> - Todos na sala podem transmitir ao mesmo tempo
>
> A conexão é direta entre vocês. Por isso, quem entra na sala pode descobrir o seu endereço IP: mande o link só a quem você conhece.

**Notas para quem revisa** (em inglês):
> No account is needed. Settings > "Transmissão de teste" > "Testar" broadcasts a generated picture. Click "Convidar" and open the copied link in a browser to watch it.
