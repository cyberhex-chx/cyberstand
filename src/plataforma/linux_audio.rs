//! Som no Linux: um nó de captura nosso no PipeWire para cada fonte. O de um app
//! (ou do computador inteiro, menos o Discord) é ligado às saídas de som dos
//! processos dele; as ligações são extras, então o jogador continua ouvindo
//! normalmente, e sons criados no meio da partida entram sozinhos. O de um
//! aparelho escolhido também; o do aparelho padrão, quem liga é o sistema.

use super::{e_discord, Janela};
use crate::mesa::{Aparelho, Canal, Fonte, Oferta, Programa};
use anyhow::Result;
use pipewire as pw;
use pw::{properties::properties, spa, types::ObjectType};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

struct Porta {
    no: u32,
    canal: String,
    entrada: bool,
    /// Repete o que uma saída está tocando.
    monitor: bool,
}

/// Quais programas entram no som da transmissão.
#[derive(Clone, PartialEq)]
enum Filtro {
    /// Só os descendentes deste processo.
    App(u32),
    /// O computador inteiro, exceto o Discord e as transmissões que assistimos
    /// aqui, que voltariam como eco para a sala.
    MenosDiscord,
    /// Um programa escolhido na lista, sem o que ele tiver aberto.
    Programa(u32),
    /// Tudo que sai pelo aparelho; vazio é o padrão.
    Saida(String),
    Microfone(String),
}

#[derive(Default)]
struct Saida {
    cliente: Option<u32>,
    pid: Option<u32>,
    /// Nomes que o programa deu a si mesmo no PipeWire.
    nomes: String,
    apelido: String,
    /// Filtros e loopbacks repetem o som de outros programas; na captura do
    /// computador inteiro ele sairia dobrado, e com o Discord dentro.
    derivada: bool,
    /// O PipeWire já mandou os detalhes; antes disso não se sabe se é derivada.
    conhecida: bool,
}

fn nomes(p: &spa::utils::dict::DictRef) -> String {
    ["application.name", "application.process.binary", "node.name"].iter().filter_map(|k| p.get(k)).collect::<Vec<_>>().join(" ")
}

fn processo_e_discord(pid: u32) -> bool {
    let cmd = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
    let exe = std::fs::read_link(format!("/proc/{pid}/exe")).unwrap_or_default();
    e_discord(&String::from_utf8_lossy(&cmd)) || e_discord(&exe.to_string_lossy())
}

#[derive(Default)]
struct Grafo {
    pid_do_cliente: HashMap<u32, u32>,
    saidas: HashMap<u32, Saida>,
    portas: HashMap<u32, Porta>,
    ligacoes: HashMap<(u32, u32), pw::link::Link>,
    /// Aparelhos, e se tocam (ou gravam) som.
    aparelhos: HashMap<u32, (bool, bool, Aparelho)>,
    /// Proxies e listeners precisam viver enquanto o objeto existir.
    vivos: HashMap<u32, Box<dyn std::any::Any>>,
}

fn pai_e_nome(pid: u32) -> Option<(u32, String)> {
    let s = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let (a, b) = (s.find('(')?, s.rfind(')')?);
    let pai = s[b + 1..].split_whitespace().nth(1)?.parse().ok()?;
    Some((pai, s[a + 1..b].to_string()))
}

/// Jogos da Steam ficam sob um `reaper`; o som pode sair de um processo irmão
/// do dono da janela, então a raiz é o `reaper` mais próximo.
fn raiz_do_app(pid: u32) -> u32 {
    let mut p = pid;
    while let Some((pai, nome)) = pai_e_nome(p) {
        if nome == "reaper" {
            return p;
        }
        if pai <= 1 {
            break;
        }
        p = pai;
    }
    pid
}

fn descende_de(mut pid: u32, raiz: u32) -> bool {
    for _ in 0..64 {
        if pid == raiz {
            return true;
        }
        match pai_e_nome(pid) {
            Some((pai, _)) if pai > 1 => pid = pai,
            _ => return false,
        }
    }
    false
}

