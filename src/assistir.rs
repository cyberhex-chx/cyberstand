//! Recebe a transmissão de outra pessoa da sala: conexão WebRTC, decodificação
//! na placa de vídeo e som com volume próprio. Cada transmissão tem o próprio
//! pipeline, então uma ruim não trava as outras.

use crate::{
    clipe::Gravador,
    latencia::Medidor,
    registro::{curto, rota},
    sala::Evento,
};
use anyhow::{anyhow, Result};
use gst::prelude::*;
use gst_webrtc::*;
use serde_json::json;
use std::time::Instant;
use std::sync::{
    atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    mpsc::Sender,
    Arc, Mutex,
};

/// O último quadro decodificado, em NV12, à espera de ser desenhado.
#[derive(Default)]
pub struct Imagem {
    pub quadro: Mutex<Option<gst::Sample>>,
    pub tamanho: Mutex<(u32, u32)>,
    /// Cresce a cada quadro; a tela só reenvia à placa o que mudou.
    pub numero: AtomicU64,
}

impl std::fmt::Debug for Imagem {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Imagem({})", self.numero.load(Ordering::Relaxed))
    }
}

pub struct Recepcao {
    pipeline: gst::Pipeline,
    webrtc: gst::Element,
    pub imagem: Arc<Imagem>,
    /// Os últimos segundos do que chegou.
    pub gravador: Arc<Gravador>,
    pub medidor: Arc<Medidor>,
    ganho: Arc<Mutex<f64>>,
}

/// Do mais leve para o jogo ao que funciona em qualquer PC.
const DECODIFICADORES: &[&str] =
    if cfg!(windows) { &["d3d11h264dec", "nvh264dec", "openh264dec"] } else { &["nvh264dec", "vah264dec", "avdec_h264", "openh264dec"] };

/// Quantos decodificadores do começo da lista já falharam neste computador.
static REPROVADOS: AtomicUsize = AtomicUsize::new(0);

fn decodificador() -> Result<(usize, &'static str)> {
    DECODIFICADORES
        .iter()
        .enumerate()
        .skip(REPROVADOS.load(Ordering::Relaxed))
        .find(|(_, d)| gst::ElementFactory::find(d).is_some())
        .map(|(i, d)| (i, *d))
        .ok_or_else(|| anyhow!("este computador não tem decodificador H.264 para o GStreamer"))
}

/// `CYBERSTAND_SOM` troca a saída de som; os testes usam `fakesink`.
pub fn saida_de_som() -> String {
    std::env::var("CYBERSTAND_SOM").unwrap_or_else(|_| {
        if cfg!(windows) { "wasapi2sink low-latency=true".into() } else { "pulsesink buffer-time=60000 latency-time=10000".into() }
    })
}

