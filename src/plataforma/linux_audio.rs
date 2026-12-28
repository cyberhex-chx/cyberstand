//! Áudio isolado do app (ou do computador inteiro, menos o Discord): um nó de captura nosso no PipeWire, ligado às saídas
//! de som dos processos da janela. As ligações são extras, então o jogador
//! continua ouvindo normalmente. Sons criados no meio da partida entram sozinhos.

use super::{e_discord, Janela, OPUS, SOM};
use anyhow::Result;
use gst::prelude::*;
use pipewire as pw;
use pw::{properties::properties, spa, types::ObjectType};
use std::{
    cell::RefCell,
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
}

/// Quais programas entram no som da transmissão.
#[derive(Clone, Copy)]
enum Filtro {
    /// Só os descendentes deste processo.
    App(u32),
    /// O computador inteiro, exceto o Discord e as transmissões que assistimos
    /// aqui, que voltariam como eco para a sala.
    MenosDiscord,
}

#[derive(Default)]
struct Saida {
    cliente: Option<u32>,
    pid: Option<u32>,
    /// Nomes que o programa deu a si mesmo no PipeWire.
    nomes: String,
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

/// Bin que produz Opus só com o som do app dono da janela.
pub fn montar_audio(j: &Janela, parar: Arc<AtomicBool>, _refazer: impl Fn() + Send + 'static) -> Result<Option<gst::Bin>> {
    let filtro = match j.pid {
        _ if j.tela().is_some() => Filtro::MenosDiscord,
        0 => return Ok(None),
        pid => Filtro::App(raiz_do_app(pid)),
    };
    let bin = gst::parse::bin_from_description(&format!("{SOM} ! {OPUS}"), true)?;
    let fonte = bin.by_name("som").unwrap().downcast::<gst_app::AppSrc>().unwrap();
    std::thread::Builder::new().name("audio".into()).spawn(move || {
        if let Err(e) = rodar(filtro, fonte, parar) {
            crate::anotar!("áudio: {e:#}");
        }
    })?;
    Ok(Some(bin))
}

fn ligar(core: &pw::core::CoreRc, g: &mut Grafo, meu: u32, filtro: Filtro, cache: &mut HashMap<u32, bool>) {
    let mut desejadas = HashSet::new();
    for (no, saida) in &g.saidas {
        let pid = saida.pid.or_else(|| saida.cliente.and_then(|c| g.pid_do_cliente.get(&c).copied()));
        // Sem PID ainda não dá para saber de quem é o som; a próxima volta decide.
        let Some(pid) = pid else { continue };
        let entra = match filtro {
            Filtro::App(raiz) => *cache.entry(pid).or_insert_with(|| descende_de(pid, raiz)),
            Filtro::MenosDiscord => {
                saida.conhecida && !saida.derivada && !e_discord(&saida.nomes) && pid != std::process::id() && !*cache.entry(pid).or_insert_with(|| processo_e_discord(pid))
            }
        };
        if !entra {
            continue;
        }
        for (ps, s) in g.portas.iter().filter(|(_, p)| p.no == *no && !p.entrada) {
            let (esq, dir) = lados(&s.canal);
            for (pe, _) in g.portas.iter().filter(|(_, p)| p.no == meu && p.entrada && ((p.canal == "FL" && esq) || (p.canal == "FR" && dir))) {
                desejadas.insert((*no, *ps, *pe));
            }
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

fn rodar(filtro: Filtro, fonte: gst_app::AppSrc, parar: Arc<AtomicBool>) -> Result<()> {
    pw::init();
    let laco = pw::main_loop::MainLoopRc::new(None)?;
    let contexto = pw::context::ContextRc::new(&laco, None)?;
    let core = contexto.connect_rc(None)?;
    let registro = core.get_registry_rc()?;
    let grafo = Rc::new(RefCell::new(Grafo::default()));

    let fluxo = pw::stream::StreamRc::new(
        core.clone(),
        "cyberstand",
        properties! {
            *pw::keys::MEDIA_TYPE => "Audio",
            *pw::keys::MEDIA_CATEGORY => "Capture",
            *pw::keys::NODE_NAME => "cyberstand",
            *pw::keys::NODE_LATENCY => "480/48000",
            *pw::keys::NODE_AUTOCONNECT => "false",
        },
    )?;
    let _ouvinte_fluxo = fluxo
        .add_local_listener_with_user_data(fonte)
        .process(|f, fonte| {
            let Some(mut b) = f.dequeue_buffer() else { return };
            let Some(d) = b.datas_mut().first_mut() else { return };
            let (ini, tam) = (d.chunk().offset() as usize, d.chunk().size() as usize);
            if let Some(bytes) = d.data().and_then(|x| x.get(ini..ini + tam)) {
                if !bytes.is_empty() {
                    let _ = fonte.push_buffer(gst::Buffer::from_slice(bytes.to_vec()));
                }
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
        pw::stream::StreamFlags::MAP_BUFFERS | pw::stream::StreamFlags::RT_PROCESS,
        &mut [spa::pod::Pod::from_bytes(&pod).unwrap()],
    )?;

    let (g1, g2, reg) = (grafo.clone(), grafo.clone(), registro.downgrade());
    let _ouvinte_registro = registro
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
                            s.conhecida = true;
                            s.derivada = p.get("node.link-group").is_some() || s.nomes.to_lowercase().contains("easyeffects");
                        })
                        .register();
                    g1.borrow_mut().vivos.insert(o.id, Box::new((l, n)));
                }
                ObjectType::Port => {
                    let Some(no) = p.get("node.id").and_then(|v| v.parse().ok()) else { return };
                    if p.get("port.monitor") == Some("true") {
                        return;
                    }
                    g1.borrow_mut().portas.insert(
                        o.id,
                        Porta {
                            no,
                            canal: p.get("audio.channel").unwrap_or("MONO").to_string(),
                            entrada: p.get("port.direction") == Some("in"),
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
                g.vivos.remove(&id)
            };
            drop(removido);
        })
        .register();

    let (l, f, g) = (laco.clone(), fluxo.clone(), grafo.clone());
    let relogio = laco.loop_().add_timer(move |_| {
        if parar.load(Ordering::Relaxed) {
            l.quit();
            return;
        }
        let meu = f.node_id();
        if meu != u32::MAX {
            // O cache dura uma volta: PIDs são reciclados pelo sistema.
            ligar(&core, &mut g.borrow_mut(), meu, filtro, &mut HashMap::new());
        }
    });
    let _ = relogio.update_timer(Some(Duration::from_millis(50)), Some(Duration::from_millis(250)));
    laco.run();
    grafo.borrow_mut().ligacoes.clear();
    let _ = fluxo.disconnect();
    Ok(())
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
}