/// Em quais lados do estéreo o canal entra: (esquerdo, direito).
fn lados(canal: &str) -> (bool, bool) {
    match canal {
        "FL" | "RL" | "SL" | "FLC" => (true, false),
        "FR" | "RR" | "SR" | "FRC" => (false, true),
        "LFE" => (false, false),
        _ => (true, true),
    }
}

/// O processo que representa um programa: o `reaper` nos jogos da Steam; nos
/// demais, o primeiro da família com o mesmo executável.
fn raiz_do_programa(pid: u32) -> u32 {
    let r = raiz_do_app(pid);
    if r != pid || pai_e_nome(pid).is_some_and(|(_, n)| n == "reaper") {
        return r;
    }
    let exe = |p: u32| std::fs::read_link(format!("/proc/{p}/exe")).ok();
    let (mut atual, nosso) = (pid, exe(pid));
    while let Some((pai, _)) = pai_e_nome(atual).filter(|(pai, _)| *pai > 1 && nosso.is_some() && exe(*pai) == nosso) {
        atual = pai;
    }
    atual
}

fn nome_do_programa(raiz: u32, no_pipewire: &str) -> String {
    if processo_e_discord(raiz) {
        return "Discord".into();
    }
    let linha = std::fs::read(format!("/proc/{raiz}/cmdline")).unwrap_or_default();
    let linha = String::from_utf8_lossy(&linha);
    if let Some(n) = linha.split('\0').find_map(|a| a.strip_prefix("AppId=")) {
        return super::nomes::do_app_id(&format!("steam_app_{n}"));
    }
    let exe = std::fs::read_link(format!("/proc/{raiz}/exe")).unwrap_or_default();
    let arquivo = exe.file_name().unwrap_or_default().to_string_lossy();
    let arquivo = arquivo.trim_end_matches(" (deleted)").trim_end_matches("-bin");
    // Estes só hospedam o programa de verdade.
    let hospeda = ["python", "electron", "wine", "java", "node", "bwrap", "perl"].iter().any(|h| arquivo.starts_with(h));
    let nome = if (hospeda && !no_pipewire.trim().is_empty()) || arquivo.is_empty() { no_pipewire } else { arquivo };
    let mut letras = nome.trim().chars();
    letras.next().map(|c| c.to_uppercase().chain(letras).collect()).unwrap_or_else(|| "Programa sem nome".into())
}

/// Leva o som de uma fonte à mesa até ela dispensar o canal.
pub fn captar(f: &Fonte, j: &Janela, canal: Arc<Canal>) -> Result<()> {
    let filtro = match f {
        Fonte::Escolhida if j.tela().is_some() => Filtro::MenosDiscord,
        Fonte::Escolhida => Filtro::App(raiz_do_app(j.pid)),
        Fonte::Programa(pid) => Filtro::Programa(*pid),
        Fonte::Aparelho(id) => Filtro::Saida(id.clone()),
        Fonte::Microfone(id) => Filtro::Microfone(id.clone()),
    };
    let mut falhas = 0;
    while !canal.parou() {
        match rodar(&filtro, canal.clone()) {
            Ok(Fim::Dispensado) => break,
            Ok(Fim::Travou { tocou }) => {
                falhas = if tocou { 1 } else { falhas + 1 };
                // Uma vez acontece e se resolve religando; insistindo, é do aparelho.
                if falhas >= 3 {
                    canal.problema(Some("o aparelho não está mandando som".into()));
                }
            }
            Err(e) => {
                canal.problema(Some(format!("{e:#}")));
                std::thread::sleep(Duration::from_secs(2));
            }
        }
    }
    Ok(())
}

/// Por que uma captura terminou.
enum Fim {
    Dispensado,
    /// Ligada a um aparelho, mas sem receber nada. Acontece no PipeWire 1.0.
    Travou { tocou: bool },
}

/// Quanto um aparelho ligado pode ficar sem mandar nem silêncio.
const SEM_NADA: u32 = 6;