impl Recepcao {
    #[allow(clippy::too_many_arguments)]
    pub fn nova(de: &str, sessao: u64, stun: &str, turn: &str, oferta: &str, ganho: f64, tx: Sender<Evento>, avisar: Arc<dyn Fn() + Send + Sync>) -> Result<Arc<Self>> {
        let pipeline = gst::Pipeline::new();
        // Folga para reordenar e pedir de novo o que se perdeu no caminho.
        let webrtc = gst::ElementFactory::make("webrtcbin").property_from_str("bundle-policy", "max-bundle").property("latency", 60u32).build()?;
        if !stun.is_empty() {
            webrtc.set_property("stun-server", format!("stun://{}", crate::endereco::stun(stun)));
        }
        if !turn.is_empty() {
            webrtc.set_property("turn-server", turn);
        }
        pipeline.add(&webrtc)?;
        let imagem = Arc::new(Imagem::default());
        let ganho = Arc::new(Mutex::new(ganho));
        let medidor = Arc::new(Medidor::default());
        let gravador = Arc::new(Gravador::default());

        webrtc.connect("on-new-transceiver", false, |v| {
            let t = v[1].get::<WebRTCRTPTransceiver>().unwrap();
            let tipo = t.property_value("kind");
            let video = gst::glib::EnumValue::from_value(&tipo).is_some_and(|(_, k)| k.nick() == "video");
            t.set_property("do-nack", video);
            None
        });
        let (t, eu) = (tx.clone(), de.to_string());
        webrtc.connect("on-ice-candidate", false, move |v| {
            let (m, c) = (v[1].get::<u32>().unwrap(), v[2].get::<String>().unwrap());
            crate::anotar!("recebendo de {}: rota nossa {}", curto(&eu), rota(&c));
            let _ = t.send(Evento::Pedir(eu.clone(), json!({"t": "ice", "s": sessao, "m": m, "c": c})));
            None
        });
        let (t, eu) = (tx.clone(), de.to_string());
        webrtc.connect_notify(Some("connection-state"), move |w, _| {
            let _ = t.send(Evento::Recebendo(eu.clone(), sessao, w.property("connection-state")));
        });
        let (fraco, img, g) = (pipeline.downgrade(), imagem.clone(), ganho.clone());
        let (t, eu) = (tx.clone(), de.to_string());
        let (md, gv) = (medidor.clone(), gravador.clone());
        webrtc.connect_pad_added(move |w, pad| {
            let Some(p) = fraco.upgrade() else { return };
            if pad.direction() != gst::PadDirection::Src {
                return;
            }
            if let Err(e) = ligar(&p, w, pad, &img, &md, &gv, &g, &avisar) {
                let _ = t.send(Evento::FalhaAoReceber(eu.clone(), sessao, format!("{e:#}")));
            }
        });

        let (fraco, t, eu) = (pipeline.downgrade(), tx.clone(), de.to_string());
        pipeline.bus().unwrap().set_sync_handler(move |_, m| {
            match m.view() {
                gst::MessageView::Latency(_) => {
                    if let Some(p) = fraco.upgrade() {
                        p.call_async(|p| {
                            let _ = p.recalculate_latency();
                        });
                    }
                }
                gst::MessageView::Error(e) => {
                    let origem = m.src().map(|s| s.name().to_string()).unwrap_or_default();
                    crate::anotar!("assistindo: {origem}: {} ({:?})", e.error(), e.debug());
                    reprovar(m);
                    let _ = t.send(Evento::FalhaAoReceber(eu.clone(), sessao, e.error().to_string()));
                }
                _ => {}
            }
            gst::BusSyncReply::Drop
        });
        pipeline.set_state(gst::State::Playing)?;

        let m = gst_sdp::SDPMessage::parse_buffer(oferta.as_bytes())?;
        let o = WebRTCSessionDescription::new(WebRTCSDPType::Offer, m);
        let (w, eu) = (webrtc.clone(), de.to_string());
        let aceita = gst::Promise::with_change_func(move |_| {
            let w2 = w.clone();
            let p = gst::Promise::with_change_func(move |r| {
                let Ok(Some(r)) = r else { return };
                let Ok(a) = r.get::<WebRTCSessionDescription>("answer") else { return };
                w2.emit_by_name::<()>("set-local-description", &[&a, &None::<gst::Promise>]);
                if let Ok(sdp) = a.sdp().as_text() {
                    let _ = tx.send(Evento::Pedir(eu, json!({"t": "resposta", "s": sessao, "sdp": sdp})));
                }
            });
            w.emit_by_name::<()>("create-answer", &[&None::<gst::Structure>, &p]);
        });
        webrtc.emit_by_name::<()>("set-remote-description", &[&o, &aceita]);
        Ok(Arc::new(Self { pipeline, webrtc, imagem, medidor, gravador, ganho }))
    }

    pub fn candidato(&self, m: u32, c: &str) {
        self.webrtc.emit_by_name::<()>("add-ice-candidate", &[&m, &c]);
    }

    /// 1.0 é o volume original; acima disso o limitador segura os picos.
    pub fn volume(&self, v: f64) {
        *self.ganho.lock().unwrap() = v;
        if let Some(e) = self.pipeline.by_name("volume") {
            e.set_property("volume", v);
        }
    }
}

