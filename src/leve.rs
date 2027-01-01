//! A segunda qualidade: a mesma imagem codificada outra vez, menor, para quem tem
//! a conexão lenta. Assim ela não piora a imagem dos outros.
//!
//! Os quadros saem da entrada do codificador principal, já com a câmera do canto
//! e a pausa, e passam por um pipeline próprio: se este falhar, a transmissão
//! segue. Ele só existe enquanto alguém o assiste.

use crate::{
    plataforma::{self, tamanho_de_saida, Qualidade},
    sala::{ajustar_encoder, em_tempo_corrido, Evento, Plateia},
};
use anyhow::{anyhow, Result};
use gst::prelude::*;
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    mpsc::Sender,
    Arc, Mutex,
};

/// Qual das duas codificações alguém recebe.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Faixa {
    Cheia,
    Leve,
}

/// A qualidade leve que acompanha `q`.
pub fn qualidade(q: Qualidade) -> Qualidade {
    let (altura, kbps) = if q.altura_max > 720 { (720, (q.kbps / 4).clamp(1500, 2500)) } else { (480, 1000) };
    Qualidade { altura_max: altura.min(q.altura_max), fps: q.fps.min(30), kbps: kbps.min(q.kbps) }
}

/// Decide, um passo por segundo, quem passa para a leve e quando tentar a cheia
/// de novo. Cada volta que não dá certo faz a próxima demorar o dobro.
pub struct Juiz {
    leve: bool,
    ruins: u32,
    /// Há quantos segundos não se sabe se é um soluço.
    duvida: u32,
    boas: u32,
    espera: u32,
}

/// Perda que vai e vem também conta: a dúvida não pode durar para sempre.
const DUVIDA_MAX: u32 = 12;
const ESPERA: u32 = 30;
const ESPERA_MAX: u32 = 480;

impl Default for Juiz {
    fn default() -> Self {
        Self { leve: false, ruins: 0, duvida: 0, boas: 0, espera: ESPERA }
    }
}

impl Juiz {
    pub fn passo(&mut self, perda: f64) -> bool {
        if self.leve {
            self.boas = if perda < 0.02 { self.boas + 1 } else { 0 };
            if self.boas >= self.espera {
                (self.leve, self.ruins, self.boas) = (false, 0, 0);
                self.espera = (self.espera * 2).min(ESPERA_MAX);
            }
        } else {
            if perda > 0.06 {
                (self.ruins, self.boas) = (self.ruins + 1, 0);
            } else {
                (self.ruins, self.boas) = (self.ruins.saturating_sub(1), self.boas + 1);
            }
            self.duvida = if self.ruins > 0 { self.duvida + 1 } else { 0 };
            if self.ruins >= 4 || self.duvida >= DUVIDA_MAX {
                (self.leve, self.ruins, self.duvida, self.boas) = (true, 0, 0, 0);
            } else if self.boas >= 120 {
                // A cheia se firmou: um tropeço futuro não paga pelos antigos.
                self.espera = ESPERA;
            }
        }
        self.leve
    }

    /// Está perdendo pacotes, mas ainda não se sabe se vai passar.
    pub fn em_duvida(&self) -> bool {
        !self.leve && self.ruins > 0
    }
}

struct Pronta {
    pipeline: gst::Pipeline,
    encoder: Option<gst::Element>,
    saida: gst_app::AppSink,
}

pub struct Leve {
    de: gst::Pad,
    escuta: Option<gst::PadProbeId>,
    pronta: Arc<Mutex<Option<Pronta>>>,
    parar: Arc<AtomicBool>,
    /// Da captura ao envio, em microssegundos.
    pub demora: Arc<AtomicU64>,
    q: Qualidade,
    kbps: u32,
}

/// Recebe os quadros do codificador principal, no máximo `fps` por segundo.
struct Entrada {
    fonte: gst_app::AppSrc,
    tamanho: gst::Element,
    q: Qualidade,
    /// O formato que chegou por último, e quando cabe o próximo quadro.
    estado: Mutex<(Option<gst::Caps>, gst::ClockTime)>,
}

