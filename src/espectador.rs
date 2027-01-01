//! Conexão WebRTC com um amigo. Cada um tem o próprio pipeline: a queda ou
//! lentidão de um não trava os outros nem a captura. O vídeo já chega
//! codificado; aqui só se empacota e envia.

use crate::{
    leve::Faixa,
    registro::{curto, rota},
    sala::Evento,
};
use anyhow::{anyhow, Result};
use gst::prelude::*;
use gst_webrtc::*;
use serde_json::json;
use std::sync::{
    mpsc::Sender,
    Arc, Mutex,
};

#[derive(Clone, Copy, Default, Debug)]
pub struct Medicao {
    /// Fração de pacotes perdidos relatada pelo navegador (0 a 1).
    pub perda: f64,
    pub rtt_ms: f64,
}

/// Qual codificação este amigo recebe. A troca acontece num quadro-chave da nova;
/// até lá ele segue vendo a outra.
struct Envio {
    alvo: Faixa,
    atual: Option<Faixa>,
    ultimo: Option<gst::ClockTime>,
}

pub struct Espectador {
    pipeline: gst::Pipeline,
    webrtc: gst::Element,
    video: gst_app::AppSrc,
    audio: gst_app::AppSrc,
    envio: Arc<Mutex<Envio>>,
    pub medicao: Arc<Mutex<Medicao>>,
}

impl Espectador {
    pub fn novo(id: &str, sessao: u64, stun: &str, turn: &str, relogio: &gst::Clock, base: gst::ClockTime, tx: Sender<Evento>) -> Result<Arc<Self>> {
        let pipeline = gst::parse::launch(
            "webrtcbin name=w bundle-policy=max-bundle latency=0 \
             appsrc name=v is-live=true format=time max-time=500000000 max-bytes=0 leaky-type=downstream ! \
               rtph264pay config-interval=-1 aggregate-mode=zero-latency mtu=1200 pt=96 ! w. \
             appsrc name=a is-live=true format=time max-time=500000000 leaky-type=downstream ! \
               rtpopuspay pt=97 mtu=1200 ! w.",
        )?
        .downcast::<gst::Pipeline>()
        .map_err(|_| anyhow!("pipeline"))?;
        // Mesmo relógio e base da captura: os carimbos de tempo valem aqui
        // também, e som e imagem continuam sincronizados.
        pipeline.use_clock(Some(relogio));
        pipeline.set_start_time(gst::ClockTime::NONE);
        pipeline.set_base_time(base);

        let webrtc = pipeline.by_name("w").unwrap();
        let src = |n| pipeline.by_name(n).unwrap().downcast::<gst_app::AppSrc>().unwrap();
        let (video, audio) = (src("v"), src("a"));
        if !stun.is_empty() {
            webrtc.set_property("stun-server", format!("stun://{}", crate::endereco::stun(stun)));
        }
        if !turn.is_empty() {
            webrtc.set_property("turn-server", turn);
        }
        for i in 0..2i32 {
            if let Some(t) = webrtc.emit_by_name::<Option<WebRTCRTPTransceiver>>("get-transceiver", &[&i]) {
                t.set_property("direction", WebRTCRTPTransceiverDirection::Sendonly);
                // Só no vídeo: o Chromium recusa RTX em trilha de áudio.
                t.set_property("do-nack", i == 0);
            }
        }

        let (t, eu) = (tx.clone(), id.to_string());
        webrtc.connect("on-negotiation-needed", false, move |v| {
            let w = v[0].get::<gst::Element>().unwrap();
            let (t, eu, w2) = (t.clone(), eu.clone(), w.clone());
            let p = gst::Promise::with_change_func(move |r| {
                let Ok(Some(r)) = r else { return };
                let Ok(o) = r.get::<WebRTCSessionDescription>("offer") else { return };
                if let Ok(sdp) = o.sdp().as_text() {
                    let _ = t.send(Evento::Responder(eu, json!({"t": "oferta", "s": sessao, "sdp": sdp})));
                }
                // Só depois de enviar a oferta: daqui em diante saem candidatos ICE, e
                // quem recebe ignora os de uma sessão que ainda não conhece.
                w2.emit_by_name::<()>("set-local-description", &[&o, &None::<gst::Promise>]);
            });
            w.emit_by_name::<()>("create-offer", &[&None::<gst::Structure>, &p]);
            None
        });
        let (t, eu) = (tx.clone(), id.to_string());
        webrtc.connect("on-ice-candidate", false, move |v| {
            let (m, c) = (v[1].get::<u32>().unwrap(), v[2].get::<String>().unwrap());
            crate::anotar!("enviando a {}: rota nossa {}", curto(&eu), rota(&c));
            let _ = t.send(Evento::Responder(eu.clone(), json!({"t": "ice", "s": sessao, "m": m, "c": c})));
            None
        });
        let (t, eu) = (tx.clone(), id.to_string());
        webrtc.connect_notify(Some("connection-state"), move |w, _| {
            let _ = t.send(Evento::Conexao(eu.clone(), sessao, w.property("connection-state")));
        });
        let envio = Arc::new(Mutex::new(Envio { alvo: Faixa::Cheia, atual: None, ultimo: None }));
        let ev = envio.clone();
        // O navegador pede quadro-chave quando perde a imagem.
        video.static_pad("src").unwrap().add_probe(gst::PadProbeType::EVENT_UPSTREAM, move |_, i| {
            if let Some(gst::PadProbeData::Event(e)) = &i.data {
                if gst_video::UpstreamForceKeyUnitEvent::parse(e).is_ok() {
                    let _ = tx.send(Evento::QuadroChave(ev.lock().unwrap().atual.unwrap_or(Faixa::Cheia)));
                }
            }
            gst::PadProbeReturn::Ok
        });

        // Sem a latência distribuída, a sessão RTP não consegue datar os pacotes
        // nem emitir os relatórios que sincronizam som e imagem.
        let fraco = pipeline.downgrade();
        pipeline.bus().unwrap().set_sync_handler(move |_, m| {
            match m.view() {
                gst::MessageView::Latency(_) => {
                    if let Some(p) = fraco.upgrade() {
                        p.call_async(|p| {
                            let _ = p.recalculate_latency();
                        });
                    }
                }
                gst::MessageView::Error(e) => crate::anotar!("espectador: {} ({:?})", e.error(), e.debug()),
                _ => {}
            }
            gst::BusSyncReply::Drop
        });
        pipeline.set_state(gst::State::Playing)?;
        // A oferta só sai quando as duas trilhas têm formato. Um quadro Opus de
        // silêncio garante isso mesmo se o jogo ainda não abriu o áudio.
        let mut b = gst::Buffer::from_slice([0xf8u8, 0xff, 0xfe]);
        b.get_mut().unwrap().set_pts(relogio.time().checked_sub(base));
        let caps = gst::Caps::builder("audio/x-opus")
            .field("rate", 48000i32)
            .field("channels", 2i32)
            .field("channel-mapping-family", 0i32)
            .build();
        audio.push_sample(&gst::Sample::builder().buffer(&b).caps(&caps).build())?;

        Ok(Arc::new(Self { pipeline, webrtc, video, audio, envio, medicao: Default::default() }))
    }

