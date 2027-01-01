#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod aba;
mod assistir;
mod atalhos;
mod atualizar;
mod avisos;
mod bandeja;
mod camada;
mod canto;
mod clipe;
mod config;
mod convite;
mod discord;
mod endereco;
mod espectador;
mod identidade;
mod jogos;
mod latencia;
mod leve;
mod mesa;
mod nivelador;
mod palco;
mod pessoas;
mod plataforma;
mod registro;
mod retrato;
mod riscos;
mod sala;
mod sinal;
mod ui;

use anyhow::{anyhow, Result};
use config::Config;
use plataforma::Qualidade;
use sala::{Evento, Sala};
use std::{
    io::Read,
    sync::mpsc::{channel, Sender},
};

/// Serve a página do espectador só para este computador, para conferir a
/// própria transmissão antes de publicar a página. Também recebe os links que
/// outra cópia do app repassa, com o código que só ela conhece.
fn servir_pagina(convites: Option<(String, Sender<String>)>) -> Result<u16> {
    let s = tiny_http::Server::http("127.0.0.1:47800")
        .or_else(|_| tiny_http::Server::http("127.0.0.1:0"))
        .map_err(|e| anyhow!("página local: {e}"))?;
    let porta = s.server_addr().to_ip().map(|a| a.port()).unwrap_or(0);
    std::thread::spawn(move || {
        for mut r in s.incoming_requests() {
            if matches!(r.url(), "/entrar" | "/atalho") {
                let atalho = r.url() == "/atalho";
                let certo = convites.as_ref().is_some_and(|(c, _)| r.headers().iter().any(|h| h.field.equiv("X-Cyberstand") && h.value.as_str() == c));
                let mut link = String::new();
                let lido = certo && r.as_reader().take(4096).read_to_string(&mut link).is_ok();
                // Direto à sala: com a janela escondida a interface pode estar parada.
                let lido = lido && (!atalho || atalhos::Acao::da_palavra(&link).is_some_and(atalhos::agir));
                if let (true, false, Some((_, tx))) = (lido, atalho, &convites) {
                    let _ = tx.send(link);
                }
                let _ = r.respond(tiny_http::Response::empty(if lido { 204 } else { 403 }));
                continue;
            }
            let h = tiny_http::Header::from_bytes("Content-Type", "text/html; charset=utf-8").unwrap();
            let _ = r.respond(tiny_http::Response::from_string(include_str!("../web/index.html")).with_header(h));
        }
    });
    Ok(porta)
}

fn abrir_janela(link: Option<String>) -> Result<()> {
    let cfg = Config::carregar()?;
    if link.as_ref().is_some_and(|l| convite::repassar(l)) {
        return Ok(());
    }
    registro::iniciar(&cfg);
    let codigo = config::novo_codigo_interno();
    let (tx, convites) = channel();
    if let Some(l) = link {
        tx.send(l)?;
    }
    let porta = servir_pagina(Some((codigo.clone(), tx)))?;
    if let Err(e) = convite::anotar(porta, &codigo).and_then(|_| convite::registrar()) {
        crate::anotar!("links do navegador: {e:#}");
    }
    ui::abrir(cfg, porta, convites)
}

/// No pacote do Windows, os plugins do GStreamer ficam ao lado do programa.
#[cfg(windows)]
fn usar_plugins_do_pacote() {
    let Some(p) = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("plugins"))) else { return };
    if p.is_dir() {
        let registro = config::pasta_de_cache();
        let _ = std::fs::create_dir_all(&registro);
        // Seguro: nenhuma outra thread existe ainda.
        unsafe {
            std::env::set_var("GST_PLUGIN_SYSTEM_PATH_1_0", &p);
            std::env::set_var("GST_PLUGIN_PATH_1_0", "");
            std::env::set_var("GST_REGISTRY_1_0", registro.join("plugins.bin"));
            std::env::set_var("GST_REGISTRY_FORK", "no");
        }
    }
}

fn main() -> Result<()> {
    let r = executar();
    if let Err(e) = &r {
        anotar!("encerrado com erro: {e:#}");
    }
    #[cfg(windows)]
    if let (Err(e), None) = (&r, std::env::args().nth(1)) {
        plataforma::mostrar_erro(&format!("Não foi possível abrir: {e:#}"));
    }
    r
}