impl Entrada {
    fn receber(&self, pad: &gst::Pad, b: &gst::Buffer) {
        let Some(caps) = pad.current_caps() else { return };
        let pts = pad
            .sticky_event::<gst::event::Segment>(0)
            .and_then(|e| e.segment().downcast_ref::<gst::ClockTime>()?.to_running_time(b.pts()?));
        let Some(pts) = pts else { return };
        let mut e = self.estado.lock().unwrap();
        // A folga absorve a oscilação: sem ela, 60 viraria 20 de vez em quando.
        let passo = gst::ClockTime::SECOND / self.q.fps as u64;
        if pts + passo / 4 < e.1 {
            return;
        }
        e.1 = if e.1 + passo > pts { e.1 + passo } else { pts + passo };
        if e.0.as_ref() != Some(&caps) {
            self.formato(&caps);
            e.0 = Some(caps);
        }
        // Cópia rasa: a imagem só é lida quando chega a vez dela, na outra thread.
        let mut b = b.copy();
        let r = b.make_mut();
        r.set_pts(pts);
        r.set_dts(gst::ClockTime::NONE);
        let _ = self.fonte.push_buffer(b);
    }

    /// Os quadros podem estar na placa de vídeo. Anunciados como memória comum, o
    /// GStreamer os traz de lá ao ler, seja qual for a placa.
    fn formato(&self, caps: &gst::Caps) {
        let Some(s) = caps.structure(0) else { return };
        let (Ok(l), Ok(a)) = (s.get::<i32>("width"), s.get::<i32>("height")) else { return };
        let (l, a) = tamanho_de_saida(l as u32, a as u32, self.q.altura_max);
        let maximo = gst::Fraction::new(self.q.fps as i32, 1);
        let fps = s.get::<gst::Fraction>("framerate").ok().filter(|f| f.numer() > 0 && *f < maximo).unwrap_or(maximo);
        let mut s = s.to_owned();
        s.set("framerate", fps);
        self.tamanho.set_property(
            "caps",
            gst::Caps::builder("video/x-raw")
                .field("format", "NV12")
                .field("width", l as i32)
                .field("height", a as i32)
                .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
                .build(),
        );
        self.fonte.set_caps(Some(&gst::Caps::builder_full().structure(s).build()));
    }
}

impl Leve {
    /// `de` é a entrada do codificador principal. Devolve na hora: escolher um
    /// codificador pode demorar, e quem espera segue vendo a cheia.
    pub fn nova(de: gst::Pad, cheia: Qualidade, n: u64, relogio: &gst::Clock, base: gst::ClockTime, plateia: &Plateia, tx: &Sender<Evento>) -> Result<Self> {
        let q = qualidade(cheia);
        let (pronta, parar, demora) = (Arc::new(Mutex::new(None)), Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(0)));
        let pipeline = gst::Pipeline::new();
        pipeline.use_clock(Some(relogio));
        pipeline.set_start_time(gst::ClockTime::NONE);
        pipeline.set_base_time(base);
        let bin = gst::parse::bin_from_description(
            "appsrc name=entrada is-live=true format=time max-buffers=2 leaky-type=downstream ! \
             videoscale ! videoconvert ! capsfilter name=tamanho",
            true,
        )?;
        let fonte = bin.by_name("entrada").unwrap().downcast::<gst_app::AppSrc>().unwrap();
        let entrada = Entrada { fonte, tamanho: bin.by_name("tamanho").unwrap(), q, estado: Mutex::new((None, gst::ClockTime::ZERO)) };
        pipeline.add(&bin)?;

        let (p, pr, dm, rl, pl, t) = (pronta.clone(), parar.clone(), demora.clone(), relogio.clone(), plateia.clone(), tx.clone());
        std::thread::Builder::new().name("leve".into()).spawn(move || {
            let falhou = t.clone();
            let montar = || -> Result<()> {
                let (encoder, saida) = terminar(&pipeline, &bin, q, n, rl, base, dm, pl, t)?;
                if pr.load(Ordering::Relaxed) {
                    return Ok(());
                }
                // Abrir o codificador demora em algumas placas: fora da trava, para a
                // sala não esperar por ele.
                if pipeline.set_state(gst::State::Playing).is_err() {
                    let _ = pipeline.set_state(gst::State::Null);
                    return Err(anyhow!("a segunda codificação não iniciou"));
                }
                let mut lugar = p.lock().unwrap();
                // Largada enquanto abria.
                if pr.load(Ordering::Relaxed) {
                    drop(lugar);
                    let _ = pipeline.set_state(gst::State::Null);
                    return Ok(());
                }
                let nome = encoder.as_ref().and_then(|e| e.factory()).map(|f| f.name().to_string()).unwrap_or_default();
                crate::anotar!("qualidade leve ligada, {}p {} fps {} kbps, {nome}", q.altura_max, q.fps, q.kbps);
                *lugar = Some(Pronta { pipeline, encoder, saida });
                Ok(())
            };
            if let Err(e) = montar() {
                let _ = falhou.send(Evento::LeveFalhou(n, format!("{e:#}")));
            }
        })?;
        let (pr, aberta) = (pronta.clone(), AtomicBool::new(false));
        let escuta = de.add_probe(gst::PadProbeType::BUFFER, move |pad, i| {
            // Antes de o pipeline correr, os quadros só se acumulariam.
            if !aberta.load(Ordering::Relaxed) {
                let Ok(p) = pr.try_lock() else { return gst::PadProbeReturn::Ok };
                if p.is_none() {
                    return gst::PadProbeReturn::Ok;
                }
                aberta.store(true, Ordering::Relaxed);
            }
            if let Some(b) = i.buffer() {
                entrada.receber(pad, b);
            }
            gst::PadProbeReturn::Ok
        });
        Ok(Self { de, escuta, pronta, parar, demora, q, kbps: q.kbps })
    }

    pub fn pedir_chave(&self) {
        if let Some(p) = &*self.pronta.lock().unwrap() {
            p.saida.send_event(gst_video::UpstreamForceKeyUnitEvent::builder().all_headers(true).build());
        }
    }

    pub fn ajustar(&mut self, kbps: u32) {
        let pronta = self.pronta.lock().unwrap();
        let Some(e) = pronta.as_ref().and_then(|p| p.encoder.as_ref()) else { return };
        if kbps != self.kbps && ajustar_encoder(e, kbps, self.q.fps) {
            self.kbps = kbps;
        }
    }
}