    /// Devolve falso enquanto espera um quadro-chave para começar.
    pub fn enviar_video(&self, faixa: Faixa, s: &gst::Sample) -> bool {
        let Some(b) = s.buffer() else { return true };
        let mut e = self.envio.lock().unwrap();
        if e.atual != Some(faixa) {
            // Sem nada ainda, serve a que chegar primeiro.
            if faixa != e.alvo && e.atual.is_some() {
                return true;
            }
            if b.flags().contains(gst::BufferFlags::DELTA_UNIT) {
                return false;
            }
            e.atual = Some(faixa);
        }
        // As duas não saem juntas do codificador: na troca, o tempo não pode voltar.
        let minimo = e.ultimo.map(|u| u + gst::ClockTime::from_mseconds(1));
        e.ultimo = b.pts().max(minimo);
        if b.pts() < minimo {
            let mut b = b.copy();
            b.make_mut().set_pts(minimo);
            let _ = self.video.push_sample(&gst::Sample::builder().buffer(&b).caps_if_some(s.caps_owned().as_ref()).build());
        } else {
            let _ = self.video.push_sample(s);
        }
        true
    }

    /// Passa a mandar esta assim que houver um quadro-chave dela. Diz se mudou.
    pub fn mirar(&self, faixa: Faixa) -> bool {
        std::mem::replace(&mut self.envio.lock().unwrap().alvo, faixa) != faixa
    }

    /// A que ele recebe agora.
    pub fn faixa(&self) -> Faixa {
        self.envio.lock().unwrap().atual.unwrap_or(Faixa::Cheia)
    }