/// Aparelhos e programas com som aberto agora. `j` já entra por conta própria.
pub fn oferta_de_som(j: Option<&Janela>) -> Result<Oferta> {
    pw::init();
    let laco = pw::main_loop::MainLoopRc::new(None)?;
    let contexto = pw::context::ContextRc::new(&laco, None)?;
    let core = contexto.connect_rc(None)?;
    let registro = core.get_registry_rc()?;
    let grafo = Rc::new(RefCell::new(Grafo::default()));
    let _ouvinte = observar(&registro, &grafo);
    // A primeira volta traz a lista; a segunda, os detalhes de cada item.
    for _ in 0..2 {
        let pedido = core.sync(0)?;
        let l = laco.clone();
        let _fim = core.add_listener_local().done(move |id, n| if id == pw::core::PW_ID_CORE && n == pedido { l.quit() }).register();
        let l = laco.clone();
        let limite = laco.loop_().add_timer(move |_| l.quit());
        let _ = limite.update_timer(Some(Duration::from_secs(2)), None);
        laco.run();
    }
    let g = grafo.borrow();
    let nossa = j.filter(|j| j.pid != 0).map(|j| raiz_do_app(j.pid));
    let mut programas: Vec<Programa> = vec![];
    for s in g.saidas.values().filter(|s| s.conhecida && !s.derivada) {
        let Some(pid) = s.pid.or_else(|| s.cliente.and_then(|c| g.pid_do_cliente.get(&c).copied())) else { continue };
        let raiz = raiz_do_programa(pid);
        if pid != std::process::id() && nossa.is_none_or(|n| !descende_de(pid, n)) && !programas.iter().any(|p| p.pid == raiz) {
            programas.push(Programa { pid: raiz, nome: nome_do_programa(raiz, &s.apelido) });
        }
    }
    programas.sort_by_key(|p| (p.nome.to_lowercase(), p.pid));
    let aparelhos = |toca: bool| {
        let mut v: Vec<Aparelho> = g.aparelhos.values().filter(|a| if toca { a.0 } else { a.1 }).map(|a| a.2.clone()).collect();
        v.sort_by_key(|a| (a.nome.to_lowercase(), a.id.clone()));
        v
    };
    Ok(Oferta { programas, saidas: aparelhos(true), microfones: aparelhos(false) })
}

fn ligar(core: &pw::core::CoreRc, g: &mut Grafo, meu: u32, filtro: &Filtro, cache: &mut HashMap<u32, bool>) {
    let mut desejadas = HashSet::new();
    let mut querer = |no: u32, monitor: bool| {
        for (ps, s) in g.portas.iter().filter(|(_, p)| p.no == no && !p.entrada && p.monitor == monitor) {
            let (esq, dir) = lados(&s.canal);
            for (pe, _) in g.portas.iter().filter(|(_, p)| p.no == meu && p.entrada && ((p.canal == "FL" && esq) || (p.canal == "FR" && dir))) {
                desejadas.insert((no, *ps, *pe));
            }
        }
    };
    // O aparelho escolhido se liga aqui, e não pelo sistema: versões antigas do
    // WirePlumber, se ele some, põem outro no lugar, até outro microfone.
    for (no, (toca, grava, a)) in &g.aparelhos {
        match filtro {
            Filtro::Saida(id) if *toca && *id == a.id => querer(*no, true),
            Filtro::Microfone(id) if *grava && *id == a.id => querer(*no, false),
            _ => {}
        }
    }
    for (no, saida) in &g.saidas {
        let pid = saida.pid.or_else(|| saida.cliente.and_then(|c| g.pid_do_cliente.get(&c).copied()));
        // Sem PID ainda não dá para saber de quem é o som; a próxima volta decide.
        let Some(pid) = pid else { continue };
        let entra = match filtro {
            Filtro::App(raiz) => *cache.entry(pid).or_insert_with(|| descende_de(pid, *raiz)),
            Filtro::Programa(raiz) => saida.conhecida && !saida.derivada && *cache.entry(pid).or_insert_with(|| raiz_do_programa(pid) == *raiz),
            Filtro::Saida(_) | Filtro::Microfone(_) => false,
            Filtro::MenosDiscord => {
                saida.conhecida && !saida.derivada && !e_discord(&saida.nomes) && pid != std::process::id() && !*cache.entry(pid).or_insert_with(|| processo_e_discord(pid))
            }
        };
        if entra {
            querer(*no, false);
        }
    }
    let chaves: HashSet<_> = desejadas.iter().map(|(_, s, e)| (*s, *e)).collect();
    g.ligacoes.retain(|k, _| chaves.contains(k));
    for (no, s, e) in desejadas {
        if g.ligacoes.contains_key(&(s, e)) {
            continue;
        }
        let r = core.create_object::<pw::link::Link>(
            "link-factory",
            &properties! {
                "link.output.node" => no.to_string(),
                "link.output.port" => s.to_string(),
                "link.input.node" => meu.to_string(),
                "link.input.port" => e.to_string(),
            },
        );
        if let Ok(l) = r {
            g.ligacoes.insert((s, e), l);
        }
    }
}

