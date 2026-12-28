//! A sala: quem está presente, o que está sendo transmitido e o bitrate.
//! Uma única thread decide tudo; o resto manda eventos para ela.
//!
//! A captura e os espectadores são independentes, então trocar de jogo não
//! derruba ninguém.

use crate::{
    config::Config,
    espectador::{Espectador, Medicao},
    plataforma::{self, Janela, Qualidade},
    sinal::Sinal,
};
use anyhow::{anyhow, Result};
use gst::prelude::*;
use gst_webrtc::WebRTCPeerConnectionState as Pc;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{channel, Receiver, RecvTimeoutError, Sender},
        Arc, Mutex, RwLock,
    },
    time::{Duration, Instant},
};

pub enum Evento {
    Sinal(Value),
    Responder(String, Value),
    Conexao(String, Pc),
    QuadroChave,
    Fim(u64, String),
    /// A captura precisa ser montada de novo com as mesmas escolhas.
    Refazer(u64),
    Transmitir(Janela, Qualidade),
    Parar,
    NovoLink(Config),
    Sair,
}

#[derive(Clone, Default, Debug)]
pub struct Pessoa {
    pub nome: String,
    pub assistindo: bool,
    pub medicao: Medicao,
}

#[derive(Clone, Default, Debug)]
pub struct Painel {
    pub no_ar: Option<Janela>,
    pub com_audio: bool,
    pub pessoas: Vec<Pessoa>,
    pub kbps: u32,
    pub fps: f32,
    pub sinal_ok: bool,
    pub aviso: Option<String>,
}

struct Presente {
    nome: String,
    visto: Instant,
    conexao: Option<Arc<Espectador>>,
    desde: Instant,
    ligado: bool,
}

/// Encoders deslocam os carimbos (o NVENC soma 1000 h) e compensam no segmento,
/// que não atravessa para outro pipeline. Aqui o tempo vira absoluto.
fn em_tempo_corrido(s: gst::Sample) -> Option<gst::Sample> {
    let seg = s.segment()?.downcast_ref::<gst::ClockTime>()?;
    let b = s.buffer()?;
    let pts = seg.to_running_time(b.pts()?)?;
    // Cópia rasa: os dados codificados continuam compartilhados.
    let mut novo = b.copy();
    let r = novo.make_mut();
    r.set_pts(pts);
    r.set_dts(gst::ClockTime::NONE);
    Some(gst::Sample::builder().buffer(&novo).caps(&s.caps_owned()?).build())
}

type Plateia = Arc<RwLock<Vec<Arc<Espectador>>>>;

struct Captura {
    pipeline: gst::Pipeline,
    encoder: Option<gst::Element>,
    saida: gst_app::AppSink,
    parar: Arc<AtomicBool>,
    quadros: Arc<AtomicU64>,
    q: Qualidade,
    kbps: u32,
}