/// A janela ou tela cujo id, app ou título contém o texto.
fn achar(alvo: &str) -> Result<plataforma::Janela> {
    let alvo = alvo.to_lowercase();
    if alvo == plataforma::TESTE {
        // O teste não captura nada, então roda até sem sessão gráfica.
        return Ok(plataforma::Janela::de_teste());
    }
    if alvo == plataforma::CAMERA_DE_TESTE {
        return Ok(plataforma::Janela { id: alvo, app: "Câmera".into(), ..Default::default() });
    }
    // Sem sessão gráfica não há janelas, mas a câmera continua valendo.
    let cameras = plataforma::cameras();
    if let Some(c) = cameras.iter().find(|c| c.id.to_lowercase() == alvo || c.titulo.to_lowercase().contains(&alvo) || alvo == "câmera" || alvo == "camera") {
        return Ok(c.clone());
    }
    plataforma::listar()?
        .into_iter()
        .find(|j| j.id.to_lowercase() == alvo || j.app.to_lowercase().contains(&alvo) || j.titulo.to_lowercase().contains(&alvo))
        .ok_or_else(|| anyhow!("nenhuma janela com \"{alvo}\""))
}

fn contar_riscos(l: &riscos::Lousa) {
    let v: Vec<String> = l.lock().unwrap().riscos.iter().map(|r| format!("{} pontos {:?} {}", r.pontos().count(), r.cor, r.grossura)).collect();
    println!("rabiscos: [{}]", v.join("; "));
}

/// Muda a mesa de uma transmissão sem interface, uma ordem por linha.
fn obedecer(linha: &str, sala: &Sala, j: &plataforma::Janela) -> Result<()> {
    use mesa::{Escolhas, Modo};
    let (ordem, qual) = linha.trim().split_once(' ').unwrap_or((linha.trim(), ""));
    let m = &sala.mesa;
    let parecido = |nome: &str, id: &str| nome.to_lowercase().contains(&qual.to_lowercase()) || id == qual;
    match ordem {
        "" => {}
        "pausar" | "retomar" => sala.tx.send(Evento::Pausar(ordem == "pausar"))?,
        "microfone" if qual == plataforma::TESTE || qual.is_empty() => m.mudar(|e| (e.mic_ligado, e.mic_mudo, e.microfone) = (true, false, qual.into())),
        "microfone" => {
            let a = plataforma::oferta_de_som(None)?.microfones.into_iter().find(|a| parecido(&a.nome, &a.id)).ok_or_else(|| anyhow!("não há esse microfone"))?;
            m.mudar(|e| (e.mic_ligado, e.mic_mudo, e.microfone) = (true, false, a.id));
        }
        "mudo" => m.mudar(|e| e.mic_mudo = true),
        "programa" => {
            let p = plataforma::oferta_de_som(Some(j))?.programas.into_iter().find(|p| parecido(&p.nome, &p.pid.to_string())).ok_or_else(|| anyhow!("não há esse programa com som"))?;
            m.mudar(|e| {
                e.modo = Modo::Programas;
                e.programas.push(p);
            });
        }
        "aparelho" => {
            let id = match qual {
                "" => String::new(),
                _ => plataforma::oferta_de_som(None)?.saidas.into_iter().find(|a| parecido(&a.nome, &a.id)).ok_or_else(|| anyhow!("não há esse aparelho"))?.id,
            };
            m.mudar(|e| (e.modo, e.saida) = (Modo::Aparelho, id));
        }
        "normal" => m.mudar(|e| *e = Escolhas::default()),
        "camera" => {
            m.canto.ligar(&achar(if qual.is_empty() { "camera" } else { qual })?);
            if !plataforma::CANTO_NA_HORA {
                sala.tx.send(Evento::Refazer)?;
            }
        }
        "clipe" => sala.tx.send(Evento::Clipe(Some(qual.into())))?,
        "refazer" => sala.tx.send(Evento::Refazer)?,
        "leve" => sala.tx.send(Evento::OferecerLeve(qual != "nao"))?,
        "rabiscos" => sala.tx.send(Evento::Rabiscos(qual.parse().ok()))?,
        // Quem assiste: `quem-ve <todos | perguntar | amigos>`, `deixar`, `recusar`.
        "quem-ve" => sala.tx.send(Evento::Pessoas(vec![], serde_json::from_value(qual.into())?))?,
        "deixar" | "recusar" => {
            let quem: Vec<String> = sala.painel.lock().unwrap().pedidos.iter().map(|p| p.id.clone()).collect();
            quem.into_iter().try_for_each(|p| sala.tx.send(Evento::Decidir(p, ordem == "deixar")))?;
        }
        "fechar" => sala.tx.send(Evento::Regras(pessoas::Regras { v: 1, fechada: true, dentro: vec![] }))?,
        "tirar" => {
            let quem = sala.painel.lock().unwrap().pessoas.iter().find(|p| p.nome == qual).map(|p| p.id.clone());
            sala.tx.send(Evento::Expulsar(quem.ok_or_else(|| anyhow!("não está na sala"))?))?;
        }
        "limpar" => sala.tx.send(Evento::LimparRabiscos)?,
        "sem-camera" => m.canto.desligar(),
        _ => return Err(anyhow!("não conheço \"{ordem}\"")),
    }
    Ok(())
}