/// Mantém o grafo em dia com o que existe no PipeWire.
fn observar(registro: &pw::registry::RegistryRc, grafo: &Rc<RefCell<Grafo>>) -> pw::registry::Listener {
    let (g1, g2, reg) = (grafo.clone(), grafo.clone(), registro.downgrade());
    registro
        .add_listener_local()
        .global(move |o| {
            let Some(p) = o.props else { return };
            match o.type_ {
                // O PID só vem no "info" do cliente e do nó, não no registro.
                ObjectType::Client => {
                    let Some(c) = reg.upgrade().and_then(|r| r.bind::<pw::client::Client, _>(o).ok()) else { return };
                    let (g, id) = (g1.clone(), o.id);
                    let l = c
                        .add_listener_local()
                        .info(move |i| {
                            let Some(p) = i.props() else { return };
                            let pid = p.get("application.process.id").or_else(|| p.get("pipewire.sec.pid"));
                            if let Some(pid) = pid.and_then(|v| v.parse().ok()) {
                                g.borrow_mut().pid_do_cliente.insert(id, pid);
                            }
                        })
                        .register();
                    g1.borrow_mut().vivos.insert(o.id, Box::new((l, c)));
                }
                ObjectType::Node if p.get("media.class") == Some("Stream/Output/Audio") => {
                    let cliente = p.get("client.id").and_then(|v| v.parse().ok());
                    g1.borrow_mut().saidas.insert(o.id, Saida { cliente, nomes: nomes(p), ..Default::default() });
                    let Some(n) = reg.upgrade().and_then(|r| r.bind::<pw::node::Node, _>(o).ok()) else { return };
                    let (g, id) = (g1.clone(), o.id);
                    let l = n
                        .add_listener_local()
                        .info(move |i| {
                            let Some(p) = i.props() else { return };
                            let mut g = g.borrow_mut();
                            let Some(s) = g.saidas.get_mut(&id) else { return };
                            s.pid = p.get("application.process.id").and_then(|v| v.parse().ok()).or(s.pid);
                            s.nomes = nomes(p);
                            s.apelido = p.get("application.name").unwrap_or_default().into();
                            s.conhecida = true;
                            s.derivada = p.get("node.link-group").is_some() || s.nomes.to_lowercase().contains("easyeffects");
                        })
                        .register();
                    g1.borrow_mut().vivos.insert(o.id, Box::new((l, n)));
                }
                ObjectType::Node => {
                    let classe = p.get("media.class").unwrap_or_default();
                    let (toca, grava) = (classe == "Audio/Sink" || classe == "Audio/Duplex", classe.starts_with("Audio/Source") || classe == "Audio/Duplex");
                    if let Some(id) = p.get("node.name").filter(|_| toca || grava) {
                        let nome = p.get("node.description").or_else(|| p.get("node.nick")).unwrap_or(id).to_string();
                        g1.borrow_mut().aparelhos.insert(o.id, (toca, grava, Aparelho { id: id.into(), nome }));
                    }
                }
                ObjectType::Port => {
                    let Some(no) = p.get("node.id").and_then(|v| v.parse().ok()) else { return };
                    g1.borrow_mut().portas.insert(
                        o.id,
                        Porta {
                            no,
                            canal: p.get("audio.channel").unwrap_or("MONO").to_string(),
                            entrada: p.get("port.direction") == Some("in"),
                            monitor: p.get("port.monitor") == Some("true"),
                        },
                    );
                }
                _ => {}
            }
        })
        .global_remove(move |id| {
            let removido = {
                let mut g = g2.borrow_mut();
                g.pid_do_cliente.remove(&id);
                g.saidas.remove(&id);
                g.portas.remove(&id);
                g.aparelhos.remove(&id);
                g.vivos.remove(&id)
            };
            drop(removido);
        })
        .register()
}