impl Captura {
    fn nova(j: &Janela, q: Qualidade, n: u64, relogio: &gst::Clock, base: gst::ClockTime, plateia: &Plateia, tx: &Sender<Evento>) -> Result<(Self, bool)> {
        let pipeline = gst::Pipeline::new();
        pipeline.use_clock(Some(relogio));
        pipeline.set_start_time(gst::ClockTime::NONE);
        pipeline.set_base_time(base);
        let parar = Arc::new(AtomicBool::new(false));
        let quadros = Arc::new(AtomicU64::new(0));

        let t = tx.clone();
        let teste = j.id == plataforma::TESTE;
        let vb = if teste {
            plataforma::video_de_teste(q)?
        } else {
            plataforma::montar_video(j, q, parar.clone(), move |m| {
                let _ = t.send(Evento::Fim(n, m));
            })?
        };
        let encoder = vb.by_name("enc");
        let parse = gst::ElementFactory::make("h264parse").build()?;
        let (pl, qd, t) = (plateia.clone(), quadros.clone(), tx.clone());
        let saida = gst_app::AppSink::builder()
            .sync(false)
            .caps(&gst::Caps::builder("video/x-h264").field("stream-format", "byte-stream").field("alignment", "au").build())
            .callbacks(
                gst_app::AppSinkCallbacks::builder()
                    .new_sample(move |s| {
                        let s = s.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                        let Some(s) = em_tempo_corrido(s) else { return Ok(gst::FlowSuccess::Ok) };
                        qd.fetch_add(1, Ordering::Relaxed);
                        let mut falta = false;
                        for e in pl.read().unwrap().iter() {
                            falta |= !e.enviar_video(&s);
                        }
                        if falta {
                            let _ = t.send(Evento::QuadroChave);
                        }
                        Ok(gst::FlowSuccess::Ok)
                    })
                    .build(),
            )
            .build();
        pipeline.add_many([vb.upcast_ref(), &parse, saida.upcast_ref::<gst::Element>()])?;
        gst::Element::link_many([vb.upcast_ref(), &parse, saida.upcast_ref::<gst::Element>()])?;

        // Sem áudio ainda dá para transmitir; o painel mostra a falta.
        let audio = if teste { plataforma::audio_de_teste(parar.clone()) } else {
            let t = tx.clone();
            plataforma::montar_audio(j, parar.clone(), move || {
                let _ = t.send(Evento::Refazer(n));
            })
        };
        let audio = audio.unwrap_or_else(|e| {
            eprintln!("áudio indisponível: {e:#}");
            None
        });
        let com_audio = audio.is_some();
        if let Some(ab) = audio {
            let pl = plateia.clone();
            let sink = gst_app::AppSink::builder()
                .sync(false)
                .async_(false)
                .callbacks(
                    gst_app::AppSinkCallbacks::builder()
                        .new_sample(move |s| {
                            let s = s.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                        let Some(s) = em_tempo_corrido(s) else { return Ok(gst::FlowSuccess::Ok) };
                            for e in pl.read().unwrap().iter() {
                                e.enviar_audio(&s);
                            }
                            Ok(gst::FlowSuccess::Ok)
                        })
                        .build(),
                )
                .build();
            pipeline.add_many([ab.upcast_ref(), sink.upcast_ref::<gst::Element>()])?;
            ab.link(&sink)?;
        }

        let t = tx.clone();
        pipeline.bus().unwrap().set_sync_handler(move |_, m| {
            if let gst::MessageView::Error(e) = m.view() {
                eprintln!("gstreamer: {} ({:?})", e.error(), e.debug());
                let _ = t.send(Evento::Fim(n, format!("falha na captura: {}", e.error())));
            }
            gst::BusSyncReply::Drop
        });
        let c = Self { pipeline, encoder, saida, parar, quadros, q, kbps: q.kbps };
        c.pipeline.set_state(gst::State::Playing).map_err(|_| anyhow!("não foi possível iniciar a captura"))?;
        Ok((c, com_audio))
    }

    fn pedir_chave(&self) {
        self.saida.send_event(gst_video::UpstreamForceKeyUnitEvent::builder().all_headers(true).build());
    }

    fn ajustar(&mut self, kbps: u32) {
        let Some(e) = &self.encoder else { return };
        if kbps == self.kbps || e.find_property("bitrate").is_none() {
            return;
        }
        self.kbps = kbps;
        // O openh264enc é o único que mede em bits por segundo.
        let unidade = if e.factory().is_some_and(|f| f.name() == "openh264enc") { 1000 } else { 1 };
        e.set_property("bitrate", kbps * unidade);
        if e.find_property("vbv-buffer-size").is_some() {
            e.set_property("vbv-buffer-size", kbps * 5 / 2 / self.q.fps);
        }
    }
}

