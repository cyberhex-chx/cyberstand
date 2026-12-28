//! Recebe a transmissão de outra pessoa da sala: conexão WebRTC, decodificação
//! na placa de vídeo e som com volume próprio. Cada transmissão tem o próprio
//! pipeline, então uma ruim não trava as outras.

use crate::{
    registro::{curto, rota},
    sala::Evento,
};
use anyhow::{anyhow, Result};
use gst::prelude::*;
use gst_webrtc::*;
use serde_json::json;
use std::sync::{
    atomic::{AtomicU64, AtomicUsize, Ordering},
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
fn saida_de_som() -> String {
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
        webrtc.connect_pad_added(move |_, pad| {
            let Some(p) = fraco.upgrade() else { return };
            if pad.direction() != gst::PadDirection::Src {
                return;
            }
            if let Err(e) = ligar(&p, pad, &img, &g, &avisar) {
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
                    if let Some(i) = origem.strip_prefix("dec").and_then(|i| i.parse::<usize>().ok()) {
                        REPROVADOS.fetch_max(i + 1, Ordering::Relaxed);
                    }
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
        Ok(Arc::new(Self { pipeline, webrtc, imagem, ganho }))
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

/// Monta o caminho de uma trilha recebida até a tela ou a caixa de som.
fn ligar(p: &gst::Pipeline, pad: &gst::Pad, imagem: &Arc<Imagem>, ganho: &Mutex<f64>, avisar: &Arc<dyn Fn() + Send + Sync>) -> Result<()> {
    let caps = pad.current_caps().unwrap_or_else(|| pad.query_caps(None));
    let tipo = caps.structure(0).and_then(|s| s.get::<String>("media").ok()).unwrap_or_default();
    let bin = if tipo == "video" {
        let (i, d) = decodificador()?;
        crate::anotar!("decodificando com {d}");
        let bin = gst::parse::bin_from_description(
            &format!(
                "rtph264depay request-keyframe=true wait-for-keyframe=true ! h264parse ! {d} name=dec{i} ! \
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
                    *imagem.quadro.lock().unwrap() = Some(s);
                    imagem.numero.fetch_add(1, Ordering::Relaxed);
                    avisar();
                    Ok(gst::FlowSuccess::Ok)
                })
                .build(),
        );
        bin
    } else {
        gst::parse::bin_from_description(
            &format!(
                "rtpopusdepay ! opusdec plc=true ! audioconvert ! audioresample ! volume name=volume volume={} ! \
                 audioconvert ! rglimiter ! audioconvert ! audioresample ! {}",
                *ganho.lock().unwrap(),
                saida_de_som()
            ),
            true,
        )?
    };
    p.add(&bin)?;
    bin.sync_state_with_parent()?;
    pad.link(&bin.static_pad("sink").unwrap())?;
    Ok(())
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