fn rodar(filtro: &Filtro, canal: Arc<Canal>) -> Result<Fim> {
    pw::init();
    let laco = pw::main_loop::MainLoopRc::new(None)?;
    let contexto = pw::context::ContextRc::new(&laco, None)?;
    let core = contexto.connect_rc(None)?;
    let registro = core.get_registry_rc()?;
    let grafo = Rc::new(RefCell::new(Grafo::default()));

    // O aparelho padrão é o sistema que conhece, e que troca quando a pessoa troca.
    let padrao = matches!(filtro, Filtro::Saida(id) | Filtro::Microfone(id) if id.is_empty());
    let mut propriedades = properties! {
        *pw::keys::MEDIA_TYPE => "Audio",
        *pw::keys::MEDIA_CATEGORY => "Capture",
        *pw::keys::NODE_NAME => "cyberstand",
        *pw::keys::NODE_LATENCY => "480/48000",
        *pw::keys::NODE_AUTOCONNECT => if padrao { "true" } else { "false" },
    };
    if padrao && matches!(filtro, Filtro::Saida(_)) {
        propriedades.insert("stream.capture.sink", "true");
    }
    let chegou = Arc::new(AtomicBool::new(false));
    let fluxo = pw::stream::StreamRc::new(core.clone(), "cyberstand", propriedades)?;
    let _ouvinte_fluxo = fluxo
        .add_local_listener_with_user_data((canal.clone(), chegou.clone()))
        .process(|f, (canal, chegou)| {
            let Some(mut b) = f.dequeue_buffer() else { return };
            let Some(d) = b.datas_mut().first_mut() else { return };
            let (ini, tam) = (d.chunk().offset() as usize, d.chunk().size() as usize);
            if let Some(bytes) = d.data().and_then(|x| x.get(ini..ini + tam)) {
                canal.empurrar(bytes);
                chegou.store(true, Ordering::Relaxed);
            }
        })
        .register()?;

    let mut info = spa::param::audio::AudioInfoRaw::new();
    info.set_format(spa::param::audio::AudioFormat::F32LE);
    info.set_rate(48000);
    info.set_channels(2);
    let mut pos = [0; spa::param::audio::MAX_CHANNELS];
    pos[0] = spa::sys::SPA_AUDIO_CHANNEL_FL;
    pos[1] = spa::sys::SPA_AUDIO_CHANNEL_FR;
    info.set_position(pos);
    let pod = spa::pod::serialize::PodSerializer::serialize(
        std::io::Cursor::new(Vec::new()),
        &spa::pod::Value::Object(spa::pod::Object {
            type_: spa::utils::SpaTypes::ObjectParamFormat.as_raw(),
            id: spa::param::ParamType::EnumFormat.as_raw(),
            properties: info.into(),
        }),
    )
    .map_err(|e| anyhow::anyhow!("formato de áudio: {e:?}"))?
    .0
    .into_inner();
    fluxo.connect(
        spa::utils::Direction::Input,
        None,
        pw::stream::StreamFlags::MAP_BUFFERS
            | pw::stream::StreamFlags::RT_PROCESS
            | if padrao { pw::stream::StreamFlags::AUTOCONNECT } else { pw::stream::StreamFlags::empty() },
        &mut [spa::pod::Pod::from_bytes(&pod).unwrap()],
    )?;

    let _ouvinte_registro = observar(&registro, &grafo);

    let (l, f, g, filtro) = (laco.clone(), fluxo.clone(), grafo.clone(), filtro.clone());
    let e_aparelho = matches!(filtro, Filtro::Saida(_) | Filtro::Microfone(_));
    let fim = Rc::new(RefCell::new(Fim::Dispensado));
    let (motivo, parada, tocou) = (fim.clone(), Cell::new(0), Cell::new(false));
    let relogio = laco.loop_().add_timer(move |_| {
        if canal.parou() {
            l.quit();
            return;
        }
        let meu = f.node_id();
        if meu != u32::MAX {
            // O cache dura uma volta: PIDs são reciclados pelo sistema.
            ligar(&core, &mut g.borrow_mut(), meu, &filtro, &mut HashMap::new());
        }
        if chegou.swap(false, Ordering::Relaxed) {
            if !tocou.replace(true) {
                canal.problema(None);
            }
            parada.set(0);
        } else if e_aparelho && (padrao || !g.borrow().ligacoes.is_empty()) {
            // Um programa calado não manda nada; um aparelho manda até silêncio.
            parada.set(parada.get() + 1);
            if parada.get() >= SEM_NADA {
                *motivo.borrow_mut() = Fim::Travou { tocou: tocou.get() };
                l.quit();
            }
        }
    });
    let _ = relogio.update_timer(Some(Duration::from_millis(50)), Some(Duration::from_millis(250)));
    laco.run();
    grafo.borrow_mut().ligacoes.clear();
    let _ = fluxo.disconnect();
    let motivo = fim.replace(Fim::Dispensado);
    Ok(motivo)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn processo_descende_do_pai_mas_nao_o_contrario() {
        let mut f = std::process::Command::new("sleep").arg("5").spawn().unwrap();
        assert!(descende_de(f.id(), std::process::id()));
        assert!(!descende_de(std::process::id(), f.id()));
        f.kill().unwrap();
        f.wait().unwrap();
    }

    #[test]
    fn processo_do_discord_pela_linha_de_comando() {
        let mut f = std::process::Command::new("sh").args(["-c", "sleep 5; :", "/usr/lib/vesktop/app.asar"]).spawn().unwrap();
        std::thread::sleep(Duration::from_millis(100));
        assert!(processo_e_discord(f.id()));
        assert!(!processo_e_discord(std::process::id()));
        f.kill().unwrap();
        f.wait().unwrap();
    }

    #[test]
    fn canais_surround_viram_estereo() {
        assert_eq!(lados("RL"), (true, false));
        assert_eq!(lados("FC"), (true, true));
        assert_eq!(lados("LFE"), (false, false));
    }

    /// WAV de trinta segundos com um tom, para os programas de mentira tocarem.
    fn tom(arquivo: &std::path::Path, hertz: f32) {
        let dados: Vec<u8> = (0..1_440_000).flat_map(|i| (((i as f32 / 48_000.0 * hertz * std::f32::consts::TAU).sin() * 3000.0) as i16).to_le_bytes().repeat(2)).collect();
        let mut w = b"RIFF".to_vec();
        w.extend((36 + dados.len() as u32).to_le_bytes());
        w.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
        w.extend(48_000u32.to_le_bytes());
        w.extend(192_000u32.to_le_bytes());
        w.extend(b"\x04\0\x10\0data");
        w.extend((dados.len() as u32).to_le_bytes());
        w.extend(dados);
        std::fs::write(arquivo, w).unwrap();
    }

    /// Num servidor de som só do teste, sem aparelhos de verdade: ninguém ouve
    /// nada, e nada do computador é gravado.
    #[test]
    fn cada_fonte_entrega_so_o_seu_som() {
        let d = std::env::temp_dir().join(format!("cyberstand-som-{}", std::process::id()));
        for p in ["run", "config/pipewire/pipewire.conf.d", "config/wireplumber/wireplumber.conf.d"] {
            std::fs::create_dir_all(d.join(p)).unwrap();
        }
        std::fs::set_permissions(d.join("run"), std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
        let saida = |n: &str| format!("{{ factory = adapter args = {{ factory.name = support.null-audio-sink node.name = {n} node.description = \"Saída {n}\" media.class = Audio/Sink audio.position = [ FL FR ] }} }}");
        std::fs::write(
            d.join("config/pipewire/pipewire.conf.d/t.conf"),
            format!(
                "context.objects = [ {} {} ]\ncontext.modules = [ {{ name = libpipewire-module-loopback args = {{ audio.position = [ FL FR ] \
                 capture.props = {{ media.class = Audio/Sink node.name = garganta }} playback.props = {{ media.class = Audio/Source node.name = voz node.description = \"Voz\" }} }} }} ]",
                saida("a"),
                saida("b")
            ),
        )
        .unwrap();
        // Sem procurar as placas de som, câmeras e fones deste computador.
        std::fs::write(
            d.join("config/wireplumber/wireplumber.conf.d/t.conf"),
            "wireplumber.profiles = { main = { monitor.alsa = disabled, monitor.alsa-midi = disabled, monitor.bluez = disabled, monitor.bluez-midi = disabled, monitor.v4l2 = disabled, monitor.libcamera = disabled } }",
        )
        .unwrap();
        for (n, hz) in [("Jogo", 440.0), ("Musica", 1000.0), ("Discord", 2000.0), ("Fala", 3000.0)] {
            tom(&d.join(format!("{n}.wav")), hz);
            std::fs::copy("/usr/bin/pw-cat", d.join(n)).expect("falta o pw-cat (pipewire-bin)");
        }
        let r = std::process::Command::new("timeout")
            .args(["110", "dbus-run-session", "--", "sh", "-c", "pipewire & a=$!; sleep 0.5; wireplumber & b=$!; sleep 1.5; \"$0\" --ignored --exact plataforma::linux_audio::testes::dentro_do_servidor --nocapture; r=$?; kill $a $b; exit $r"])
            .arg(std::env::current_exe().unwrap())
            .env("SOM_NO_TESTE", &d)
            .env("XDG_RUNTIME_DIR", d.join("run"))
            .env("XDG_CONFIG_HOME", d.join("config"))
            .env("XDG_STATE_HOME", d.join("estado"))
            .env_remove("PIPEWIRE_REMOTE")
            .output()
            .expect("falta o dbus-run-session");
        let texto = format!("{}{}", String::from_utf8_lossy(&r.stdout), String::from_utf8_lossy(&r.stderr));
        let _ = std::fs::remove_dir_all(&d);
        assert!(r.status.success() && texto.contains("1 passed"), "{texto}");
    }

    #[test]
    #[ignore = "chamado por cada_fonte_entrega_so_o_seu_som"]
    fn dentro_do_servidor() {
        use crate::mesa::{Limite, Mesa, Modo};
        let Some(d) = std::env::var_os("SOM_NO_TESTE").map(std::path::PathBuf::from) else { return };
        let mut programas = vec![];
        let mut abrir = |n: &str, onde: &str| {
            let f = std::process::Command::new(d.join(n)).args(["--playback", "--target", onde]).arg(d.join(format!("{n}.wav"))).spawn().unwrap();
            let pid = f.id();
            programas.push(f);
            pid
        };
        let jogo = Janela { id: "1".into(), app: "Jogo".into(), pid: abrir("Jogo", "a"), ..Default::default() };
        abrir("Musica", "a");
        abrir("Discord", "b");
        abrir("Fala", "garganta");
        std::thread::sleep(Duration::from_millis(700));
        let o = oferta_de_som(Some(&jogo)).unwrap();
        println!("{o:?}");
        let nomes: Vec<&str> = o.programas.iter().map(|p| p.nome.as_str()).collect();
        assert_eq!(nomes, ["Discord", "Fala", "Musica"], "o jogo já entra por conta própria");
        let tem = |v: &[Aparelho], id: &str| v.iter().any(|a| a.id == id);
        assert_eq!(o.saidas.len(), 3, "nenhum aparelho de verdade pode estar aqui");
        assert!(tem(&o.saidas, "a") && tem(&o.saidas, "b") && tem(&o.microfones, "voz") && !tem(&o.microfones, "a"));

        let mesa = Mesa::default();
        // Quais dos quatro tons se ouvem: jogo, música, Discord e voz.
        let ouve = || {
            std::thread::sleep(Duration::from_millis(600));
            let mut l = Limite::default();
            let mut som = vec![];
            let inicio = std::time::Instant::now();
            for n in 0..50 {
                std::thread::sleep((inicio + Duration::from_millis(10 * n)).saturating_duration_since(std::time::Instant::now()));
                let b = mesa.bloco(&mut l).unwrap_or(vec![0; crate::mesa::BLOCO * 8]);
                som.extend(b.chunks_exact(8).map(|a| f32::from_le_bytes([a[0], a[1], a[2], a[3]])));
            }
            let som = &som[som.len() / 2..];
            let ouvidos = [440.0, 1000.0, 2000.0, 3000.0].map(|hz: f32| {
                let (s, c) = som.iter().enumerate().fold((0.0, 0.0), |(s, c), (i, v)| {
                    let f = i as f32 / 48_000.0 * hz * std::f32::consts::TAU;
                    (s + v * f.sin(), c + v * f.cos())
                });
                2.0 * (s * s + c * c).sqrt() / som.len() as f32 > 0.01
            });
            println!("{ouvidos:?}");
            // Só aparece se o teste falhar.
            for c in ["pw-link -l", "pw-top -b -n 2"].iter().filter(|_| ouvidos == [false; 4]) {
                let r = std::process::Command::new("timeout").arg("3").args(c.split(' ')).output();
                println!("{c}: {}", r.map(|r| String::from_utf8_lossy(&r.stdout).into_owned()).unwrap_or_default());
            }
            ouvidos
        };
        let certo = |quais: [bool; 4], oque: &str| {
            let t = std::time::Instant::now();
            while ouve() != quais {
                assert!(t.elapsed() < Duration::from_secs(8), "{oque}: não chegou a {quais:?}");
            }
            assert_eq!(ouve(), quais, "{oque}: mudou depois");
        };
        mesa.no_ar(&jogo);
        certo([true, false, false, false], "só o jogo");
        mesa.mudar(|e| (e.modo, e.programas) = (Modo::Programas, o.programas.iter().filter(|p| p.nome == "Musica").cloned().collect()));
        certo([true, true, false, false], "jogo e música");
        mesa.mudar(|e| (e.mic_ligado, e.microfone) = (true, "voz".into()));
        certo([true, true, false, true], "com o microfone");
        mesa.mudar(|e| (e.modo, e.saida, e.mic_ligado) = (Modo::Aparelho, "b".into(), false));
        certo([false, false, true, false], "um aparelho inteiro");
        mesa.mudar(|e| (e.saida, e.mic_ligado, e.microfone) = (String::new(), true, String::new()));
        let t = std::time::Instant::now();
        let padrao = loop {
            let o = ouve();
            if o[3] && (o[0] || o[2]) || t.elapsed() > Duration::from_secs(8) {
                break o;
            }
        };
        assert!((padrao[0] || padrao[2]) && padrao[3], "a saída e o microfone padrão do sistema: {padrao:?}");
        mesa.mudar(|e| (e.saida, e.mic_ligado, e.microfone) = ("nao-existe".into(), true, "sumiu".into()));
        certo([false; 4], "aparelho que sumiu não pode virar outro");
        mesa.mudar(|e| *e = Default::default());
        mesa.no_ar(&Janela::de_tela("1", "Tela".into(), 1, 1));
        certo([true, true, false, true], "a tela, menos o Discord");
        for mut p in programas {
            let _ = p.kill();
            let _ = p.wait();
        }
    }
}