#[allow(clippy::too_many_arguments)]
/// Monta o caminho de uma trilha recebida até a tela ou a caixa de som.
fn ligar(p: &gst::Pipeline, webrtc: &gst::Element, pad: &gst::Pad, imagem: &Arc<Imagem>, medidor: &Arc<Medidor>, gravador: &Arc<Gravador>, ganho: &Mutex<f64>, avisar: &Arc<dyn Fn() + Send + Sync>) -> Result<()> {
    let caps = pad.current_caps().unwrap_or_else(|| pad.query_caps(None));
    let tipo = caps.structure(0).and_then(|s| s.get::<String>("media").ok()).unwrap_or_default();
    let bin = if tipo == "video" {
        if let Some(ssrc) = caps.structure(0).and_then(|s| s.get::<u32>("ssrc").ok()) {
            medidor.observar(webrtc, pad, ssrc);
        }
        caminho_da_tela("rtph264depay request-keyframe=true wait-for-keyframe=true ! ", imagem, Some(medidor.clone()), avisar)?
    } else {
        gst::parse::bin_from_description(
            &format!(
                "rtpopusdepay name=leitor ! opusdec plc=true ! audioconvert ! \
                 capsfilter name=plano caps=audio/x-raw,format=F32LE,rate=48000,layout=interleaved ! audioresample ! volume name=volume volume={} ! \
                 audioconvert ! rglimiter ! audioconvert ! audioresample ! {}",
                *ganho.lock().unwrap(),
                saida_de_som()
            ),
            true,
        )?
    };
    if let Some(e) = bin.by_name("plano") {
        crate::nivelador::instalar(&e.static_pad("src").unwrap());
    }
    guardar(&bin, gravador, tipo == "video");
    p.add(&bin)?;
    bin.sync_state_with_parent()?;
    pad.link(&bin.static_pad("sink").unwrap())?;
    Ok(())
}

/// Copia o que chega, ainda codificado, para quem assiste poder salvar um clipe.
fn guardar(bin: &gst::Bin, gravador: &Arc<Gravador>, video: bool) {
    let (g, pedido) = (gravador.clone(), Mutex::new(None::<Instant>));
    bin.by_name("leitor").unwrap().static_pad("src").unwrap().add_probe(gst::PadProbeType::BUFFER, move |pad, i| {
        let Some(b) = i.buffer().filter(|b| b.pts().is_some()) else { return gst::PadProbeReturn::Ok };
        let s = gst::Sample::builder().buffer(b).caps_if_some(pad.current_caps().as_ref()).build();
        if !video {
            g.audio(&s);
        } else if g.video(&s) {
            // O quadro inteiro que alguém pede chega a todos, então um por vez basta.
            let mut p = pedido.lock().unwrap();
            if p.is_none_or(|p| p.elapsed().as_millis() > 1500) {
                *p = Some(Instant::now());
                pad.send_event(gst_video::UpstreamForceKeyUnitEvent::builder().all_headers(true).build());
            }
        }
        gst::PadProbeReturn::Ok
    });
}

/// Decodifica H.264 e deixa cada quadro pronto para ser desenhado.
fn caminho_da_tela(antes: &str, imagem: &Arc<Imagem>, medidor: Option<Arc<Medidor>>, avisar: &Arc<dyn Fn() + Send + Sync>) -> Result<gst::Bin> {
        let (i, d) = decodificador()?;
        crate::anotar!("decodificando com {d}");
        let bin = gst::parse::bin_from_description(
            &format!(
                "{antes}h264parse name=leitor ! {d} name=dec{i} ! \
                 queue max-size-buffers=2 max-size-time=0 max-size-bytes=0 leaky=downstream ! videoconvert ! \
                 video/x-raw,format=NV12 ! appsink name=tela sync=false max-buffers=1 drop=true"
            ),
            true,
        )?;
        let (imagem, avisar) = (imagem.clone(), avisar.clone());
        let tela = bin.by_name("tela").unwrap().downcast::<gst_app::AppSink>().unwrap();
        tela.set_callbacks(
            gst_app::AppSinkCallbacks::builder()
                .new_sample(move |s| {
                    let s = s.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                    if let Some(i) = s.caps().and_then(|c| gst_video::VideoInfo::from_caps(c).ok()) {
                        *imagem.tamanho.lock().unwrap() = (i.width(), i.height());
                    }
                    if let Some(m) = &medidor {
                        m.quadro_na_mao(&s);
                    }
                    *imagem.quadro.lock().unwrap() = Some(s);
                    imagem.numero.fetch_add(1, Ordering::Relaxed);
                    avisar();
                    Ok(gst::FlowSuccess::Ok)
                })
                .build(),
        );
    Ok(bin)
}