impl Drop for Captura {
    fn drop(&mut self) {
        self.parar.store(true, Ordering::Relaxed);
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

/// Recua rápido quando há perda e volta devagar. O encoder é compartilhado,
/// então há um piso: uma conexão muito ruim não estraga a imagem de todos.
pub struct Regulador {
    alvo: u32,
    atual: u32,
    ruins: u32,
    boas: u32,
}

impl Regulador {
    pub fn novo(alvo: u32) -> Self {
        Self { alvo, atual: alvo, ruins: 0, boas: 0 }
    }
    pub fn passo(&mut self, pior_perda: f64) -> u32 {
        if pior_perda > 0.06 {
            self.ruins += 1;
            self.boas = 0;
            if self.ruins >= 2 {
                self.ruins = 0;
                self.atual = (self.atual * 4 / 5).max(self.alvo * 3 / 10);
            }
        } else {
            self.ruins = 0;
            self.boas = if pior_perda < 0.02 { self.boas + 1 } else { 0 };
            if self.boas >= 4 {
                self.atual = (self.atual + self.alvo / 20).min(self.alvo);
            }
        }
        self.atual
    }
}

pub struct Sala {
    pub tx: Sender<Evento>,
    pub painel: Arc<Mutex<Painel>>,
    fio: Option<std::thread::JoinHandle<()>>,
}

impl Sala {
    pub fn abrir(cfg: Config) -> Result<Self> {
        let (tx, rx) = channel();
        let painel = Arc::new(Mutex::new(Painel::default()));
        let sinal = ligar_sinal(&cfg, &tx)?;
        let (t, p) = (tx.clone(), painel.clone());
        let fio = std::thread::Builder::new().name("sala".into()).spawn(move || Motor::novo(cfg, sinal, t, p).rodar(rx))?;
        Ok(Self { tx, painel, fio: Some(fio) })
    }
}

impl Drop for Sala {
    fn drop(&mut self) {
        let _ = self.tx.send(Evento::Sair);
        if let Some(f) = self.fio.take() {
            let _ = f.join();
        }
    }
}

fn ligar_sinal(cfg: &Config, tx: &Sender<Evento>) -> Result<Sinal> {
    let t = Mutex::new(tx.clone());
    Sinal::novo(&cfg.segredo, &cfg.brokers, move |v| {
        let _ = t.lock().unwrap().send(Evento::Sinal(v));
    })
}

struct Motor {
    cfg: Config,
    sinal: Sinal,
    tx: Sender<Evento>,
    painel: Arc<Mutex<Painel>>,
    presentes: HashMap<String, Presente>,
    plateia: Plateia,
    captura: Option<Captura>,
    regulador: Regulador,
    geracao: u64,
    relogio: gst::Clock,
    base: gst::ClockTime,
    quer_chave: bool,
    ultima_chave: Instant,
}

impl Motor {
    fn novo(cfg: Config, sinal: Sinal, tx: Sender<Evento>, painel: Arc<Mutex<Painel>>) -> Self {
        let relogio = gst::SystemClock::obtain();
        let base = relogio.time();
        Self {
            regulador: Regulador::novo(cfg.kbps),
            cfg,
            sinal,
            tx,
            painel,
            presentes: HashMap::new(),
            plateia: Default::default(),
            captura: None,
            geracao: 0,
            relogio,
            base,
            quer_chave: false,
            ultima_chave: Instant::now(),
        }
    }

    fn rodar(mut self, rx: Receiver<Evento>) {
        let mut segundo = Instant::now();
        loop {
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(Evento::Sair) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(e) => self.tratar(e),
                Err(RecvTimeoutError::Timeout) => {}
            }
            // Vários pedidos juntos viram um só: quadro-chave é caro na rede.
            if self.quer_chave && self.ultima_chave.elapsed() > Duration::from_millis(300) {
                self.quer_chave = false;
                self.ultima_chave = Instant::now();
                if let Some(c) = &self.captura {
                    c.pedir_chave();
                }
            }
            if segundo.elapsed() >= Duration::from_secs(1) {
                let dt = segundo.elapsed().as_secs_f32();
                segundo = Instant::now();
                self.cada_segundo(dt);
            }
        }
        self.sinal.enviar("", json!({"t": "fechou"}));
        std::thread::sleep(Duration::from_millis(150));
    }

    fn tratar(&mut self, e: Evento) {
        match e {
            Evento::Sinal(v) => self.mensagem(v),
            Evento::Responder(id, v) => self.sinal.enviar(&id, v),
            Evento::Conexao(id, estado) => match estado {
                Pc::Connected => {
                    if let Some(p) = self.presentes.get_mut(&id) {
                        p.ligado = true;
                    }
                    self.quer_chave = true;
                }
                Pc::Failed | Pc::Closed => self.remover(&id),
                _ => {}
            },
            Evento::QuadroChave => self.quer_chave = true,
            Evento::Fim(n, motivo) if n == self.geracao => {
                self.parar();
                self.painel.lock().unwrap().aviso = Some(motivo);
            }
            Evento::Fim(..) => {}
            Evento::Refazer(n) => {
                let j = self.painel.lock().unwrap().no_ar.clone();
                if let (true, Some(j), Some(q)) = (n == self.geracao, j, self.captura.as_ref().map(|c| c.q)) {
                    self.transmitir(j, q);
                }
            }
            Evento::Transmitir(j, q) => self.transmitir(j, q),
            Evento::Parar => self.parar(),
            Evento::NovoLink(cfg) => {
                self.sinal.enviar("", json!({"t": "fechou"}));
                self.presentes.clear();
                self.atualizar_plateia();
                match ligar_sinal(&cfg, &self.tx) {
                    Ok(s) => self.sinal = s,
                    Err(e) => self.painel.lock().unwrap().aviso = Some(format!("{e:#}")),
                }
                self.cfg = cfg;
            }
            Evento::Sair => {}
        }
    }

    fn transmitir(&mut self, j: Janela, q: Qualidade) {
        self.captura = None;
        self.geracao += 1;
        self.regulador = Regulador::novo(q.kbps);
        let r = Captura::nova(&j, q, self.geracao, &self.relogio, self.base, &self.plateia, &self.tx);
        let mut p = self.painel.lock().unwrap();
        match r {
            Ok((c, com_audio)) => {
                self.captura = Some(c);
                p.no_ar = Some(j.clone());
                p.com_audio = com_audio;
                p.aviso = None;
            }
            Err(e) => {
                p.no_ar = None;
                p.aviso = Some(format!("{e:#}"));
            }
        }
        drop(p);
        self.anunciar("");
        let espera: Vec<String> = self.presentes.iter().filter(|(_, p)| p.conexao.is_none()).map(|(i, _)| i.clone()).collect();
        for id in espera {
            self.conectar(&id);
        }
    }

    fn parar(&mut self) {
        self.captura = None;
        self.painel.lock().unwrap().no_ar = None;
        self.anunciar("");
    }

    /// Só o nome do app vai para a sala; o título da janela pode ser íntimo.
    fn anunciar(&self, para: &str) {
        let app = self.painel.lock().unwrap().no_ar.as_ref().map(|j| j.nome().to_string());
        self.sinal.enviar(para, json!({"t": "sala", "no_ar": app, "gente": self.presentes.len(), "stun": self.cfg.stun, "turn": self.cfg.turn}));
    }

    fn mensagem(&mut self, v: Value) {
        let tipo = v["t"].as_str().unwrap_or_default();
        if tipo == "pronto" {
            // Quem ficou esperando com a página aberta se reapresenta.
            return self.sinal.enviar("", json!({"t": "abriu"}));
        }
        let id = v["d"].as_str().unwrap_or_default().to_string();
        if id.is_empty() || id.len() > 64 {
            return;
        }
        match tipo {
            "oi" => {
                let agora = Instant::now();
                if let Some(p) = self.presentes.get_mut(&id) {
                    p.visto = agora;
                    return self.anunciar(&id);
                }
                if self.presentes.len() >= self.cfg.max_espectadores {
                    return self.sinal.enviar(&id, json!({"t": "cheia"}));
                }
                let nome: String = v["nome"].as_str().unwrap_or("").chars().filter(|c| !c.is_control()).take(24).collect();
                let nome = if nome.trim().is_empty() { "Convidado".into() } else { nome };
                self.presentes.insert(id.clone(), Presente { nome, visto: agora, conexao: None, desde: agora, ligado: false });
                self.anunciar("");
                if self.captura.is_some() {
                    self.conectar(&id);
                }
            }
            "resposta" => {
                if let Some(c) = self.presentes.get(&id).and_then(|p| p.conexao.as_ref()) {
                    if let Err(e) = c.resposta(v["sdp"].as_str().unwrap_or_default()) {
                        eprintln!("resposta inválida de {id}: {e}");
                    }
                }
            }
            "ice" => {
                if let (Some(c), Some(t)) = (self.presentes.get(&id).and_then(|p| p.conexao.as_ref()), v["c"].as_str()) {
                    c.candidato(v["m"].as_u64().unwrap_or(0) as u32, t);
                }
            }
            "tchau" => self.remover(&id),
            _ => {}
        }
    }

    fn conectar(&mut self, id: &str) {
        let Some(p) = self.presentes.get_mut(id) else { return };
        match Espectador::novo(id, &self.cfg.stun, &self.cfg.turn, &self.relogio, self.base, self.tx.clone()) {
            Ok(e) => {
                p.conexao = Some(e);
                p.desde = Instant::now();
                self.quer_chave = true;
            }
            Err(e) => self.painel.lock().unwrap().aviso = Some(format!("falha ao conectar {}: {e:#}", p.nome)),
        }
        self.atualizar_plateia();
    }

    fn remover(&mut self, id: &str) {
        if self.presentes.remove(id).is_some() {
            self.atualizar_plateia();
            self.sinal.enviar(id, json!({"t": "caiu"}));
            self.anunciar("");
        }
    }

    fn atualizar_plateia(&self) {
        *self.plateia.write().unwrap() = self.presentes.values().filter_map(|p| p.conexao.clone()).collect();
    }

    fn cada_segundo(&mut self, dt: f32) {
        let mortos: Vec<String> = self
            .presentes
            .iter()
            .filter(|(_, p)| {
                let sumiu = !p.ligado && p.visto.elapsed() > Duration::from_secs(35);
                sumiu || (p.conexao.is_some() && !p.ligado && p.desde.elapsed() > Duration::from_secs(30))
            })
            .map(|(i, _)| i.clone())
            .collect();
        for id in mortos {
            self.remover(&id);
        }
        let mut pior = 0f64;
        let mut pessoas = vec![];
        for p in self.presentes.values() {
            let mut m = Medicao::default();
            if let Some(c) = p.conexao.as_ref().filter(|_| p.ligado) {
                m = *c.medicao.lock().unwrap();
                pior = pior.max(m.perda);
                c.medir();
            }
            pessoas.push(Pessoa { nome: p.nome.clone(), assistindo: p.ligado, medicao: m });
        }
        pessoas.sort_by(|a, b| a.nome.cmp(&b.nome));
        let mut painel = self.painel.lock().unwrap();
        painel.pessoas = pessoas;
        painel.sinal_ok = self.sinal.conectados() > 0;
        painel.fps = 0.0;
        painel.kbps = 0;
        if let Some(c) = &mut self.captura {
            c.ajustar(self.regulador.passo(pior));
            painel.fps = c.quadros.swap(0, Ordering::Relaxed) as f32 / dt;
            painel.kbps = c.kbps;
        }
    }
}

#[cfg(test)]
mod testes {
    use super::{em_tempo_corrido, Regulador};
    use gst::prelude::*;