/// Do redimensionador até quem assiste.
#[allow(clippy::too_many_arguments)]
fn terminar(pipeline: &gst::Pipeline, bin: &gst::Bin, q: Qualidade, n: u64, relogio: gst::Clock, base: gst::ClockTime, demora: Arc<AtomicU64>, plateia: Plateia, tx: Sender<Evento>) -> Result<(Option<gst::Element>, gst_app::AppSink)> {
    let codifica = gst::parse::bin_from_description(&format!("{} ! h264parse", plataforma::codificar_da_memoria(q)?), true)?;
    let encoder = codifica.by_name("enc");
    let t = tx.clone();
    let saida = gst_app::AppSink::builder()
        .sync(false)
        .caps(&gst::Caps::builder("video/x-h264").field("stream-format", "byte-stream").field("alignment", "au").build())
        .callbacks(
            gst_app::AppSinkCallbacks::builder()
                .new_sample(move |s| {
                    let s = s.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                    let Some(s) = em_tempo_corrido(s) else { return Ok(gst::FlowSuccess::Ok) };
                    crate::sala::medir_demora(&demora, &s, &relogio, base);
                    let mut falta = false;
                    for e in plateia.read().unwrap().iter() {
                        falta |= !e.enviar_video(Faixa::Leve, &s);
                    }
                    if falta {
                        let _ = tx.send(Evento::QuadroChave(Faixa::Leve));
                    }
                    Ok(gst::FlowSuccess::Ok)
                })
                .build(),
        )
        .build();
    pipeline.add_many([codifica.upcast_ref(), saida.upcast_ref::<gst::Element>()])?;
    gst::Element::link_many([bin.upcast_ref(), codifica.upcast_ref(), saida.upcast_ref::<gst::Element>()])?;
    pipeline.bus().unwrap().set_sync_handler(move |_, m| {
        if let gst::MessageView::Error(e) = m.view() {
            let _ = t.send(Evento::LeveFalhou(n, format!("{} ({:?})", e.error(), e.debug())));
        }
        gst::BusSyncReply::Drop
    });
    Ok((encoder, saida))
}