/// A nossa própria transmissão, decodificada do mesmo vídeo que vai para os
/// amigos. Não tem som, que voltaria como eco.
pub struct Espelho {
    pipeline: gst::Pipeline,
    video: gst_app::AppSrc,
    sincronizado: AtomicBool,
    pub imagem: Arc<Imagem>,
}

impl Espelho {
    /// `falhou` recebe `None` quando vale tentar de novo com outro decodificador.
    pub fn novo(avisar: &Arc<dyn Fn() + Send + Sync>, falhou: impl Fn(Option<String>) + Send + Sync + 'static) -> Result<Arc<Self>> {
        let pipeline = gst::Pipeline::new();
        let imagem = Arc::new(Imagem::default());
        let video = gst_app::AppSrc::builder().is_live(true).format(gst::Format::Time).build();
        let bin = caminho_da_tela("", &imagem, None, avisar)?;
        pipeline.add_many([video.upcast_ref::<gst::Element>(), bin.upcast_ref()])?;
        video.link(&bin)?;
        pipeline.bus().unwrap().set_sync_handler(move |_, m| {
            if let gst::MessageView::Error(e) = m.view() {
                crate::anotar!("própria tela: {} ({:?})", e.error(), e.debug());
                falhou((!reprovar(m)).then(|| e.error().to_string()));
            }
            gst::BusSyncReply::Drop
        });
        pipeline.set_state(gst::State::Playing)?;
        Ok(Arc::new(Self { pipeline, video, sincronizado: AtomicBool::new(false), imagem }))
    }

    /// Devolve falso enquanto espera um quadro-chave para começar.
    pub fn enviar(&self, s: &gst::Sample) -> bool {
        // Se a decodificação não acompanha, é melhor pular até o próximo
        // quadro-chave do que acumular atraso e memória.
        if self.video.property::<u64>("current-level-buffers") > 30 {
            self.sincronizado.store(false, Ordering::Relaxed);
        }
        if s.buffer().is_some_and(|b| !b.flags().contains(gst::BufferFlags::DELTA_UNIT)) {
            self.sincronizado.store(true, Ordering::Relaxed);
        }
        let pronto = self.sincronizado.load(Ordering::Relaxed);
        if pronto {
            let _ = self.video.push_sample(s);
        }
        pronto
    }
}

impl Drop for Espelho {
    fn drop(&mut self) {
        // Pode ser solto na thread da captura, que não deve esperar.
        let p = self.pipeline.clone();
        std::thread::spawn(move || {
            let _ = p.set_state(gst::State::Null);
        });
    }
}

/// Se o erro veio de um decodificador, não o usa mais neste computador.
fn reprovar(m: &gst::Message) -> bool {
    let origem = m.src().map(|s| s.name().to_string()).unwrap_or_default();
    let i = origem.strip_prefix("dec").and_then(|i| i.parse::<usize>().ok());
    if let Some(i) = i {
        REPROVADOS.fetch_max(i + 1, Ordering::Relaxed);
    }
    i.is_some()
}

impl Drop for Recepcao {
    fn drop(&mut self) {
        // Encerrar pode esperar threads da rede; nunca dentro de um callback.
        let p = self.pipeline.clone();
        std::thread::spawn(move || {
            let _ = p.set_state(gst::State::Null);
        });
    }
}