    #[test]
    fn tempo_corrido_desfaz_o_deslocamento_do_encoder() {
        gst::init().unwrap();
        let h = gst::ClockTime::from_seconds(3_600_000);
        let mut seg = gst::FormattedSegment::<gst::ClockTime>::new();
        seg.set_start(h);
        let mut b = gst::Buffer::with_size(4).unwrap();
        b.get_mut().unwrap().set_pts(h + gst::ClockTime::from_mseconds(40));
        let caps = gst::Caps::new_empty_simple("video/x-h264");
        let s = gst::Sample::builder().buffer(&b).segment(&seg).caps(&caps).build();
        let pts = em_tempo_corrido(s).unwrap().buffer().unwrap().pts();
        assert_eq!(pts, Some(gst::ClockTime::from_mseconds(40)));
    }

    #[test]
    fn recua_com_perda_ate_o_piso_e_recupera() {
        let mut r = Regulador::novo(10_000);
        assert_eq!(r.passo(0.2), 10_000, "um pico isolado não derruba a qualidade");
        assert_eq!(r.passo(0.2), 8_000);
        for _ in 0..50 {
            r.passo(0.2);
        }
        assert_eq!(r.atual, 3_000);
        for _ in 0..50 {
            r.passo(0.0);
        }
        assert_eq!(r.atual, 10_000);
    }
}