fn executar() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(target_os = "linux")]
    if std::env::var_os("GST_GL_PLATFORM").is_none() {
        // DMABuf só é importado por EGL, e não precisamos de janela para isso.
        // Seguro: nenhuma outra thread existe ainda.
        unsafe {
            std::env::set_var("GST_GL_PLATFORM", "egl");
            std::env::set_var("GST_GL_WINDOW", "surfaceless");
        }
    }
    #[cfg(windows)]
    usar_plugins_do_pacote();
    gst::init()?;

    match args.first().map(String::as_str) {
        // Só números: serve para conferir a captura sem expor o que está na tela.
        Some("--miniaturas") => {
            let lista = plataforma::listar()?;
            let antes = std::time::Instant::now();
            plataforma::miniaturas(&lista, 480, |j, m| {
                match m {
                    Some(m) => {
                        let mut soma = [0u64; 3];
                        m.rgb.chunks_exact(3).for_each(|p| soma.iter_mut().zip(p).for_each(|(s, v)| *s += *v as u64));
                        println!("{}\t{}x{}\tmédia {:?}\t{} ms", j.app, m.largura, m.altura, soma.map(|s| s / (m.largura * m.altura) as u64), antes.elapsed().as_millis());
                    }
                    None => println!("{}\tsem imagem", j.app),
                }
                true
            })
        }
        Some("--listar") => {
            for j in plataforma::cameras().into_iter().chain(plataforma::listar()?) {
                println!("{}\tpid {}\t{}\t{}", j.id, j.pid, j.app, j.titulo);
            }
            Ok(())
        }
        // O que há para pôr no som agora.
        Some("--fontes") => {
            let o = plataforma::oferta_de_som(None)?;
            o.programas.iter().for_each(|p| println!("programa\t{}\t{}", p.pid, p.nome));
            o.saidas.iter().for_each(|a| println!("aparelho\t{}\t{}", a.id, a.nome));
            o.microfones.iter().for_each(|a| println!("microfone\t{}\t{}", a.id, a.nome));
            Ok(())
        }
        // Sem interface: transmite a janela cujo app, título ou id contém o texto.
        // A entrada aceita as ordens de `obedecer`.
        Some("--transmitir") => {
            let alvo = args.get(1).ok_or_else(|| anyhow!("uso: --transmitir <app ou título>"))?;
            let mut cfg = Config::carregar()?;
            let porta = servir_pagina(None)?;
            let j = achar(alvo)?;
            // Pela variável, a senha não aparece na lista de processos.
            if let Ok(senha) = std::env::var("CYBERSTAND_SENHA") {
                let segredo = cfg.segredo.clone();
                cfg.salas.retain(|s| s.segredo != segredo);
                cfg.salas.push(config::Guardada { segredo, senha: senha.trim().into(), minha: true, ..Default::default() });
            }
            println!("{}", cfg.link(porta));
            let q = Qualidade { altura_max: cfg.altura_max, fps: cfg.fps, kbps: cfg.kbps };
            let onde = cfg.destino(&cfg.segredo, None)?;
            let sala = Sala::abrir(cfg, Some(onde), std::sync::Arc::new(|| {}), std::sync::Arc::new(|_| {}))?;
            sala.tx.send(Evento::Transmitir(j.clone(), q))?;
            let (ordens, linhas) = channel();
            let mut clipe = None;
            std::thread::spawn(move || std::io::stdin().lines().map_while(Result::ok).try_for_each(|l| ordens.send(l)));
            loop {
                std::thread::sleep(std::time::Duration::from_secs(1));
                for l in linhas.try_iter() {
                    match obedecer(&l, &sala, &j) {
                        Ok(()) => println!("ordem: {l}"),
                        Err(e) => println!("ordem recusada: {l}: {e:#}"),
                    }
                }
                let p = sala.painel.lock().unwrap().clone();
                if let Some(c) = p.clipe.as_ref().filter(|c| clipe != Some(c.quando)) {
                    clipe = Some(c.quando);
                    println!("clipe: {:?}", c.salvo);
                }
                if !p.avatares.is_empty() {
                    println!("avatares: {:?}", p.avatares.values().collect::<Vec<_>>());
                }
                contar_riscos(&p.riscos);
                println!("pedidos: {:?}", p.pedidos.iter().map(|p| (&p.nome, p.entrar)).collect::<Vec<_>>());
                println!("{:.0} fps, {} kbps, sinal {}, áudio {}, {:?}", p.fps, p.kbps, p.sinal_ok, p.com_audio, p.pessoas);
                if let Some(a) = p.aviso {
                    return Err(anyhow!(a));
                }
            }
        }
        // Sem interface: entra na sala do link, assiste a tudo e mostra números.
        // Com um segundo argumento, transmite aquilo na mesma sala.
        Some("--assistir") => {
            let link = args.get(1).ok_or_else(|| anyhow!("uso: --assistir <link> [app ou título]"))?.clone();
            let cfg = Config::carregar()?;
            let q = Qualidade { altura_max: cfg.altura_max, fps: cfg.fps, kbps: cfg.kbps };
            let onde = cfg.destino(&link, std::env::var("CYBERSTAND_SENHA").ok().as_deref())?;
            let sala = Sala::abrir(cfg, Some(onde), std::sync::Arc::new(|| {}), std::sync::Arc::new(|_| {}))?;
            if let Some(alvo) = args.get(2) {
                sala.tx.send(Evento::Transmitir(achar(alvo)?, q))?;
            }
            latencia::CONFERIR.store(true, std::sync::atomic::Ordering::Relaxed);
            let mut antes = std::collections::HashMap::new();
            // `clipe <arquivo>` salva o que se está vendo; `riscar` desenha nele;
            // `leve` e `cheia` escolhem a qualidade.
            let (tx, painel) = (sala.tx.clone(), sala.painel.clone());
            std::thread::spawn(move || {
                std::io::stdin().lines().map_while(Result::ok).try_for_each(|l| match l.strip_prefix("clipe ") {
                    Some(p) => tx.send(Evento::Clipe(Some(p.into()))),
                    None if l == "leve" || l == "cheia" => {
                        let quem: Vec<String> = painel.lock().unwrap().transmissoes.iter().map(|t| t.id.clone()).collect();
                        quem.into_iter().try_for_each(|t| tx.send(Evento::PedirLeve(t, l == "leve")))
                    }
                    None if l == "riscar" => {
                        let quem: Vec<String> = painel.lock().unwrap().transmissoes.iter().filter(|t| t.rabiscavel).map(|t| t.id.clone()).collect();
                        quem.into_iter().try_for_each(|t| tx.send(Evento::Pedir(t, riscos::mensagem(1, 0, [0, 255, 0], 90, &[[2000, 2000], [3000, 2500], [4000, 2000]]))))
                    }
                    None => Ok(()),
                })
            });
            loop {
                std::thread::sleep(std::time::Duration::from_secs(1));
                let p = sala.painel.lock().unwrap().clone();
                if let Some(a) = p.aviso {
                    return Err(anyhow!(a));
                }
                for t in &p.transmissoes {
                    contar_riscos(&t.riscos);
                    if !t.vendo {
                        sala.tx.send(Evento::Assistir(t.id.clone(), true))?;
                    }
                    let n = t.imagem.as_ref().map_or(0, |i| i.numero.load(std::sync::atomic::Ordering::Relaxed));
                    let quadros = n.saturating_sub(antes.insert(t.id.clone(), n).unwrap_or(0));
                    let caps = t.imagem.as_ref().and_then(|i| i.quadro.lock().unwrap().as_ref().and_then(|q| q.caps_owned()));
                    let tamanho = caps.and_then(|c| gst_video::VideoInfo::from_caps(&c).ok()).map(|i| format!("{}×{}", i.width(), i.height()));
                    println!("{} ({}): {quadros} fps, {}, ligada {}, {:?}", t.quem, t.app, tamanho.unwrap_or_default(), t.ligada, t.problema.as_deref().or(t.esperando.then_some("esperando")));
                    if let Some(l) = t.medidor.as_ref().and_then(|m| m.ler()) {
                        let real = t.medidor.as_ref().and_then(|m| m.real()).map_or("?".into(), |r| format!("{r:.0}"));
                        println!("{}: latência {:.0} ms, real {real} ms, {l:.1?}", t.quem, l.total());
                    }
                }
                if let Some(c) = &p.clipe {
                    println!("clipe: {:?}", c.salvo);
                }
                if p.sala.as_ref().is_some_and(|o| o.do_lado_de_fora) {
                    println!("esperando aprovação");
                }
                if let Some(o) = p.sala.as_ref().filter(|o| o.senha_errada || !o.nome.is_empty()) {
                    println!("sala: {:?}, senha errada {}", o.nome, o.senha_errada);
                }
                if !p.avatares.is_empty() {
                    println!("avatares: {:?}", p.avatares.values().collect::<Vec<_>>());
                }
                println!("na sala: {:?}", p.pessoas.iter().map(|p| (&p.nome, p.assistindo)).collect::<Vec<_>>());
            }
        }
        Some("--atalho") => {
            let a = args.get(1).and_then(|a| atalhos::Acao::da_palavra(a)).ok_or_else(|| anyhow!("uso: --atalho <transmitir | pausar | microfone | clipe>"))?;
            if convite::pedir(a) { Ok(()) } else { Err(anyhow!("o cyberspace. não está aberto")) }
        }
        Some("--atualizar") => atualizar::agora(),
        Some("--versao") => {
            println!("{}", atualizar::VERSAO);
            Ok(())
        }
        // Abre já dentro da sala do link.
        Some(link) if convite::e_convite(&Config::carregar()?, link) => abrir_janela(args.first().cloned()),
        Some(a) if a.starts_with("cyberstand:") || a.starts_with("cyberspace:") => Err(anyhow!("este link não é de uma sala do cyberspace.")),
        Some(a) => Err(anyhow!("opção desconhecida: {a} (use --listar ou --transmitir)")),
        None => abrir_janela(None),
    }
}