impl Drop for Leve {
    fn drop(&mut self) {
        if let Some(i) = self.escuta.take() {
            self.de.remove_probe(i);
        }
        let pronta = self.pronta.clone();
        self.parar.store(true, Ordering::Relaxed);
        // A montagem pode estar com a trava, e encerrar espera as threads dele.
        std::thread::spawn(move || {
            if let Some(p) = pronta.lock().unwrap().take() {
                let _ = p.pipeline.set_state(gst::State::Null);
            }
        });
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn leve_e_sempre_menor() {
        for altura_max in [360, 480, 720, 1080, 2160] {
            for kbps in [500, 3000, 10_000, 30_000] {
                let q = Qualidade { altura_max, fps: 60, kbps };
                let l = qualidade(q);
                assert!(l.altura_max <= q.altura_max && l.fps == 30 && l.kbps <= q.kbps && l.kbps <= 2500, "{q:?} {l:?}");
            }
        }
    }

    /// Da entrada do codificador até quem assiste, com a imagem na memória comum e,
    /// no Linux, também na placa de vídeo.
    #[test]
    fn quem_quer_a_leve_a_recebe_menor() {
        gst::init().unwrap();
        let mut fontes = vec!["identity"];
        let gl = "glupload ! glcolorconvert ! video/x-raw(memory:GLMemory),format=NV12";
        if cfg!(target_os = "linux") {
            fontes.push(gl);
        }
        let relogio = gst::SystemClock::obtain();
        for f in fontes {
            let base = relogio.time();
            let (tx, rx) = std::sync::mpsc::channel();
            let principal = gst::parse::launch(&format!("videotestsrc is-live=true pattern=ball ! video/x-raw,format=NV12,width=1920,height=1080,framerate=60/1 ! {f} ! fakesink name=enc sync=false"))
                .unwrap()
                .downcast::<gst::Pipeline>()
                .unwrap();
            principal.use_clock(Some(&relogio));
            principal.set_start_time(gst::ClockTime::NONE);
            principal.set_base_time(base);
            let e = crate::espectador::Espectador::novo("a", 1, "", "", &relogio, base, tx.clone()).unwrap();
            let plateia: Plateia = Arc::new(std::sync::RwLock::new(vec![e.clone()]));
            e.mirar(Faixa::Leve);
            let entrada = principal.by_name("enc").unwrap().static_pad("sink").unwrap();
            let q = Qualidade { altura_max: 1080, fps: 60, kbps: 10_000 };
            let mut l = Leve::nova(entrada, q, 7, &relogio, base, &plateia, &tx).unwrap();
            if principal.set_state(gst::State::Playing).is_err() {
                assert_eq!(f, gl, "só a placa de vídeo pode faltar");
                let _ = principal.set_state(gst::State::Null);
                continue;
            }
            let prazo = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while e.faixa() != Faixa::Leve && std::time::Instant::now() < prazo {
                if let Ok(Evento::LeveFalhou(_, m)) = rx.try_recv() {
                    panic!("{f}: {m}");
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            assert_eq!(e.faixa(), Faixa::Leve, "{f}");
            let saida = l.pronta.lock().unwrap().as_ref().unwrap().saida.clone();
            let caps = saida.static_pad("sink").unwrap().current_caps().unwrap();
            let s = caps.structure(0).unwrap();
            assert_eq!((s.get::<i32>("width"), s.get::<i32>("height"), s.get::<gst::Fraction>("framerate")), (Ok(1280), Ok(720), Ok(gst::Fraction::new(30, 1))));
            l.ajustar(900);
            assert_eq!(l.kbps, 900);
            let quantos = Arc::new(AtomicU64::new(0));
            let qs = quantos.clone();
            saida.static_pad("sink").unwrap().add_probe(gst::PadProbeType::BUFFER, move |_, _| {
                qs.fetch_add(1, Ordering::Relaxed);
                gst::PadProbeReturn::Ok
            });
            std::thread::sleep(std::time::Duration::from_secs(2));
            let n = quantos.load(Ordering::Relaxed);
            println!("{f}: {n} quadros em 2 s, demora {} us", l.demora.load(Ordering::Relaxed));
            assert!((10..=66).contains(&n), "{f}: {n} quadros em 2 s");
            drop(l);
            let _ = principal.set_state(gst::State::Null);
        }
    }

    #[test]
    fn juiz_isola_quem_perde_e_insiste_cada_vez_menos() {
        let mut j = Juiz::default();
        for _ in 0..3 {
            assert!(!j.passo(0.2) && j.em_duvida());
        }
        assert!(j.passo(0.2) && !j.em_duvida());
        let ate_voltar = |j: &mut Juiz| (1..).find(|_| !j.passo(0.0)).unwrap();
        assert_eq!(ate_voltar(&mut j), 30);
        (0..4).for_each(|_| { j.passo(0.2); });
        assert_eq!(ate_voltar(&mut j), 60);
        // Firme na cheia por dois minutos, recomeça do zero.
        (0..120).for_each(|_| { j.passo(0.0); });
        (0..4).for_each(|_| { j.passo(0.2); });
        assert_eq!(ate_voltar(&mut j), 30);
        // Perda que vai e vem acaba decidida, e não fica em dúvida para sempre.
        let mut k = Juiz::default();
        (0..4).for_each(|_| { k.passo(0.2); k.passo(0.2); k.passo(0.0); k.passo(0.0); });
        assert!(!k.leve, "volta ao zero entre uma e outra");
        k.passo(0.2);
        assert!((0..12).any(|i| k.passo(if i % 2 == 0 { 0.2 } else { 0.0 })));
        // Um soluço não muda ninguém de qualidade.
        assert!(!(0..40).any(|i| j.passo(if i % 4 == 0 { 0.2 } else { 0.0 })));
    }
}