    pub fn enviar_audio(&self, s: &gst::Sample) {
        let _ = self.audio.push_sample(s);
    }

    pub fn resposta(&self, sdp: &str) -> Result<()> {
        let m = gst_sdp::SDPMessage::parse_buffer(sdp.as_bytes())?;
        let d = WebRTCSessionDescription::new(WebRTCSDPType::Answer, m);
        self.webrtc.emit_by_name::<()>("set-remote-description", &[&d, &None::<gst::Promise>]);
        Ok(())
    }

    pub fn candidato(&self, m: u32, c: &str) {
        self.webrtc.emit_by_name::<()>("add-ice-candidate", &[&m, &c]);
    }

    pub fn medir(&self) {
        let alvo = self.medicao.clone();
        let p = gst::Promise::with_change_func(move |r| {
            let Ok(Some(r)) = r else { return };
            let mut nova = Medicao::default();
            for (_, v) in r.iter() {
                let Ok(s) = v.get::<gst::Structure>() else { continue };
                if s.get::<WebRTCStatsType>("type") != Ok(WebRTCStatsType::RemoteInboundRtp) {
                    continue;
                }
                nova.perda = nova.perda.max(s.get::<f64>("fraction-lost").unwrap_or(0.0));
                nova.rtt_ms = nova.rtt_ms.max(s.get::<f64>("round-trip-time").unwrap_or(0.0) * 1000.0);
            }
            *alvo.lock().unwrap() = nova;
        });
        self.webrtc.emit_by_name::<()>("get-stats", &[&None::<gst::Pad>, &p]);
    }
}

impl Drop for Espectador {
    fn drop(&mut self) {
        // Encerrar pode esperar threads da rede; nunca dentro de um callback.
        let p = self.pipeline.clone();
        std::thread::spawn(move || {
            let _ = p.set_state(gst::State::Null);
        });
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    /// A troca só acontece num quadro-chave da outra, sem buraco e sem o tempo voltar.
    #[test]
    fn troca_de_qualidade_sem_buraco() {
        gst::init().unwrap();
        let (tx, _rx) = std::sync::mpsc::channel();
        let relogio = gst::SystemClock::obtain();
        let e = Espectador::novo("a", 1, "", "", &relogio, relogio.time(), tx).unwrap();
        let caps = gst::Caps::builder("video/x-h264").field("stream-format", "byte-stream").field("alignment", "au").build();
        let quadro = |ms: u64, chave: bool| {
            let mut b = gst::Buffer::from_slice([0u8, 0, 0, 1, 0x65]);
            let r = b.get_mut().unwrap();
            r.set_pts(gst::ClockTime::from_mseconds(ms));
            if !chave {
                r.set_flags(gst::BufferFlags::DELTA_UNIT);
            }
            gst::Sample::builder().buffer(&b).caps(&caps).build()
        };
        let ultimo = || e.envio.lock().unwrap().ultimo.unwrap().mseconds();
        assert!(!e.enviar_video(Faixa::Cheia, &quadro(0, false)), "começa num quadro-chave");
        assert!(e.enviar_video(Faixa::Cheia, &quadro(16, true)));
        assert!(e.enviar_video(Faixa::Leve, &quadro(17, true)) && ultimo() == 16, "ninguém pediu a leve");
        assert!(e.mirar(Faixa::Leve) && !e.mirar(Faixa::Leve));
        assert!(!e.enviar_video(Faixa::Leve, &quadro(20, false)), "pede o quadro-chave");
        assert!(e.enviar_video(Faixa::Cheia, &quadro(50, false)) && ultimo() == 50, "até lá segue a cheia");
        assert!(e.enviar_video(Faixa::Leve, &quadro(33, true)));
        assert_eq!((e.faixa(), ultimo()), (Faixa::Leve, 51));
        assert!(e.enviar_video(Faixa::Cheia, &quadro(66, false)) && ultimo() == 51);
        assert!(e.enviar_video(Faixa::Leve, &quadro(66, false)) && ultimo() == 66);
        // A leve acabou: a cheia assume no primeiro quadro-chave.
        e.mirar(Faixa::Cheia);
        assert!(!e.enviar_video(Faixa::Cheia, &quadro(83, false)) && e.enviar_video(Faixa::Cheia, &quadro(100, true)));
        assert_eq!((e.faixa(), ultimo()), (Faixa::Cheia, 100));
    }
}