#[cfg(test)]
mod testes {
    /// Com o hash errado, o navegador não roda nada e a página fica parada.
    #[test]
    fn pagina_so_roda_o_proprio_script() {
        use base64::Engine;
        let p = include_str!("../web/index.html").replace("\r\n", "\n");
        let script = p.split_once("<script>").unwrap().1.split_once("</script>").unwrap().0;
        let hash = |t: &[u8]| base64::engine::general_purpose::STANDARD.encode(<sha2::Sha256 as sha2::Digest>::digest(t));
        let (h, ler, gerar) = (hash(script.as_bytes()), hash(include_bytes!("../web/qr/jsQR.js")), hash(include_bytes!("../web/qr/qrcode.js")));
        assert!(p.contains(&format!("script-src 'sha256-{h}' 'sha256-{ler}' 'sha256-{gerar}';")), "em web/index.html, use script-src 'sha256-{h}'");
        assert!(p.contains(&format!("'qr/jsQR.js', 'sha256-{ler}'")) && p.contains(&format!("'qr/qrcode.js', 'sha256-{gerar}'")));
        assert_eq!(p.matches("<script").count(), 1);
    }

    /// Uma versão que ainda não saiu mandaria baixar a mesma de novo, para sempre.
    #[test]
    fn pagina_nao_anuncia_um_app_que_nao_existe() {
        let v = |t: &str| t.split('.').map(|n| n.parse::<u32>().unwrap()).collect::<Vec<_>>();
        let atual = include_str!("../web/index.html").split_once("const APK_ATUAL = '").unwrap().1.split_once('\'').unwrap().0;
        assert!(v(atual) <= v(env!("CARGO_PKG_VERSION")), "{atual} é mais nova que esta versão");
    }
}
