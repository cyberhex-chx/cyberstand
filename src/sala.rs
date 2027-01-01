//! A sala: quem está presente, o que está sendo transmitido e o bitrate.
//! Uma única thread decide tudo; o resto manda eventos para ela.
//!
//! A captura e os espectadores são independentes, então trocar de jogo não
//! derruba ninguém.
//!
//! A sala não tem dono: é um tópico cifrado, e cada app nela pode transmitir.
//! Quem quer ver uma transmissão pede a quem transmite, e a conexão é só entre
//! os dois. Uma transmissão que ninguém escolheu não gasta a rede de ninguém.

use crate::{
    atalhos::Acao,
    avisos::Aviso,
    clipe::{self, Gravador},
    anotar,
    registro::{curto, rota},
    retrato::{Cor, Retrato, Rosto},
    assistir::{Espelho, Imagem, Recepcao},
    config::{Config, Destino},
    latencia::Medidor,
    leve::{self, Faixa, Juiz, Leve},
    camada::{Camada, Tamanho},
    mesa::{Fonte, Mesa},
    riscos::Lousa,
    espectador::{Espectador, Medicao},
    identidade::{conferir_regra, Identidade, Par, Sessao, PESSOA},
    pessoas::{chave_de, guardar_volume, relacao, volume_guardado, Conhecida, QuemVe, Regras, Relacao},
    plataforma::{self, Janela, Qualidade},
    sinal::{copia_na_sala, sala_de, Direcao, Sinal},
};
use anyhow::{anyhow, Result};
use gst::prelude::*;
use gst_webrtc::WebRTCPeerConnectionState as Pc;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{channel, Receiver, RecvTimeoutError, Sender},
        Arc, Mutex, RwLock,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub enum Evento {
    Sinal(u64, Direcao, Value),
    /// Fala com quem assiste à nossa transmissão.
    Responder(String, Value),
    /// Fala com quem transmite para nós.
    Pedir(String, Value),
    Conexao(String, u64, Pc),
    Recebendo(String, u64, Pc),
    FalhaAoReceber(String, u64, String),
    QuadroChave(Faixa),
    /// A segunda codificação não funcionou; a transmissão segue.
    LeveFalhou(u64, String),
    /// Codificar também uma versão leve para quem tem a conexão lenta.
    OferecerLeve(bool),
    Fim(u64, String),
    /// A captura precisa ser montada de novo com as mesmas escolhas.
    Refazer,
    Transmitir(Janela, Qualidade),
    /// Não esperar mais a janela minimizada voltar.
    Desistir,
    Parar,
    Atalho(Acao),
    /// Deixar quem assiste rabiscar, e em quantos segundos os rabiscos somem.
    Rabiscos(Option<u32>),
    LimparRabiscos,
    /// Salva os últimos segundos, no arquivo dado ou na pasta de vídeos.
    Clipe(Option<PathBuf>),
    /// O mesmo, de alguém que estamos assistindo.
    ClipeDe(String),
    /// Congela a imagem e cala o som, sem desconectar ninguém.
    Pausar(bool),
    /// O nome da nossa sala mudou.
    Renomear(String),
    SairDaSala,
    Nome(String),
    /// Foto e cor da nossa sala, e quando mudaram.
    CaraDaSala(Option<Arc<Retrato>>, Option<Cor>, u64),
    /// O nosso avatar e a nossa cor.
    Rosto(Option<Arc<Retrato>>, Option<Cor>),
    Entrar(Destino),
    Assistir(String, bool),
    /// Receber de alguém a versão leve, se ele a oferece.
    PedirLeve(String, bool),
    /// Ver ou não a nossa própria transmissão.
    VerMinha(bool),
    /// `None` quando vale tentar com outro decodificador.
    MinhaFalhou(u64, Option<String>),
    /// Volume de uma transmissão; 1.0 é o original.
    Volume(String, f64),
    Mudo(String, bool),
    /// Amigos, bloqueados e quem pode nos assistir.
    Pessoas(Vec<Conhecida>, QuemVe),
    /// Resposta a quem pediu para assistir ou para entrar na nossa sala.
    Decidir(String, bool),
    /// Parar de transmitir a quem já assiste.
    TirarDaPlateia(String),
    /// Muda o código da nossa sala e só conta o novo a quem fica.
    Expulsar(String),
    /// Quem pode entrar na nossa sala.
    Regras(Regras),
    /// Vale a partir da próxima sala em que se entrar.
    Identidade(Arc<Identidade>),
    Sair,
}

#[derive(Clone, Default, Debug)]
pub struct Pessoa {
    pub id: String,
    pub nome: String,
    /// A imagem do avatar está em `Painel::avatares`.
    pub rosto: Rosto,
    /// Assiste à nossa transmissão.
    pub assistindo: bool,
    /// Ids de quem transmite para ela.
    pub vendo: Vec<String>,
    pub medicao: Medicao,
    /// Quem ela é, provado por assinatura. Vazio nas versões 1.x.
    pub pessoa: String,
    /// Como se guarda em `Config::pessoas`.
    pub chave: String,
    /// Não deixamos que nos assista.
    pub recusada: bool,
    /// Recebe de nós a versão leve.
    pub leve: bool,
}

/// Alguém esperando uma resposta nossa.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Pedido {
    pub id: String,
    pub nome: String,
    pub rosto: Rosto,
    pub pessoa: String,
    pub chave: String,
    /// Para entrar na nossa sala; senão, para nos assistir.
    pub entrar: bool,
}

/// Transmissão de outra pessoa da sala, como a tela a mostra.
#[derive(Clone, Default, Debug)]
pub struct Transmissao {
    pub id: String,
    pub quem: String,
    pub rosto: Rosto,
    pub app: String,
    /// Quem transmite pausou.
    pub pausada: bool,
    pub vendo: bool,
    /// Quem transmite ainda não respondeu se deixa.
    pub esperando: bool,
    pub ligada: bool,
    pub imagem: Option<Arc<Imagem>>,
    pub medidor: Option<Arc<Medidor>>,
    pub volume: f64,
    /// Como se guarda quem transmite; veja `chave_de`.
    pub chave: String,
    pub mudo: bool,
    pub problema: Option<String>,
    /// Quantas vezes já se tentou conectar, enquanto não conecta.
    pub tentativa: u32,
    /// Quem transmite deixa rabiscar na tela dele.
    pub rabiscavel: bool,
    pub riscos: Lousa,
    /// Quem transmite oferece a versão leve, e se a pedimos.
    pub tem_leve: bool,
    pub leve: bool,
}

/// O que aconteceu com o último pedido de clipe.
#[derive(Clone, Debug)]
pub struct Clipe {
    pub quando: Instant,
    pub salvo: Result<PathBuf, String>,
}

/// A sala em que estamos.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Onde {
    pub segredo: String,
    pub com_senha: bool,
    /// Criada por nós.
    pub minha: bool,
    pub nome: String,
    /// Há gente falando, mas com outra senha.
    pub senha_errada: bool,
    /// Foto e cor da sala, de quem a criou, e de quando são (`Guardada::cara`).
    pub rosto: Rosto,
    pub cara: u64,
    /// Veja `Guardada::dono`.
    pub dono: String,
    pub regras: Regras,
    /// Sala fechada em que ainda não nos aprovaram.
    pub do_lado_de_fora: bool,
}

#[derive(Clone, Default, Debug)]
pub struct Painel {
    /// A nossa identidade.
    pub eu: String,
    pub pedidos: Vec<Pedido>,
    /// Código novo da sala em que estamos: é só passar para ela.
    pub codigo_novo: Option<String>,
    /// Vazio até a pessoa escolher uma.
    pub sala: Option<Onde>,
    pub transmissoes: Vec<Transmissao>,
    /// A nossa própria, enquanto quisermos vê-la.
    pub minha: Option<Transmissao>,
    pub no_ar: Option<Janela>,
    /// Minimizada: vai ao ar quando a pessoa voltar para ela.
    pub esperando: Option<Janela>,
    pub com_audio: bool,
    /// Imagem parada e sem som, por escolha nossa.
    pub pausada: bool,
    /// Os rabiscos dos outros na nossa tela.
    pub riscos: Lousa,
    pub clipe: Option<Clipe>,
    pub pessoas: Vec<Pessoa>,
    /// Os que já chegaram, pelo hash.
    pub avatares: HashMap<String, Arc<Retrato>>,
    pub kbps: u32,
    pub fps: f32,
    pub sinal_ok: bool,
    pub aviso: Option<String>,
}

struct Presente {
    /// De quando é o último pedido dele; veja `passou`.
    hora: u64,
    nome: String,
    rosto: Rosto,
    vendo: Vec<String>,
    /// A mesma cópia do app volta com outro id, mas com este igual. Vazio antes da 1.0.
    copia: String,
    pessoa: String,
    visto: Instant,
    conexao: Option<Arc<Espectador>>,
    sessao: u64,
    desde: Instant,
    ligado: bool,
    insistencia: Insistencia,
    /// Pediu para ver a nossa transmissão.
    quer: bool,
    /// Versões anteriores à 0.3 não escolhem: assistem a quem os atender.
    antigo: bool,
    /// Quantos rabiscos mandou neste segundo.
    ritmo: (Instant, u32),
    /// Pediu a versão leve; sem pedir, a conexão decide.
    pediu_leve: bool,
    juiz: Juiz,
}

/// Tentativas seguidas de ligar duas pessoas, até conectar ou alguém desistir.
/// O registro conta como terminou: é o que diz se insistir resolve um bloqueio.
struct Insistencia {
    quem: String,
    comeco: Instant,
    vezes: u32,
}

impl Insistencia {
    fn nova(quem: String) -> Self {
        Self { quem, comeco: Instant::now(), vezes: 0 }
    }

    fn tentou(&mut self) {
        if self.vezes == 0 {
            self.comeco = Instant::now();
        }
        self.vezes += 1;
        if self.vezes > 1 {
            anotar!("{}: tentativa {}", self.quem, self.vezes);
        }
    }

    fn terminou(&mut self, como: &str) -> Option<String> {
        let n = std::mem::take(&mut self.vezes);
        let t = (n > 0).then(|| format!("{}: {como} {n} tentativa{}, em {:.0} s", self.quem, if n == 1 { "" } else { "s" }, self.comeco.elapsed().as_secs_f32()))?;
        anotar!("{t}");
        Some(t)
    }
}

/// Saiu da sala, a transmissão acabou ou a pessoa sumiu no meio.
impl Drop for Insistencia {
    fn drop(&mut self) {
        self.terminou("interrompida, sem conectar, depois de");
    }
}

/// Outro app na sala, transmitindo ou não.
struct Outro {
    /// De quando é o último anúncio dele; veja `passou`.
    hora: u64,
    nome: String,
    rosto: Rosto,
    /// Hash da foto da sala que ele anuncia.
    cara: String,
    copia: String,
    pessoa: String,
    esperando: bool,
    no_ar: Option<String>,
    pausada: bool,
    chegou: Instant,
    visto: Instant,
    stun: String,
    turn: String,
    /// `None` até a pessoa escolher.
    escolha: Option<bool>,
    recepcao: Option<Arc<Recepcao>>,
    sessao: u64,
    ligada: bool,
    pedido: Instant,
    volume: f64,
    mudo: bool,
    problema: Option<String>,
    insistencia: Insistencia,
    /// Falhou depressa demais: o próximo pedido espera o segundo virar.
    pedir_ja: bool,
    /// Número do último quadro e quando ele chegou.
    quadro: (u64, Instant),
    /// Quadros já contados no registro.
    resumido: u64,
    rabiscavel: bool,
    riscos: Lousa,
    tem_leve: bool,
    leve: bool,
}

impl Outro {
    fn ganho(&self) -> f64 {
        if self.mudo { 0.0 } else { self.volume }
    }
}

/// Texto vindo de outra pessoa, pronto para mostrar. Sem os caracteres
/// invisíveis que invertem a escrita e fariam um nome passar por outro.
fn limpo(v: &Value, max: usize) -> String {
    v.as_str().unwrap_or("").chars().filter(|c| !c.is_control() && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')).take(max).collect::<String>().trim().to_string()
}

/// Encoders deslocam os carimbos (o NVENC soma 1000 h) e compensam no segmento,
/// que não atravessa para outro pipeline. Aqui o tempo vira absoluto.
pub fn em_tempo_corrido(s: gst::Sample) -> Option<gst::Sample> {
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

/// O que se sabe de um id da sala, transmita ele ou não.
#[derive(Default)]
struct Ficha {
    pessoa: String,
    copia: String,
    /// Para falar só com ele.
    dh: String,
    par: Option<Par>,
}

const FICHAS_MAX: usize = 256;
/// Tempo entre respostas a quem insiste e não vai ser atendido.
const RESPONDER: Duration = Duration::from_secs(4);
/// Quem pede para entrar repete o pedido a cada poucos segundos; sem ele, desistiu.
const BATENDO: Duration = Duration::from_secs(40);
const PEDIDOS_DE_GENTE_MAX: usize = 20;

/// Tempo sem notícias até considerar que alguém saiu.
const AUSENCIA: Duration = Duration::from_secs(35);
/// Dois "oi" perdidos: basta quando há outra pessoa com o mesmo nome.
const CALADO: Duration = Duration::from_secs(20);
/// Teto de pessoas na sala; o de conexões por transmissão está nos ajustes.
const PRESENTES_MAX: usize = 64;

/// Quem desenha manda uns dez pedaços por segundo; o resto é abuso.
const RISCOS_POR_SEGUNDO: u32 = 40;

/// Identifica a nossa própria transmissão na tela.
pub const MINHA: &str = "minha";
/// Como aparece quem não escreveu o nome.
const SEM_NOME: &str = "Alguém";

/// Tempo entre pedidos do mesmo avatar, e entre envios dele: a resposta vai para a
/// sala toda, então uma serve a todos que o pediram juntos.
const BLOQUEIO: &str = "a rede de um de vocês bloqueou a conexão direta";
/// Uma conexão direta que dá certo leva poucos segundos. Passado isto, vale mais
/// recomeçar com portas novas do que esperar a rede desistir.
const PRAZO: Duration = Duration::from_secs(15);
const PEDIR_AVATAR: Duration = Duration::from_secs(6);
const ENVIAR_AVATAR: Duration = Duration::from_secs(4);
/// Uma sala cheia não se pede de uma vez.
const PEDIDOS_MAX: usize = 8;

pub type Plateia = Arc<RwLock<Vec<Arc<Espectador>>>>;
type Reflexo = Arc<RwLock<Option<Arc<Espelho>>>>;

const CAMERA_OCUPADA: &str = "a câmera parou ou não abriu; veja se ela está ligada e se outro programa a está usando";

struct Captura {
    pipeline: gst::Pipeline,
    encoder: Option<gst::Element>,
    saida: gst_app::AppSink,
    parar: Arc<AtomicBool>,
    quadros: Arc<AtomicU64>,
    gravador: Arc<Gravador>,
    /// Da captura ao envio, em microssegundos.
    demora: Arc<AtomicU64>,
    tamanho: Arc<Tamanho>,
    q: Qualidade,
    kbps: u32,
}

impl Captura {
    fn nova(j: &Janela, q: Qualidade, n: u64, relogio: &gst::Clock, base: gst::ClockTime, plateia: &Plateia, reflexo: &Reflexo, mesa: &Arc<Mesa>, tx: &Sender<Evento>) -> Result<Self> {
        let pipeline = gst::Pipeline::new();
        pipeline.use_clock(Some(relogio));
        pipeline.set_start_time(gst::ClockTime::NONE);
        pipeline.set_base_time(base);
        let parar = Arc::new(AtomicBool::new(false));
        let quadros = Arc::new(AtomicU64::new(0));
        let demora = Arc::new(AtomicU64::new(0));
        let tamanho = Arc::new(Tamanho::default());
        let gravador = Arc::new(Gravador::default());

        let t = tx.clone();
        let teste = j.id == plataforma::TESTE;
        let vb = if teste {
            plataforma::video_de_teste(q, mesa)?
        } else if j.e_camera() {
            plataforma::montar_camera(j, q)?
        } else {
            plataforma::montar_video(j, q, mesa, parar.clone(), move |m| {
                let _ = t.send(Evento::Fim(n, m));
            })?
        };
        let encoder = vb.by_name("enc");
        if let Some(p) = encoder.as_ref().and_then(|e| e.static_pad("sink")) {
            congelar_na_pausa(&p, mesa);
        }
        let parse = gst::ElementFactory::make("h264parse").build()?;
        let (dm, rl, gv, tm) = (demora.clone(), relogio.clone(), gravador.clone(), tamanho.clone());
        let (pl, rf, qd, t) = (plateia.clone(), reflexo.clone(), quadros.clone(), tx.clone());
        let saida = gst_app::AppSink::builder()
            .sync(false)
            .caps(&gst::Caps::builder("video/x-h264").field("stream-format", "byte-stream").field("alignment", "au").build())
            .callbacks(
                gst_app::AppSinkCallbacks::builder()
                    .new_sample(move |s| {
                        let s = s.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                        let Some(s) = em_tempo_corrido(s) else { return Ok(gst::FlowSuccess::Ok) };
                        qd.fetch_add(1, Ordering::Relaxed);
                        if let Some((l, a)) = s.caps().and_then(|c| c.structure(0)).and_then(|s| Some((s.get::<i32>("width").ok()?, s.get::<i32>("height").ok()?))) {
                            tm.guardar(l as u32, a as u32);
                        }
                        medir_demora(&dm, &s, &rl, base);
                        let mut falta = gv.video(&s);
                        for e in pl.read().unwrap().iter() {
                            falta |= !e.enviar_video(Faixa::Cheia, &s);
                        }
                        if let Some(e) = &*rf.read().unwrap() {
                            falta |= !e.enviar(&s);
                        }
                        if falta {
                            let _ = t.send(Evento::QuadroChave(Faixa::Cheia));
                        }
                        Ok(gst::FlowSuccess::Ok)
                    })
                    .build(),
            )
            .build();
        pipeline.add_many([vb.upcast_ref(), &parse, saida.upcast_ref::<gst::Element>()])?;
        gst::Element::link_many([vb.upcast_ref(), &parse, saida.upcast_ref::<gst::Element>()])?;

        // O som vem sempre da mesa, que decide o que entra nele.
        let ab = gst::parse::bin_from_description(&format!("{} ! {}", plataforma::SOM, plataforma::OPUS), true)?;
        let (pl, gv) = (plateia.clone(), gravador.clone());
        let sink = gst_app::AppSink::builder()
            .sync(false)
            .async_(false)
            .callbacks(
                gst_app::AppSinkCallbacks::builder()
                    .new_sample(move |s| {
                        let s = s.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                        let Some(s) = em_tempo_corrido(s) else { return Ok(gst::FlowSuccess::Ok) };
                        gv.audio(&s);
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
        mesa.misturar(ab.by_name("som").unwrap().downcast().unwrap(), parar.clone())?;

        let t = tx.clone();
        let camera = j.e_camera();
        pipeline.bus().unwrap().set_sync_handler(move |_, m| {
            if let gst::MessageView::Error(e) = m.view() {
                anotar!("gstreamer: {} ({:?})", e.error(), e.debug());
                let motivo = if camera { CAMERA_OCUPADA.to_string() } else { format!("falha na captura: {}", e.error()) };
                let _ = t.send(Evento::Fim(n, motivo));
            }
            gst::BusSyncReply::Drop
        });
        let c = Self { pipeline, encoder, saida, parar, quadros, gravador, demora, tamanho, q, kbps: q.kbps };
        c.pipeline.set_state(gst::State::Playing).map_err(|_| anyhow!(if camera { CAMERA_OCUPADA } else { "não foi possível iniciar a captura" }))?;
        Ok(c)
    }

    fn pedir_chave(&self) {
        self.saida.send_event(gst_video::UpstreamForceKeyUnitEvent::builder().all_headers(true).build());
    }

    fn ajustar(&mut self, kbps: u32) {
        let Some(e) = &self.encoder else { return };
        if kbps != self.kbps && ajustar_encoder(e, kbps, self.q.fps) {
            self.kbps = kbps;
        }
    }
}

/// Muda o bitrate com o codificador correndo; falso se ele não deixa.
pub fn ajustar_encoder(e: &gst::Element, kbps: u32, fps: u32) -> bool {
    if e.find_property("bitrate").is_none() {
        return false;
    }
    // O openh264enc é o único que mede em bits por segundo.
    let unidade = if e.factory().is_some_and(|f| f.name() == "openh264enc") { 1000 } else { 1 };
    e.set_property("bitrate", kbps * unidade);
    if e.find_property("vbv-buffer-size").is_some() {
        e.set_property("vbv-buffer-size", kbps * 5 / 2 / fps);
    }
    true
}

/// Média da captura ao envio, em microssegundos.
pub fn medir_demora(media: &AtomicU64, s: &gst::Sample, relogio: &gst::Clock, base: gst::ClockTime) {
    if let Some(d) = s.buffer().and_then(|b| b.pts()).and_then(|p| relogio.time().checked_sub(base + p)) {
        let antes = media.load(Ordering::Relaxed);
        media.store(if antes == 0 { d.useconds() } else { (antes * 15 + d.useconds()) / 16 }, Ordering::Relaxed);
    }
}

/// Na pausa, todo quadro vira o primeiro dela. O codificador continua correndo,
/// então quem entra nesse meio-tempo também recebe a imagem parada.
fn congelar_na_pausa(entrada: &gst::Pad, mesa: &Arc<Mesa>) {
    let (mesa, preso) = (mesa.clone(), Mutex::new(None::<(gst::Buffer, Option<gst::Caps>)>));
    // Captura remontada no meio da pausa: até o primeiro quadro seria novidade.
    let fechada = AtomicBool::new(mesa.pausada());
    entrada.add_probe(gst::PadProbeType::BUFFER, move |pad, i| {
        let mut preso = preso.lock().unwrap();
        if !mesa.pausada() {
            *preso = None;
            fechada.store(false, Ordering::Relaxed);
            return gst::PadProbeReturn::Ok;
        }
        if fechada.load(Ordering::Relaxed) {
            return descartar(i);
        }
        let Some(b) = i.buffer_mut() else { return gst::PadProbeReturn::Ok };
        let caps = pad.current_caps();
        match &*preso {
            None => *preso = Some((b.clone(), caps)),
            Some((p, c)) if *c == caps => {
                let mut n = p.copy();
                let r = n.make_mut();
                r.set_pts(b.pts());
                r.set_dts(b.dts());
                r.set_duration(b.duration());
                *b = n;
            }
            // A janela mudou de tamanho: a imagem guardada não serve mais, e a
            // nova não pode aparecer. Quem assiste fica com a última.
            Some(_) => return descartar(i),
        }
        gst::PadProbeReturn::Ok
    });
}

/// `Drop` faria o GStreamer 1.24, o do AppImage, reclamar a cada quadro.
fn descartar(i: &mut gst::PadProbeInfo) -> gst::PadProbeReturn {
    i.data = None;
    gst::PadProbeReturn::Handled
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
    pub mesa: Arc<Mesa>,
    fio: Option<std::thread::JoinHandle<()>>,
}

impl Sala {
    /// Para a tela redesenhar: `avisar` é chamado quando algo muda, e `ha_quadro`, a cada
    /// quadro recebido, com a transmissão de que ele é.
    pub fn abrir(cfg: Config, primeira: Option<Destino>, avisar: Arc<dyn Fn() + Send + Sync>, ha_quadro: Arc<dyn Fn(&str) + Send + Sync>) -> Result<Self> {
        let (tx, rx) = channel();
        let painel = Arc::new(Mutex::new(Painel::default()));
        plataforma::CURSOR.store(cfg.cursor, Ordering::Relaxed);
        crate::aba::LIGADO.store(cfg.som_da_aba, Ordering::Relaxed);
        crate::nivelador::LIGADO.store(cfg.nivelar, Ordering::Relaxed);
        clipe::LIGADO.store(cfg.clipes, Ordering::Relaxed);
        crate::endereco::vigiar(&cfg.stun);
        if let Some(d) = primeira {
            tx.send(Evento::Entrar(d))?;
        }
        let mesa = Arc::new(Mesa::default());
        mesa.canto.mudar_lugar(cfg.canto);
        mesa.mudar(|e| e.microfone = cfg.microfone.clone());
        mesa.mudar_volume(&Fonte::Microfone(cfg.microfone.clone()), cfg.microfone_volume as f32 / 100.0);
        // Os testes não mexem na identidade da pessoa.
        let eu = if cfg!(test) { Identidade::passageira() } else { Identidade::carregar(&crate::config::arquivo_da_identidade()) };
        let (t, p, m) = (tx.clone(), painel.clone(), mesa.clone());
        let fio = std::thread::Builder::new().name("sala".into()).spawn(move || Motor::novo(cfg, Sinal::mudo(Sessao::nova(eu.clone())), t, p, m, avisar, ha_quadro).rodar(rx))?;
        Ok(Self { tx, painel, mesa, fio: Some(fio) })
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

fn agora_unix() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Dois brokers entregam em ritmos diferentes: uma mensagem de estado que ficou para
/// trás não pode desfazer a mais nova da mesma pessoa. Até a 1.2.1 não havia hora.
fn passou(v: &Value, ultima: u64) -> bool {
    v["h"].as_u64().is_some_and(|h| h < ultima)
}

fn ligar_sinal(d: &Destino, entrada: u64, sessao: Arc<Sessao>, tx: &Sender<Evento>) -> Result<Sinal> {
    let t = Mutex::new(tx.clone());
    Sinal::novo(&d.segredo, &d.senha, &d.brokers, sessao, move |d, v| {
        let _ = t.lock().unwrap().send(Evento::Sinal(entrada, d, v));
    })
}

/// De quem já ouvimos algo nesta sala.
#[derive(Default)]
struct Ouvidos {
    /// Quem criou a sala, ou alguém que já o ouviu.
    dono: bool,
    gente: bool,
    /// Desde quando falam com outra senha.
    estranhos: Option<Instant>,
    /// Quem criou a sala acabou de mudar a senha.
    trocou: bool,
}

/// Quem erra a senha pode falar antes de quem tem a certa: espera-se um pouco para dizer
/// que a errada é a nossa. A página espera o mesmo tanto.
const DUVIDA: Duration = Duration::from_secs(2);

/// Uma janela minimizada que se pediu para transmitir.
struct Espera {
    janela: Janela,
    q: Qualidade,
    desde: Instant,
    /// Já reapareceu na última olhada; um jogo leva um instante até o tamanho certo.
    voltou: bool,
}

/// Depois disto, começar sozinho seria uma surpresa.
const ESPERA_MAX: Duration = Duration::from_secs(300);

struct Motor {
    identidade: Arc<Identidade>,
    fichas: HashMap<String, Ficha>,
    /// Ids de quem bloqueamos, nesta sala.
    barrados: HashSet<String>,
    /// Chaves de quem pode nos assistir, por resposta nossa, enquanto o app estiver aberto.
    decididos: HashMap<String, bool>,
    respondidos: HashMap<String, Instant>,
    /// Quem pediu para entrar na sala fechada, e quando pediu pela última vez.
    batendo: HashMap<String, Instant>,
    /// As regras da sala com a assinatura de quem a criou, para repassar.
    regra: Value,
    /// Código novo, quem não pode sabê-lo e quantas vezes ainda contá-lo.
    expulsao: Option<(String, String, u8)>,
    /// A quem assistíamos quando a sala trocou de código.
    reatar: HashSet<String>,
    espera: Option<Espera>,
    minimizada: fn(&Janela) -> bool,
    /// Segundos em que o último anúncio ainda se repete; veja `anunciar_mudanca`.
    ecos: u8,
    ouvidos: Ouvidos,
    cfg: Config,
    /// Como os outros nos identificam nesta sala.
    eu: String,
    /// Muda a cada troca de sala; mensagens atrasadas da anterior são ignoradas.
    entrada: u64,
    outros: HashMap<String, Outro>,
    /// Sumiram enquanto assistíamos. Se voltarem no ar, a escolha ainda vale.
    saudades: HashSet<String>,
    sessoes: u64,
    ultimo_oi: Instant,
    avisar: Arc<dyn Fn() + Send + Sync>,
    ha_quadro: Arc<dyn Fn(&str) + Send + Sync>,
    sinal: Sinal,
    tx: Sender<Evento>,
    painel: Arc<Mutex<Painel>>,
    mesa: Arc<Mesa>,
    /// O último que foi ao ar, para o atalho de transmitir.
    ultima: Option<(Janela, Qualidade)>,
    presentes: HashMap<String, Presente>,
    plateia: Plateia,
    reflexo: Reflexo,
    ver_minha: bool,
    captura: Option<Captura>,
    /// Só existe com a opção ligada e algo no ar.
    camada: Option<Camada>,
    riscos: Lousa,
    regulador: Regulador,
    /// Só existe enquanto alguém a assiste.
    leve: Option<Leve>,
    /// Não funcionou nesta transmissão: não insiste.
    leve_falhou: bool,
    regulador_leve: Regulador,
    geracao: u64,
    relogio: gst::Clock,
    base: gst::ClockTime,
    /// De cada `Faixa`.
    quer_chave: [bool; 2],
    ultima_chave: [Instant; 2],
    ultimo_resumo: Instant,
    ultima_rede: Instant,
    tocar: fn(Aviso),
    /// Quem já foi anunciado como vendo a nossa transmissão, e quando a viu por último.
    na_plateia: HashMap<String, Instant>,
    /// Quem já sabemos que transmite. Sobrevive a uma queda do nosso sinal.
    ao_vivo: HashSet<String>,
    /// Quando o sinal desta sala se ligou.
    na_sala: Option<Instant>,
    /// Quem saiu há pouco. Uma mensagem atrasada por outro broker não o traz de volta.
    partiram: HashMap<String, Instant>,
    copia: String,
    meu_avatar: Option<Arc<Retrato>>,
    /// Os de quem está na sala, pelo hash.
    avatares: HashMap<String, Arc<Retrato>>,
    avatares_pedidos: HashMap<String, Instant>,
    avatares_enviados: HashMap<String, Instant>,
    /// Quem a nossa transmissão disse por último que assiste a ela.
    plateia_dita: Value,
}

impl Motor {
    fn novo(cfg: Config, sinal: Sinal, tx: Sender<Evento>, painel: Arc<Mutex<Painel>>, mesa: Arc<Mesa>, avisar: Arc<dyn Fn() + Send + Sync>, ha_quadro: Arc<dyn Fn(&str) + Send + Sync>) -> Self {
        let relogio = gst::SystemClock::obtain();
        let base = relogio.time();
        let riscos = Lousa::default();
        riscos.lock().unwrap().dura = Duration::from_secs(cfg.rabiscos_somem as u64);
        {
            let mut p = painel.lock().unwrap();
            (p.riscos, p.eu) = (riscos.clone(), sinal.sessao.identidade.pessoa.clone());
        }
        let meu_avatar = Some(&cfg.avatar).filter(|a| !a.is_empty()).and_then(|a| Retrato::de_base64(a).ok()).map(Arc::new);
        Self {
            regulador: Regulador::novo(cfg.kbps),
            cfg,
            meu_avatar,
            avatares: HashMap::new(),
            avatares_pedidos: HashMap::new(),
            avatares_enviados: HashMap::new(),
            plateia_dita: json!([]),
            identidade: sinal.sessao.identidade.clone(),
            eu: sinal.sessao.id.clone(),
            fichas: HashMap::new(),
            barrados: HashSet::new(),
            decididos: HashMap::new(),
            respondidos: HashMap::new(),
            batendo: HashMap::new(),
            regra: Value::Null,
            expulsao: None,
            reatar: HashSet::new(),
            partiram: HashMap::new(),
            ecos: 0,
            ouvidos: Default::default(),
            copia: String::new(),
            entrada: 0,
            outros: HashMap::new(),
            saudades: Default::default(),
            sessoes: 0,
            ultimo_oi: Instant::now(),
            avisar,
            ha_quadro,
            sinal,
            tx,
            painel,
            mesa,
            ultima: None,
            presentes: HashMap::new(),
            plateia: Default::default(),
            reflexo: Default::default(),
            ver_minha: false,
            captura: None,
            camada: None,
            riscos,
            geracao: 0,
            relogio,
            base,
            quer_chave: [false; 2],
            ultima_chave: [Instant::now(); 2],
            leve: None,
            leve_falhou: false,
            regulador_leve: Regulador::novo(0),
            ultimo_resumo: Instant::now(),
            ultima_rede: Instant::now(),
            tocar: crate::avisos::tocar,
            espera: None,
            minimizada: plataforma::minimizada,
            na_plateia: HashMap::new(),
            ao_vivo: HashSet::new(),
            na_sala: None,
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
            for f in [Faixa::Cheia, Faixa::Leve] {
                let i = f as usize;
                if !self.quer_chave[i] || self.ultima_chave[i].elapsed() <= Duration::from_millis(300) {
                    continue;
                }
                (self.quer_chave[i], self.ultima_chave[i]) = (false, Instant::now());
                match f {
                    Faixa::Cheia => self.captura.iter().for_each(Captura::pedir_chave),
                    Faixa::Leve => self.leve.iter().for_each(Leve::pedir_chave),
                }
            }
            if segundo.elapsed() >= Duration::from_secs(1) {
                let dt = segundo.elapsed().as_secs_f32();
                segundo = Instant::now();
                self.cada_segundo(dt);
            }
        }
        self.despedir();
        std::thread::sleep(Duration::from_millis(150));
    }

    fn tratar(&mut self, e: Evento) {
        match e {
            Evento::Sinal(n, _, _) if n != self.entrada => {}
            Evento::Sinal(_, d, v) => match (d, self.filtrar(v)) {
                (Direcao::AQuemTransmite, Some(v)) => self.de_quem_assiste(v),
                (Direcao::AQuemAssiste, Some(v)) => self.de_quem_transmite(v),
                _ => {}
            },
            Evento::Responder(id, v) => self.falar(&id, v),
            Evento::Pedir(de, v) => self.pedir(&de, v),
            Evento::Conexao(id, sessao, estado) => {
                let Some(p) = self.presentes.get_mut(&id).filter(|p| p.sessao == sessao) else { return };
                anotar!("enviando a {}: conexão {estado:?}", curto(&id));
                match estado {
                    Pc::Connected => {
                        p.ligado = true;
                        p.insistencia.terminou("conectou com");
                        self.quer_chave = [true; 2];
                    }
                    Pc::Failed | Pc::Closed => self.soltar(&id),
                    _ => {}
                }
            }
            Evento::Recebendo(de, sessao, estado) => {
                let Some(o) = self.outros.get_mut(&de).filter(|o| o.sessao == sessao) else { return };
                anotar!("recebendo de {}: conexão {estado:?}", curto(&de));
                match estado {
                    Pc::Connected => {
                        o.ligada = true;
                        o.problema = None;
                        o.insistencia.terminou("conectou com");
                    }
                    Pc::Failed => self.receber_de_novo(&de, BLOQUEIO.into()),
                    _ => {}
                }
                self.mostrar_transmissoes();
            }
            Evento::FalhaAoReceber(de, sessao, motivo) => {
                if self.outros.get(&de).is_some_and(|o| o.sessao == sessao && o.recepcao.is_some()) {
                    self.receber_de_novo(&de, motivo);
                }
            }
            Evento::Nome(n) => {
                self.cfg.nome = n;
                self.oi();
                self.anunciar("");
            }
            Evento::Rosto(a, cor) => {
                (self.meu_avatar, self.cfg.cor) = (a, cor);
                self.oi();
                self.anunciar("");
            }
            Evento::Entrar(d) => {
                if let Err(e) = self.entrar(d) {
                    self.painel.lock().unwrap().aviso = Some(format!("{e:#}"));
                }
            }
            Evento::Assistir(de, sim) => {
                anotar!("{} ver {}", if sim { "escolheu" } else { "parou de" }, curto(&de));
                if let Some(o) = self.outros.get_mut(&de) {
                    o.escolha = Some(sim);
                    o.esperando = false;
                    o.problema = None;
                    o.pedido = Instant::now();
                    if !sim {
                        o.insistencia.terminou("cancelada pela pessoa depois de");
                        o.pedir_ja = false;
                        o.recepcao = None;
                        o.ligada = false;
                    }
                }
                self.oi();
                self.mostrar_transmissoes();
            }
            Evento::VerMinha(sim) => {
                self.ver_minha = sim;
                self.refletir();
            }
            Evento::MinhaFalhou(n, motivo) if n == self.geracao && self.ver_minha => match motivo {
                None => self.refletir(),
                Some(x) => {
                    *self.reflexo.write().unwrap() = None;
                    if let Some(m) = &mut self.painel.lock().unwrap().minha {
                        m.problema = Some(x);
                    }
                }
            },
            Evento::MinhaFalhou(..) => {}
            Evento::Volume(de, v) => {
                if let Some(o) = self.outros.get_mut(&de) {
                    o.volume = v.clamp(0.0, 3.0);
                    guardar_volume(&mut self.cfg.volumes, &chave_de(&o.pessoa, &o.copia), o.no_ar.as_deref().unwrap_or_default(), o.volume);
                    o.mudo = false;
                    if let Some(r) = &o.recepcao {
                        r.volume(o.ganho());
                    }
                }
                self.mostrar_transmissoes();
            }
            Evento::Mudo(de, sim) => {
                if let Some(o) = self.outros.get_mut(&de) {
                    o.mudo = sim;
                    if let Some(r) = &o.recepcao {
                        r.volume(o.ganho());
                    }
                }
                self.mostrar_transmissoes();
            }
            Evento::QuadroChave(f) => self.quer_chave[f as usize] = true,
            Evento::LeveFalhou(n, motivo) if n == self.geracao => {
                anotar!("qualidade leve falhou: {motivo}");
                self.leve_falhou = true;
                self.largar_leve();
                self.painel.lock().unwrap().aviso = Some("a segunda qualidade não funcionou neste computador; todos seguem na principal".into());
                self.anunciar_mudanca();
                (self.avisar)();
            }
            Evento::LeveFalhou(..) => {}
            Evento::OferecerLeve(sim) => {
                self.cfg.leve = sim;
                self.leve_falhou = false;
                if !sim {
                    self.largar_leve();
                }
                self.anunciar_mudanca();
            }
            Evento::PedirLeve(de, sim) => {
                if let Some(o) = self.outros.get_mut(&de) {
                    o.leve = sim;
                }
                self.oi();
                self.mostrar_transmissoes();
            }
            Evento::Fim(n, motivo) if n == self.geracao => {
                anotar!("transmissão encerrada: {motivo}");
                self.parar();
                self.painel.lock().unwrap().aviso = Some(motivo);
            }
            Evento::Fim(..) => {}
            Evento::Refazer => {
                let j = self.painel.lock().unwrap().no_ar.clone();
                if let (Some(j), Some(q)) = (j, self.captura.as_ref().map(|c| c.q)) {
                    self.transmitir(j, q);
                }
            }
            Evento::Transmitir(j, q) => self.transmitir(j, q),
            Evento::Parar => {
                self.desistir();
                self.parar();
            }
            Evento::Desistir => {
                self.desistir();
                (self.avisar)();
            }
            Evento::Atalho(a) => self.atalho(a),
            Evento::Rabiscos(quanto) => {
                self.cfg.rabiscos = quanto.is_some();
                if let Some(s) = quanto {
                    self.cfg.rabiscos_somem = s.clamp(1, 60);
                    self.riscos.lock().unwrap().dura = Duration::from_secs(self.cfg.rabiscos_somem as u64);
                }
                self.cuidar_da_camada();
                self.anunciar_mudanca();
                (self.avisar)();
            }
            Evento::LimparRabiscos => {
                self.riscos.lock().unwrap().limpar();
                self.falar("", json!({"t": "apaga"}));
                (self.avisar)();
            }
            Evento::Clipe(onde) => self.salvar_clipe(onde),
            Evento::ClipeDe(id) => self.clipe_de(&id, None),
            Evento::Pausar(sim) => {
                if self.captura.is_some() && self.mesa.pausada() != sim {
                    anotar!("{}", if sim { "transmissão pausada" } else { "transmissão retomada" });
                    self.mesa.pausar(sim);
                    self.painel.lock().unwrap().pausada = sim;
                    self.quer_chave = [true; 2];
                    self.anunciar_mudanca();
                    (self.avisar)();
                }
            }
            Evento::Renomear(nome) => {
                if let Some(o) = &mut self.painel.lock().unwrap().sala {
                    o.nome = nome;
                }
                self.anunciar_mudanca();
            }
            Evento::CaraDaSala(a, cor, quando) => {
                if let Some(o) = &mut self.painel.lock().unwrap().sala {
                    (o.rosto, o.cara) = (Rosto { avatar: a.as_ref().map(|a| a.hash.clone()).unwrap_or_default(), cor }, quando);
                }
                self.guardar_avatar(a);
                self.anunciar_mudanca();
            }
            Evento::SairDaSala => {
                self.desistir();
                self.parar();
                self.mudar_de_sala(Sinal::mudo(Sessao::nova(self.identidade.clone())), None);
            }
            Evento::Identidade(i) => {
                self.painel.lock().unwrap().eu = i.pessoa.clone();
                self.identidade = i;
            }
            Evento::Pessoas(quem, ve) => self.mudar_pessoas(quem, ve),
            Evento::Decidir(id, sim) => self.decidir(&id, sim),
            Evento::TirarDaPlateia(id) => self.recusar(&id),
            Evento::Expulsar(id) => self.expulsar(&id),
            Evento::Regras(r) => self.mudar_regras(r),
            Evento::Sair => {}
        }
    }

    fn atalho(&mut self, a: Acao) {
        match a {
            Acao::Pausar => self.tratar(Evento::Pausar(!self.mesa.pausada())),
            // Nunca liga o microfone: isso só se faz vendo o painel.
            Acao::Microfone => self.mesa.mudar(|e| e.mic_mudo = e.mic_ligado && !e.mic_mudo),
            Acao::Clipe => self.salvar_clipe(None),
            Acao::Transmitir if self.captura.is_some() => self.parar(),
            Acao::Transmitir if self.painel.lock().unwrap().sala.is_none() => self.painel.lock().unwrap().aviso = Some("Escolha uma sala antes de transmitir.".into()),
            Acao::Transmitir => match self.ultima.clone() {
                Some((j, q)) => self.transmitir(j, q),
                None => self.painel.lock().unwrap().aviso = Some("Para usar o atalho, transmita uma primeira vez escolhendo a janela ou a tela.".into()),
            },
        }
        (self.avisar)();
    }

    fn salvar_clipe(&mut self, onde: Option<PathBuf>) {
        let Some(c) = &self.captura else {
            // Sem transmitir, o que a pessoa vê é o que ela quer guardar.
            let vendo: Vec<String> = self.outros.iter().filter(|(_, o)| o.recepcao.is_some()).map(|(id, _)| id.clone()).collect();
            for id in &vendo {
                self.clipe_de(id, onde.clone());
            }
            if vendo.is_empty() {
                self.gravar_clipe(None, String::new(), None);
            }
            return;
        };
        let app = self.painel.lock().unwrap().no_ar.as_ref().map(|j| j.nome().to_string()).unwrap_or_default();
        self.gravar_clipe(Some(c.gravador.clone()), app, onde);
    }

    fn clipe_de(&self, id: &str, onde: Option<PathBuf>) {
        let Some(o) = self.outros.get(id) else { return };
        let nome = format!("{} {}", o.no_ar.as_deref().unwrap_or_default(), o.nome);
        self.gravar_clipe(o.recepcao.as_ref().map(|r| r.gravador.clone()), nome, onde);
    }

    fn gravar_clipe(&self, gravador: Option<Arc<Gravador>>, app: String, onde: Option<PathBuf>) {
        let (painel, avisar, tocar) = (self.painel.clone(), self.avisar.clone(), self.tocar);
        std::thread::spawn(move || {
            let salvar = || {
                let g = gravador.ok_or_else(|| anyhow!("transmita ou assista a alguém para ter o que salvar"))?;
                if !clipe::LIGADO.load(Ordering::Relaxed) {
                    return Err(anyhow!("ligue em Ajustes \"Guardar os últimos 30 segundos\""));
                }
                let p = onde.map_or_else(|| clipe::novo_arquivo(&app), Ok)?;
                let dura = g.salvar(&p)?;
                anotar!("clipe de {:.0} s salvo", dura.seconds_f32());
                Ok(p)
            };
            let salvo = salvar().map_err(|e| {
                anotar!("clipe: {e:#}");
                format!("{e:#}")
            });
            if salvo.is_ok() {
                tocar(Aviso::Clipe);
            }
            painel.lock().unwrap().clipe = Some(Clipe { quando: Instant::now(), salvo });
            avisar();
        });
    }

    /// Um jogo em tela cheia se minimiza quando se vem ao app clicar em
    /// "Transmitir". O que já estiver no ar continua até ele voltar.
    fn esperar(&mut self, janela: Janela, q: Qualidade) {
        anotar!("esperando {} voltar: a janela está minimizada", janela.nome());
        let mut p = self.painel.lock().unwrap();
        (p.esperando, p.aviso) = (Some(janela.clone()), None);
        self.espera = Some(Espera { janela, q, desde: Instant::now(), voltou: false });
    }

    fn desistir(&mut self) {
        self.espera = None;
        self.painel.lock().unwrap().esperando = None;
    }

    fn olhar_a_espera(&mut self) {
        let Some(e) = &mut self.espera else { return };
        let antes = std::mem::replace(&mut e.voltou, !(self.minimizada)(&e.janela));
        if antes && e.voltou {
            let (j, q) = (e.janela.clone(), e.q);
            self.transmitir(j, q);
        } else if e.desde.elapsed() > ESPERA_MAX {
            let nome = e.janela.nome().to_string();
            self.desistir();
            self.painel.lock().unwrap().aviso = Some(format!("{nome} ficou minimizado por muito tempo; quando for jogar, transmita de novo"));
        } else {
            return;
        }
        (self.avisar)();
    }

    fn transmitir(&mut self, j: Janela, q: Qualidade) {
        if (self.minimizada)(&j) {
            return self.esperar(j, q);
        }
        self.desistir();
        self.largar_leve();
        self.leve_falhou = false;
        let estava = self.captura.take().is_some();
        // Quem troca o que transmite quer que o novo apareça.
        if self.painel.lock().unwrap().no_ar.as_ref().is_some_and(|a| a.id != j.id) {
            self.mesa.pausar(false);
            self.painel.lock().unwrap().pausada = false;
        }
        if j.e_camera() {
            self.mesa.canto.desligar();
        }
        self.geracao += 1;
        self.regulador = Regulador::novo(q.kbps);
        self.regulador_leve = Regulador::novo(leve::qualidade(q).kbps);
        let r = Captura::nova(&j, q, self.geracao, &self.relogio, self.base, &self.plateia, &self.reflexo, &self.mesa, &self.tx);
        let mut p = self.painel.lock().unwrap();
        match r {
            Ok(c) => {
                self.mesa.no_ar(&j);
                self.ultima = Some((j.clone(), q));
                let com_audio = self.mesa.tem_som();
                let encoder = c.encoder.as_ref().and_then(|e| e.factory()).map(|f| f.name().to_string());
                anotar!("transmitindo {} ({}), {}p {} fps {} kbps, {}, som {com_audio}", j.nome(), if j.tela().is_some() { j.app.as_str() } else { "janela" }, q.altura_max, q.fps, q.kbps, encoder.unwrap_or_default());
                self.captura = Some(c);
                p.no_ar = Some(j.clone());
                p.com_audio = com_audio;
                p.aviso = None;
            }
            Err(e) => {
                anotar!("não foi possível transmitir {}: {e:#}", j.nome());
                self.mesa.fora_do_ar();
                p.no_ar = None;
                p.pausada = false;
                p.aviso = Some(format!("{e:#}"));
            }
        }
        drop(p);
        match (estava, self.captura.is_some()) {
            (false, true) => {
                self.na_plateia = self.presentes.iter().filter(|(_, p)| p.ligado).map(|(i, _)| (i.clone(), Instant::now())).collect();
                (self.tocar)(Aviso::Comecei);
            }
            (true, false) => (self.tocar)(Aviso::Encerrei),
            _ => {}
        }
        self.cuidar_da_camada();
        self.refletir();
        self.anunciar_mudanca();
        for id in self.presentes.keys().cloned().collect::<Vec<_>>() {
            self.atender(&id);
        }
    }

    fn parar(&mut self) {
        anotar!("transmissão parada");
        self.largar_leve();
        if self.captura.take().is_some() {
            (self.tocar)(Aviso::Encerrei);
        }
        self.mesa.fora_do_ar();
        {
            let mut p = self.painel.lock().unwrap();
            (p.no_ar, p.pausada) = (None, false);
        }
        self.cuidar_da_camada();
        self.refletir();
        self.anunciar_mudanca();
    }

    /// Todos voltam à principal no próximo quadro-chave dela.
    fn largar_leve(&mut self) {
        self.leve = None;
        for c in self.presentes.values().filter_map(|p| p.conexao.as_ref()) {
            c.mirar(Faixa::Cheia);
        }
        self.quer_chave[Faixa::Cheia as usize] = true;
    }

    fn oferece_leve(&self) -> bool {
        self.cfg.leve && !self.leve_falhou && self.captura.is_some()
    }

    /// Quem recebe qual, e as perdas de cada grupo. Quem começou a perder agora não
    /// conta contra os outros: em segundos ou passa, ou ele muda de grupo.
    fn repartir(&mut self) -> [f64; 2] {
        let (mut piores, mut usada, mut mudou) = ([0f64; 2], false, [false; 2]);
        let oferece = self.oferece_leve();
        for (id, p) in &mut self.presentes {
            let Some(c) = p.conexao.as_ref().filter(|_| p.ligado) else { continue };
            let perda = c.medicao.lock().unwrap().perda;
            let quer = oferece && (p.juiz.passo(perda) || p.pediu_leve);
            let alvo = if quer { Faixa::Leve } else { Faixa::Cheia };
            if c.mirar(alvo) {
                anotar!("enviando a {}: qualidade {alvo:?}{}", curto(id), if p.pediu_leve { ", a pedido" } else { "" });
                mudou[alvo as usize] = true;
            }
            let atual = c.faixa();
            usada |= quer || (atual == Faixa::Leve && self.leve.is_some());
            if atual == alvo && !(oferece && p.juiz.em_duvida()) {
                piores[atual as usize] = piores[atual as usize].max(perda);
            }
        }
        for (q, m) in self.quer_chave.iter_mut().zip(mudou) {
            *q |= m;
        }
        if !usada && self.leve.take().is_some() {
            anotar!("qualidade leve desligada: ninguém a assiste");
        }
        if let (true, None, Some(c)) = (usada, &self.leve, &self.captura) {
            let entrada = c.encoder.as_ref().and_then(|e| e.static_pad("sink"));
            match entrada.ok_or_else(|| anyhow!("sem codificador")).and_then(|e| Leve::nova(e, c.q, self.geracao, &self.relogio, self.base, &self.plateia, &self.tx)) {
                Ok(l) => {
                    self.leve = Some(l);
                    self.regulador_leve = Regulador::novo(leve::qualidade(c.q).kbps);
                }
                Err(e) => {
                    let _ = self.tx.send(Evento::LeveFalhou(self.geracao, format!("{e:#}")));
                }
            }
        }
        piores
    }

    /// A camada por cima da tela existe só enquanto se permite rabiscar e há o que
    /// transmitir.
    fn cuidar_da_camada(&mut self) {
        let alvo = self.painel.lock().unwrap().no_ar.clone().filter(|_| self.cfg.rabiscos);
        let (Some(j), Some(c)) = (alvo, &self.captura) else {
            self.camada = None;
            return self.riscos.lock().unwrap().limpar();
        };
        if self.camada.as_ref().is_none_or(|c| c.alvo != j.id) {
            self.riscos.lock().unwrap().limpar();
        }
        // A captura pode ser outra, com outro tamanho de vídeo.
        self.camada = Camada::abrir(&j, self.riscos.clone(), c.tamanho.clone());
    }

    /// De quem assiste: confere e repassa aos outros.
    fn receber_risco(&mut self, id: &str, v: &Value) {
        let deixa = self.cfg.rabiscos && self.captura.is_some();
        let Some(p) = self.presentes.get_mut(id).filter(|p| deixa && p.ligado) else { return };
        if p.ritmo.0.elapsed() > Duration::from_secs(1) {
            p.ritmo = (Instant::now(), 0);
        }
        p.ritmo.1 += 1;
        if p.ritmo.1 > RISCOS_POR_SEGUNDO {
            return;
        }
        let mut dito = json!({"t": v["t"], "q": id});
        if v["t"] == "apaga" {
            self.riscos.lock().unwrap().apagar(id, v);
            if let Some(r) = v["r"].as_array() {
                dito["r"] = r.iter().filter(|n| n.is_u64()).take(200).cloned().collect();
            }
        } else if self.riscos.lock().unwrap().receber(id, v) {
            for k in ["r", "k", "c", "g", "x"] {
                dito[k] = v[k].clone();
            }
        } else {
            return;
        }
        if self.presentes.values().filter(|p| p.ligado).count() > 1 {
            self.falar("", dito);
        }
        (self.avisar)();
    }

    /// Liga ou desliga a nossa própria imagem na tela, conforme a escolha.
    fn refletir(&mut self) {
        let app = self.painel.lock().unwrap().no_ar.as_ref().map(|j| j.nome().to_string());
        *self.reflexo.write().unwrap() = None;
        let minha = app.filter(|_| self.ver_minha && self.captura.is_some()).map(|app| {
            let (t, n) = (self.tx.clone(), self.geracao);
            let q = self.ha_quadro.clone();
            let avisar: Arc<dyn Fn() + Send + Sync> = Arc::new(move || q(MINHA));
            let e = Espelho::novo(&avisar, move |motivo| {
                let _ = t.send(Evento::MinhaFalhou(n, motivo));
            });
            let mut minha = Transmissao { id: MINHA.into(), quem: "Você".into(), app, vendo: true, ligada: true, riscos: self.riscos.clone(), ..Default::default() };
            match e {
                Ok(e) => {
                    minha.imagem = Some(e.imagem.clone());
                    *self.reflexo.write().unwrap() = Some(e);
                }
                Err(e) => minha.problema = Some(format!("{e:#}")),
            }
            minha
        });
        self.painel.lock().unwrap().minha = minha;
        (self.avisar)();
    }

    /// Os brokers não garantem entrega, e quem perdesse a mudança só a saberia no
    /// próximo "oi", até 8 s depois: ela se repete depois de 1 s e de 3 s.
    fn anunciar_mudanca(&mut self) {
        self.ecos = 3;
        self.anunciar("");
    }

    /// Só o nome do app vai para a sala; o título da janela pode ser íntimo.
    fn anunciar(&self, para: &str) {
        let (app, pausa, sala) = {
            let p = self.painel.lock().unwrap();
            (p.no_ar.as_ref().map(|j| j.nome().to_string()), p.pausada, p.sala.clone().unwrap_or_default())
        };
        let eu = self.meu_rosto();
        // A senha do servidor de repasse não é para a sala toda: quem assina a recebe
        // na oferta, que só ele lê.
        let turn = if self.presentes.get(para).is_some_and(|p| p.pessoa.is_empty()) { self.cfg.turn.as_str() } else { "" };
        let regra = if para.is_empty() { self.regra.clone() } else { Value::Null };
        self.falar(
            para,
            json!({"t": "sala", "v": 4, "dh": self.sinal.sessao.dh(), "regra": regra, "c": self.copia, "quem": self.nome(), "av": eu.avatar, "cor": eu.cor_em_texto(), "vendo": self.quem_me_ve(), "no_ar": app, "pausa": pausa, "leve": self.oferece_leve(), "nome_sala": sala.nome, "cara": {"av": sala.rosto.avatar, "cor": sala.rosto.cor_em_texto(), "v": sala.cara}, "rab": self.cfg.rabiscos.then_some(self.cfg.rabiscos_somem), "dono": sala.minha, "certa": sala.minha || self.ouvidos.dono, "gente": self.presentes.len(), "stun": crate::endereco::stun(&self.cfg.stun), "turn": turn}),
        );
    }

    fn nome(&self) -> &str {
        if self.cfg.nome.trim().is_empty() { SEM_NOME } else { self.cfg.nome.trim() }
    }

    fn meu_rosto(&self) -> Rosto {
        Rosto { avatar: self.meu_avatar.as_ref().map(|a| a.hash.clone()).unwrap_or_default(), cor: self.cfg.cor }
    }

    /// Para a página, que não ouve os pedidos dos outros. O app sabe por eles.
    fn quem_me_ve(&self) -> Value {
        let mut v: Vec<_> = self.presentes.iter().filter(|(_, p)| p.ligado && self.captura.is_some()).collect();
        v.sort_by_key(|(i, p)| (&p.nome, *i));
        v.into_iter().map(|(i, p)| json!({"id": i, "n": p.nome, "av": p.rosto.avatar, "cor": p.rosto.cor_em_texto()})).collect()
    }

    fn mandar_avatar(&mut self, v: &Value) {
        let h = Rosto::da_sala(v).avatar;
        let Some(a) = self.meu_avatar.as_ref().filter(|a| a.hash == h).or_else(|| self.avatares.get(&h)) else { return };
        if self.avatares_enviados.get(&h).is_some_and(|t| t.elapsed() < ENVIAR_AVATAR) {
            return;
        }
        self.falar("", json!({"t": "avatar", "av": h, "img": a.em_base64()}));
        self.avatares_enviados.insert(h, Instant::now());
    }

    /// Um que não precisa ser pedido a ninguém.
    fn guardar_avatar(&mut self, a: Option<Arc<Retrato>>) {
        if let Some(a) = a {
            self.avatares.insert(a.hash.clone(), a);
            self.painel.lock().unwrap().avatares = self.avatares.clone();
        }
    }

    fn avatar_da_sala(&self) -> String {
        self.painel.lock().unwrap().sala.as_ref().map(|o| o.rosto.avatar.clone()).unwrap_or_default()
    }

    fn avatar_em_uso(&self, h: &str) -> bool {
        self.avatar_da_sala() == h || self.presentes.values().map(|p| &p.rosto.avatar).chain(self.outros.values().map(|o| &o.rosto.avatar)).any(|a| a == h)
    }

    /// Só guarda o de quem está na sala, e só se a imagem for a que o hash diz.
    fn receber_avatar(&mut self, v: &Value) {
        let h = Rosto::da_sala(v).avatar;
        if h.is_empty() || self.avatares.contains_key(&h) || !self.avatar_em_uso(&h) {
            return;
        }
        match Retrato::de_base64(v["img"].as_str().unwrap_or_default()) {
            Ok(a) if a.hash == h => {
                self.avatares.insert(h, Arc::new(a));
                self.painel.lock().unwrap().avatares = self.avatares.clone();
                (self.avisar)();
            }
            Ok(_) => anotar!("avatar recusado: não é o anunciado"),
            Err(e) => anotar!("avatar recusado: {e:#}"),
        }
    }

    /// Pede os que faltam e esquece os de quem saiu.
    fn cuidar_dos_avatares(&mut self) {
        let antes = self.avatares.len();
        let usados: HashSet<String> = self.avatares.keys().filter(|h| self.avatar_em_uso(h)).cloned().collect();
        self.avatares.retain(|h, _| usados.contains(h));
        if self.avatares.len() != antes {
            self.painel.lock().unwrap().avatares = self.avatares.clone();
        }
        self.avatares_pedidos.retain(|_, t| t.elapsed() < PEDIR_AVATAR);
        self.avatares_enviados.retain(|_, t| t.elapsed() < ENVIAR_AVATAR);
        let todos = self.presentes.iter().map(|(i, p)| (i, &p.rosto.avatar)).chain(self.outros.iter().map(|(i, o)| (i, &o.rosto.avatar)));
        // O da sala se pede a quem o anuncia: pode não ser de ninguém presente.
        let da_sala = self.avatar_da_sala();
        let quem_tem: Vec<&String> = self.outros.iter().filter(|(_, o)| o.cara == da_sala).map(|(i, _)| i).collect();
        let da_sala = quem_tem.get(rand::random::<u32>() as usize % quem_tem.len().max(1)).map(|i| (*i, &da_sala));
        let faltam: HashMap<String, String> = todos.chain(da_sala).filter(|(_, h)| !h.is_empty() && !self.avatares.contains_key(*h) && !self.avatares_pedidos.contains_key(*h)).map(|(i, h)| (h.clone(), i.clone())).take(PEDIDOS_MAX).collect();
        for (h, dono) in faltam {
            self.falar(&dono, json!({"t": "avatar?", "av": h}));
            self.avatares_pedidos.insert(h, Instant::now());
        }
    }

    /// Endereços e senhas só interessam a quem vai se conectar. Quem usa a 1.x não tem
    /// como receber em particular, e com ele continua como era.
    fn selar(&self, id: &str, mut v: Value) -> Value {
        let Some(par) = self.fichas.get(id).and_then(|f| f.par.as_ref()).filter(|_| matches!(v["t"].as_str(), Some("oferta" | "resposta" | "ice" | "mudou"))) else { return v };
        if v["t"] == "oferta" {
            v["turn"] = json!(self.cfg.turn);
        }
        let mut fora = json!({"t": v["t"], "z": par.fechar(&v)});
        if v["s"].is_u64() {
            fora["s"] = v["s"].clone();
        }
        fora
    }

    fn falar(&self, para: &str, v: Value) {
        let mut v = self.selar(para, v);
        v["de"] = json!(self.eu);
        self.sinal.enviar(para, v);
    }

    /// `a` vazio fala com todos os que transmitem.
    fn pedir(&self, a: &str, v: Value) {
        let mut v = self.selar(a, v);
        v["d"] = json!(self.eu);
        if !a.is_empty() {
            v["a"] = json!(a);
        }
        self.sinal.pedir(v);
    }

    /// Avisa que estamos na sala e quais transmissões queremos receber.
    fn oi(&mut self) {
        self.ultimo_oi = Instant::now();
        let ver: Vec<&String> = self.outros.iter().filter(|(_, o)| o.escolha == Some(true)).map(|(i, _)| i).collect();
        let leve: Vec<&String> = self.outros.iter().filter(|(_, o)| o.leve && o.escolha == Some(true)).map(|(i, _)| i).collect();
        let eu = self.meu_rosto();
        self.pedir("", json!({"t": "oi", "nome": self.nome(), "av": eu.avatar, "cor": eu.cor_em_texto(), "ver": ver, "leve": leve, "c": self.copia, "dh": self.sinal.sessao.dh()}));
    }

    fn despedir(&self) {
        self.falar("", json!({"t": "fechou"}));
        self.pedir("", json!({"t": "tchau"}));
    }

    fn entrar(&mut self, d: Destino) -> Result<()> {
        crate::registro::esconder(&d.segredo, "<sala>");
        crate::registro::esconder(&d.senha, "<senha>");
        anotar!("entrando na sala {}{}", if d.minha { "própria" } else { "de um amigo" }, if d.senha.is_empty() { "" } else { ", com senha" });
        let sinal = ligar_sinal(&d, self.entrada + 1, Sessao::nova(self.identidade.clone()), &self.tx)?;
        if d.minha && self.painel.lock().unwrap().sala.as_ref().is_some_and(|o| o.segredo == d.segredo) {
            // Ainda com a antiga, para quem ficou saber que precisa da nova.
            self.falar("", json!({"t": "senha"}));
        }
        let avatar = Some(&d.avatar).filter(|a| !a.is_empty()).and_then(|a| Retrato::de_base64(a).ok()).map(Arc::new);
        self.mudar_de_sala(sinal, Some(Onde { com_senha: !d.senha.is_empty(), segredo: d.segredo, minha: d.minha, nome: d.nome, senha_errada: false, rosto: Rosto { avatar: avatar.as_ref().map(|a| a.hash.clone()).unwrap_or_default(), cor: d.cor }, cara: d.cara, dono: if d.minha { self.identidade.pessoa.clone() } else { d.dono }, regras: d.regras, do_lado_de_fora: false }));
        self.assinar_regras();
        self.ver_se_entramos();
        self.guardar_avatar(avatar);
        Ok(())
    }

    /// A nossa transmissão continua no ar, agora para a outra sala.
    fn mudar_de_sala(&mut self, sinal: Sinal, onde: Option<Onde>) {
        self.despedir();
        self.entrada += 1;
        if self.painel.lock().unwrap().codigo_novo.take().is_some() {
            self.reatar = self.outros.values().filter(|o| o.escolha == Some(true) && !o.pessoa.is_empty()).map(|o| o.pessoa.clone()).collect();
        } else {
            self.reatar.clear();
        }
        self.eu = sinal.sessao.id.clone();
        self.sinal = sinal;
        self.fichas.clear();
        self.barrados.clear();
        self.respondidos.clear();
        self.batendo.clear();
        self.regra = Value::Null;
        self.expulsao = None;
        self.copia = onde.as_ref().map(|o| copia_na_sala(&self.cfg.copia, &o.segredo)).unwrap_or_default();
        self.partiram.clear();
        self.presentes.clear();
        self.outros.clear();
        self.na_plateia.clear();
        self.ao_vivo.clear();
        self.ouvidos = Default::default();
        self.na_sala = None;
        self.saudades.clear();
        self.avatares.clear();
        self.avatares_pedidos.clear();
        self.avatares_enviados.clear();
        self.atualizar_plateia();
        let mut p = self.painel.lock().unwrap();
        p.sala = onde;
        p.pessoas.clear();
        p.pedidos.clear();
        p.avatares.clear();
        p.aviso = None;
        p.sinal_ok = false;
        drop(p);
        self.mostrar_transmissoes();
    }

    /// Por aqui passa tudo o que os outros mandam: quem está bloqueado, ou de fora de
    /// uma sala fechada, não chega a lugar nenhum.
    fn filtrar(&mut self, mut v: Value) -> Option<Value> {
        let id = limpo(v.get("d").or(v.get("de")).unwrap_or(&Value::Null), 65);
        // Os avisos do próprio sinal não têm número; os de fora sempre têm.
        if id.is_empty() {
            return v["i"].is_null().then_some(v);
        }
        if id == self.eu || id.len() > 64 || self.partiram.contains_key(&id) {
            return None;
        }
        let (tipo, pessoa) = (v["t"].as_str().unwrap_or_default().to_string(), limpo(&v[PESSOA], 64));
        if matches!(tipo.as_str(), "oi" | "sala") {
            if !self.fichas.contains_key(&id) && self.fichas.len() >= FICHAS_MAX {
                return None;
            }
            let (copia, dh, sessao) = (limpo(&v["c"], 32), limpo(&v["dh"], 100), self.sinal.sessao.clone());
            let f = self.fichas.entry(id.clone()).or_default();
            (f.pessoa, f.copia) = (pessoa.clone(), copia);
            if f.dh != dh && !pessoa.is_empty() {
                (f.par, f.dh) = (sessao.par(&dh, &id), dh);
            }
        }
        if tipo == "sala" {
            self.aprender_regras(&v, &pessoa);
        }
        let copia = self.fichas.get(&id).map(|f| f.copia.clone()).unwrap_or_default();
        let bloqueada = [pessoa.clone(), chave_de("", &copia)].iter().any(|c| relacao(&self.cfg.pessoas, c) == Some(Relacao::Bloqueada));
        if bloqueada || self.barrados.contains(&id) {
            self.barrar(&id);
            // Para ela é só uma transmissão sem lugar.
            if tipo == "oi" && self.captura.is_some() && v["ver"].as_array().is_some_and(|l| l.iter().any(|x| *x == self.eu)) {
                self.responder_uma_vez(&id, json!({"t": "cheia"}));
            }
            return None;
        }
        if !self.dentro(&pessoa) {
            self.sumir_com(&id);
            match tipo.as_str() {
                "oi" => {
                    self.batendo.insert(id.clone(), Instant::now());
                }
                "tchau" => {
                    self.batendo.remove(&id);
                }
                _ => {}
            }
            // Sem isto, quem chega acharia que não há ninguém na sala.
            if tipo == "oi" && !pessoa.is_empty() && !self.regra.is_null() {
                let minha = self.sala_minha();
                let nome = self.painel.lock().unwrap().sala.as_ref().map(|o| o.nome.clone()).unwrap_or_default();
                self.responder_uma_vez(&id, json!({"t": "sala", "v": 4, "dh": self.sinal.sessao.dh(), "regra": self.regra, "quem": self.nome(), "nome_sala": nome, "dono": minha, "certa": minha || self.ouvidos.dono}));
            }
            if tipo == "oi" && !pessoa.is_empty() && self.sala_minha() {
                if self.amiga(&pessoa) {
                    self.aprovar(&pessoa);
                } else {
                    let (nome, rosto) = (Some(limpo(&v["nome"], 24)).filter(|n| !n.is_empty()).unwrap_or_else(|| SEM_NOME.into()), Rosto::da_sala(&v));
                    self.anotar_pedido(Pedido { id, nome, rosto, chave: pessoa.clone(), pessoa, entrar: true });
                }
            }
            return None;
        }
        if let Some(z) = v["z"].as_str() {
            let claro = self.fichas.get(&id)?.par.as_ref()?.abrir(z)?;
            for (k, x) in claro.as_object()? {
                if !["d", "de", "a", "p", PESSOA].contains(&k.as_str()) {
                    v[k] = x.clone();
                }
            }
            v["selada"] = json!(true);
        } else {
            v["selada"] = json!(false);
        }
        Some(v)
    }

    fn sala_minha(&self) -> bool {
        self.painel.lock().unwrap().sala.as_ref().is_some_and(|o| o.minha)
    }

    fn amiga(&self, pessoa: &str) -> bool {
        relacao(&self.cfg.pessoas, pessoa) == Some(Relacao::Amiga)
    }

    /// Se as regras da sala deixam esta pessoa entrar.
    fn dentro(&self, pessoa: &str) -> bool {
        self.painel.lock().unwrap().sala.as_ref().is_none_or(|o| o.regras.deixa(pessoa, &o.dono))
    }

    /// Enquanto não se conhece quem criou a sala, qualquer um que o diga, como na 1.x.
    fn fala_o_dono(&self, v: &Value) -> bool {
        self.painel.lock().unwrap().sala.as_ref().is_none_or(|o| o.dono.is_empty() || v[PESSOA] == *o.dono)
    }

    /// O primeiro que se diz dono, e prova quem é, fica marcado. As regras valem se forem
    /// dele, venham de quem vierem.
    fn aprender_regras(&mut self, v: &Value, pessoa: &str) {
        let (dono, atual) = {
            let mut p = self.painel.lock().unwrap();
            let Some(o) = p.sala.as_mut().filter(|o| !o.minha) else { return };
            if o.dono.is_empty() && v["dono"] == true {
                o.dono = pessoa.into();
            }
            (o.dono.clone(), o.regras.v)
        };
        // Já conferida; quase sempre é a mesma.
        if dono.is_empty() || !v["regra"].is_object() || v["regra"]["x"] == self.regra["x"] || v["regra"].to_string().len() > 40_000 {
            return;
        }
        let Some((texto, _)) = conferir_regra(&self.sinal.sala, &v["regra"]).filter(|(_, quem)| *quem == dono) else { return };
        let Ok(r) = serde_json::from_str::<Regras>(&texto) else { return };
        if r.v < atual || r.dentro.len() > crate::pessoas::DENTRO_MAX {
            return;
        }
        self.regra = v["regra"].clone();
        if let Some(o) = &mut self.painel.lock().unwrap().sala {
            o.regras = r;
        }
        self.ver_se_entramos();
    }

    fn ver_se_entramos(&mut self) {
        let mudou = {
            let mut p = self.painel.lock().unwrap();
            let Some(o) = &mut p.sala else { return };
            let fora = !o.minha && !o.regras.deixa(&self.identidade.pessoa, &o.dono);
            std::mem::replace(&mut o.do_lado_de_fora, fora) != fora
        };
        if mudou {
            self.mostrar_transmissoes();
            self.oi();
        }
    }

    /// Assina as regras da nossa sala, para quem está nela poder provar que são nossas.
    fn assinar_regras(&mut self) {
        let r = self.painel.lock().unwrap().sala.as_ref().filter(|o| o.minha && o.regras.v > 0).map(|o| o.regras.clone());
        self.regra = r.map_or(Value::Null, |r| self.identidade.assinar_regra(&self.sinal.sala, &serde_json::to_string(&r).unwrap_or_default()));
    }

    fn mudar_regras(&mut self, mut r: Regras) {
        {
            let mut p = self.painel.lock().unwrap();
            let Some(o) = p.sala.as_mut().filter(|o| o.minha) else { return };
            r.v = r.v.max(o.regras.v);
            // Quem já está aqui continua.
            if r.fechada && !o.regras.fechada {
                self.presentes.values().map(|x| &x.pessoa).chain(self.outros.values().map(|x| &x.pessoa)).filter(|x| !x.is_empty()).for_each(|x| r.aprovar(x, 0));
            }
            r.mudar(agora_unix());
            o.regras = r;
            if !o.regras.fechada {
                p.pedidos.retain(|x| !x.entrar);
            }
        }
        self.assinar_regras();
        let fora: Vec<String> = self.presentes.iter().map(|(i, x)| (i, &x.pessoa)).chain(self.outros.iter().map(|(i, x)| (i, &x.pessoa))).filter(|(_, x)| !self.dentro(x)).map(|(i, _)| i.clone()).collect();
        fora.iter().for_each(|i| self.sumir_com(i));
        self.anunciar_mudanca();
        (self.avisar)();
    }

    fn aprovar(&mut self, pessoa: &str) {
        if let Some(o) = self.painel.lock().unwrap().sala.as_mut().filter(|o| o.minha) {
            o.regras.aprovar(pessoa, agora_unix());
        }
        self.painel.lock().unwrap().pedidos.retain(|p| !(p.entrar && p.pessoa == pessoa));
        self.assinar_regras();
        self.anunciar_mudanca();
        (self.avisar)();
    }

    /// Da nossa vista e da nossa transmissão, sem dizer nada a ninguém.
    fn sumir_com(&mut self, id: &str) {
        let presente = self.presentes.remove(id).is_some();
        let outro = self.outros.remove(id).is_some();
        self.ao_vivo.remove(id);
        // Quem espera do lado de fora também anuncia a sala, e continua esperando.
        self.painel.lock().unwrap().pedidos.retain(|p| p.id != id || p.entrar);
        if presente {
            self.atualizar_plateia();
        }
        if outro {
            self.mostrar_transmissoes();
        }
    }

    fn barrar(&mut self, id: &str) {
        if self.barrados.len() >= 4 * FICHAS_MAX {
            self.barrados.clear();
        }
        if self.barrados.insert(id.into()) {
            anotar!("{} está bloqueado", curto(id));
        }
        self.painel.lock().unwrap().pedidos.retain(|p| p.id != id);
        self.sumir_com(id);
    }

    fn responder_uma_vez(&mut self, id: &str, v: Value) {
        if self.respondidos.get(id).is_none_or(|t| t.elapsed() > RESPONDER) {
            self.respondidos.insert(id.into(), Instant::now());
            self.falar(id, v);
        }
    }

    /// Sem chave nenhuma, a resposta vale para aquele id.
    fn quem_e<'a>(&self, id: &'a str, chave: &'a str) -> &'a str {
        if chave.is_empty() { id } else { chave }
    }

    /// `None` se é preciso perguntar.
    fn pode_ver(&self, id: &str, pessoa: &str, chave: &str) -> Option<bool> {
        match (self.decididos.get(self.quem_e(id, chave)), self.cfg.quem_ve) {
            (Some(sim), _) => Some(*sim),
            (_, QuemVe::Todos) => Some(true),
            _ if self.amiga(pessoa) => Some(true),
            (_, QuemVe::Amigos) => Some(false),
            _ => None,
        }
    }

    fn perguntar(&mut self, id: &str, entrar: bool) {
        self.falar(id, json!({"t": "espera"}));
        let Some(p) = self.presentes.get(id) else { return };
        self.anotar_pedido(Pedido { id: id.into(), nome: p.nome.clone(), rosto: p.rosto.clone(), pessoa: p.pessoa.clone(), chave: chave_de(&p.pessoa, &p.copia), entrar });
    }

    fn anotar_pedido(&mut self, novo: Pedido) {
        // Quem já ouviu "não" não volta a perguntar.
        if novo.entrar && self.decididos.get(&format!("entrar {}", novo.pessoa)) == Some(&false) {
            return;
        }
        let mut p = self.painel.lock().unwrap();
        let igual = |x: &Pedido| x.entrar == novo.entrar && (x.id == novo.id || (!x.chave.is_empty() && x.chave == novo.chave));
        if let Some(x) = p.pedidos.iter_mut().find(|x| igual(x)) {
            return *x = novo;
        }
        if p.pedidos.len() >= PEDIDOS_DE_GENTE_MAX {
            return;
        }
        p.pedidos.push(novo);
        drop(p);
        (self.tocar)(Aviso::Entrou);
        (self.avisar)();
    }

    fn decidir(&mut self, id: &str, sim: bool) {
        let pedido = {
            let mut p = self.painel.lock().unwrap();
            let i = p.pedidos.iter().position(|x| x.id == id);
            i.map(|i| p.pedidos.remove(i))
        };
        if let Some(p) = pedido.as_ref().filter(|p| p.entrar) {
            if sim {
                self.aprovar(&p.pessoa);
            } else {
                self.decididos.insert(format!("entrar {}", p.pessoa), false);
            }
            return (self.avisar)();
        }
        let Some(p) = self.presentes.get(id) else { return };
        let chave = chave_de(&p.pessoa, &p.copia);
        self.decididos.insert(self.quem_e(id, &chave).into(), sim);
        self.atender(id);
        (self.avisar)();
    }

    /// Não deixa mais que nos assista, ou nem chega a deixar.
    fn recusar(&mut self, id: &str) {
        let Some(p) = self.presentes.get_mut(id) else { return };
        let chave = chave_de(&p.pessoa, &p.copia);
        let assistia = p.conexao.take().is_some();
        (p.quer, p.ligado) = (false, false);
        p.insistencia.terminou("recusada depois de");
        let por_regra = !assistia && self.cfg.quem_ve == QuemVe::Amigos && !self.decididos.contains_key(self.quem_e(id, &chave));
        if !por_regra {
            self.decididos.insert(self.quem_e(id, &chave).into(), false);
        }
        self.painel.lock().unwrap().pedidos.retain(|x| x.id != id || x.entrar);
        self.atualizar_plateia();
        self.falar(id, if por_regra { json!({"t": "cheia", "por": "amigos"}) } else { json!({"t": "cheia"}) });
        (self.avisar)();
    }

    fn mudar_pessoas(&mut self, quem: Vec<Conhecida>, ve: QuemVe) {
        // Virar amigo desfaz um "não" de antes.
        let novas: Vec<&Conhecida> = quem.iter().filter(|c| c.relacao == Relacao::Amiga && !self.amiga(&c.chave)).collect();
        novas.iter().for_each(|c| {
            self.decididos.remove(&c.chave);
        });
        let apertou = ve != self.cfg.quem_ve;
        (self.cfg.pessoas, self.cfg.quem_ve) = (quem, ve);
        self.barrados.clear();
        let bloqueados: Vec<String> = self.fichas.iter().filter(|(_, f)| [f.pessoa.clone(), chave_de("", &f.copia)].iter().any(|c| relacao(&self.cfg.pessoas, c) == Some(Relacao::Bloqueada))).map(|(i, _)| i.clone()).collect();
        for id in bloqueados {
            if self.presentes.get(&id).is_some_and(|p| p.quer) {
                self.falar(&id, json!({"t": "cheia"}));
            }
            self.barrar(&id);
        }
        for id in self.presentes.keys().cloned().collect::<Vec<_>>() {
            let p = &self.presentes[&id];
            let (pessoa, chave, ligada) = (p.pessoa.clone(), chave_de(&p.pessoa, &p.copia), p.conexao.is_some());
            match self.pode_ver(&id, &pessoa, &chave) {
                Some(true) => self.atender(&id),
                Some(false) if ligada => {
                    // Pela regra, e não por algo contra ela.
                    self.recusar(&id);
                    self.decididos.remove(self.quem_e(&id, &chave));
                }
                // Quem já assistia continua.
                None if ligada && apertou => {
                    self.decididos.insert(self.quem_e(&id, &chave).into(), true);
                }
                _ => {}
            }
        }
        let amigos: Vec<String> = self.painel.lock().unwrap().pedidos.iter().filter(|p| self.amiga(&p.pessoa)).map(|p| p.id.clone()).collect();
        amigos.iter().for_each(|i| self.decidir(i, true));
        (self.avisar)();
    }

    /// O link antigo pode estar em qualquer lugar: em vez de barrar uma identidade, que se
    /// troca, a sala muda de código e quem sai não fica sabendo do novo.
    fn expulsar(&mut self, id: &str) {
        if !self.sala_minha() || self.expulsao.is_some() {
            return;
        }
        let pessoa = self.fichas.get(id).map(|f| f.pessoa.clone()).unwrap_or_default();
        self.barrar(id);
        if let Some(o) = &mut self.painel.lock().unwrap().sala {
            o.regras.dentro.retain(|p| *p != pessoa);
            if o.regras.v > 0 {
                o.regras.mudar(agora_unix());
            }
        }
        self.expulsao = Some((crate::config::novo_segredo(), pessoa, 3));
        self.contar_o_codigo();
    }

    /// Mais de uma vez, porque os brokers não garantem entrega.
    fn contar_o_codigo(&mut self) {
        let Some((codigo, fora, vezes)) = self.expulsao.take() else { return };
        if vezes == 0 {
            self.painel.lock().unwrap().codigo_novo = Some(codigo);
            return (self.avisar)();
        }
        let ids: HashSet<&String> = self.presentes.keys().chain(self.outros.keys()).collect();
        for id in ids {
            if self.fichas.get(id).is_some_and(|f| f.par.is_some() && f.pessoa != fora) {
                self.falar(id, json!({"t": "mudou", "codigo": codigo}));
            }
        }
        self.expulsao = Some((codigo, fora, vezes - 1));
    }

    fn cuidar_das_pessoas(&mut self) {
        self.contar_o_codigo();
        self.respondidos.retain(|_, t| t.elapsed() < RESPONDER);
        if self.fichas.len() > FICHAS_MAX / 2 {
            let p = self.painel.lock().unwrap();
            self.fichas.retain(|id, _| self.presentes.contains_key(id) || self.outros.contains_key(id) || p.pedidos.iter().any(|x| x.id == *id));
        }
        // Desistiu ou saiu. O de entrar some se a pessoa parar de pedir.
        self.batendo.retain(|_, t| t.elapsed() < BATENDO);
        let (presentes, batendo) = (&self.presentes, &self.batendo);
        self.painel.lock().unwrap().pedidos.retain(|p| if p.entrar { batendo.contains_key(&p.id) } else { presentes.get(&p.id).is_some_and(|x| x.quer) });
    }

    /// Só quem criou a sala, ou quem já o ouviu, prova que a senha é a certa:
    /// duas pessoas com a mesma senha errada se entendem entre si. Se já há o que
    /// assistir, porém, um estranho não atrapalha.
    fn conferir_senha(&self) {
        let o = &self.ouvidos;
        let assistivel = o.gente && self.outros.values().any(|o| o.no_ar.is_some());
        let errada = !o.dono && (o.trocou || (o.estranhos.is_some_and(|t| t.elapsed() > DUVIDA) && !assistivel));
        if let Some(s) = &mut self.painel.lock().unwrap().sala {
            s.senha_errada = !s.minha && errada;
        }
    }

    fn de_quem_assiste(&mut self, v: Value) {
        let tipo = v["t"].as_str().unwrap_or_default();
        if tipo == "pronto" {
            // Quem ficou esperando com a página aberta se reapresenta.
            self.falar("", json!({"t": "abriu"}));
            self.anunciar("");
            return self.oi();
        }
        if tipo == "ilegivel" {
            self.ouvidos.estranhos.get_or_insert_with(Instant::now);
            self.conferir_senha();
            return (self.avisar)();
        }
        let id = v["d"].as_str().unwrap_or_default().to_string();
        if id.is_empty() || id.len() > 64 || id == self.eu || self.partiram.contains_key(&id) || v["a"].as_str().is_some_and(|a| a != self.eu) {
            return;
        }
        self.ouvidos.gente = true;
        self.conferir_senha();
        // Resposta a uma conexão que já foi refeita.
        let velha = |p: &Presente| v["s"].as_u64().is_some_and(|s| s != p.sessao);
        match tipo {
            "oi" => {
                if self.presentes.get(&id).is_some_and(|p| passou(&v, p.hora)) {
                    return;
                }
                let agora = Instant::now();
                let vendo = v["ver"].as_array().map(|l| l.iter().take(PRESENTES_MAX).map(|x| limpo(x, 64)).collect()).unwrap_or_default();
                let quer = v["ver"].as_array().is_none_or(|l| l.iter().any(|x| x.as_str() == Some(&self.eu)));
                let nome = Some(limpo(&v["nome"], 24)).filter(|n| !n.is_empty()).unwrap_or_else(|| "Convidado".into());
                let (copia, pessoa) = (limpo(&v["c"], 32), limpo(&v[PESSOA], 64));
                let novo = !self.presentes.contains_key(&id);
                if novo && !copia.is_empty() {
                    // Repetir a cópia de outra pessoa não a tira da sala.
                    if let Some(velho) = self.presentes.iter().filter(|(_, p)| p.copia == copia && (p.pessoa.is_empty() || p.pessoa == pessoa)).max_by_key(|(_, p)| p.pessoa == pessoa).map(|(i, _)| i.clone()) {
                        anotar!("{} voltou como {}", curto(&velho), curto(&id));
                        // Recarregou: para quem transmite, não saiu nem entrou.
                        if let Some(t) = self.na_plateia.remove(&velho) {
                            self.na_plateia.insert(id.clone(), t);
                        }
                        self.remover(&velho);
                        // Se também transmite, a troca se completa quando se anunciar.
                        if !self.outros.contains_key(&velho) {
                            self.partiram.insert(velho, Instant::now());
                        }
                    }
                }
                if novo && self.presentes.len() >= PRESENTES_MAX {
                    // Numa sala lotada de estranhos, um amigo ainda acha lugar.
                    let estranho = self.presentes.iter().find(|(_, p)| p.conexao.is_none() && !self.amiga(&p.pessoa)).map(|(i, _)| i.clone()).filter(|_| self.amiga(&pessoa));
                    let Some(e) = estranho else { return self.falar(&id, json!({"t": "cheia"})) };
                    self.remover(&e);
                }
                if novo {
                    anotar!("{} chegou{}", curto(&id), if v["ver"].is_null() { ", pelo formato antigo" } else { "" });
                }
                let p = self.presentes.entry(id.clone()).or_insert_with(|| Presente {
                    hora: 0,
                    nome: String::new(),
                    rosto: Rosto::default(),
                    vendo: vec![],
                    copia: copia.clone(),
                    pessoa: pessoa.clone(),
                    visto: agora,
                    conexao: None,
                    sessao: 0,
                    desde: agora,
                    ligado: false,
                    insistencia: Insistencia::nova(format!("enviando a {}", curto(&id))),
                    quer,
                    antigo: v["ver"].is_null(),
                    ritmo: (agora, 0),
                    pediu_leve: false,
                    juiz: Juiz::default(),
                });
                p.pediu_leve = v["leve"].as_array().is_some_and(|l| l.iter().any(|x| x.as_str() == Some(&self.eu)));
                (p.nome, p.visto, p.quer, p.hora) = (nome, agora, quer, v["h"].as_u64().unwrap_or(0));
                (p.rosto, p.vendo) = (Rosto::da_sala(&v), vendo);
                if !quer {
                    self.painel.lock().unwrap().pedidos.retain(|x| x.id != id || x.entrar);
                    p.insistencia.terminou("cancelada por quem assistia depois de");
                }
                if !quer && p.conexao.take().is_some() {
                    p.ligado = false;
                    self.atualizar_plateia();
                }
                self.anunciar(if novo { "" } else { &id });
                self.atender(&id);
            }
            "resposta" => {
                if let Some(c) = self.presentes.get(&id).filter(|p| !velha(p)).and_then(|p| p.conexao.as_ref()) {
                    if let Err(e) = c.resposta(v["sdp"].as_str().unwrap_or_default()) {
                        anotar!("resposta inválida de {}: {e}", curto(&id));
                    }
                }
            }
            "ice" => {
                if let (Some(c), Some(t)) = (self.presentes.get(&id).filter(|p| !velha(p)).and_then(|p| p.conexao.as_ref()), v["c"].as_str()) {
                    anotar!("enviando a {}: rota do outro {}", curto(&id), rota(t));
                    c.candidato(v["m"].as_u64().unwrap_or(0) as u32, t);
                }
            }
            "refazer" => {
                if let Some(p) = self.presentes.get_mut(&id).filter(|p| !velha(p)) {
                    p.conexao = None;
                    p.ligado = false;
                    self.atualizar_plateia();
                    self.atender(&id);
                }
            }
            "risco" | "apaga" => self.receber_risco(&id, &v),
            "avatar?" => self.mandar_avatar(&v),
            "avatar" => self.receber_avatar(&v),
            "tchau" => {
                self.remover(&id);
                self.partiram.insert(id, Instant::now());
            }
            _ => {}
        }
    }

    fn de_quem_transmite(&mut self, v: Value) {
        let id = v["de"].as_str().unwrap_or_default().to_string();
        if id.is_empty() || id.len() > 64 || id == self.eu || self.partiram.contains_key(&id) || v["p"].as_str().is_some_and(|p| !p.is_empty() && p != self.eu) {
            return;
        }
        match v["t"].as_str().unwrap_or_default() {
            "abriu" => self.oi(),
            "fechou" => {
                self.outros.remove(&id);
                self.ao_vivo.remove(&id);
            }
            "senha" if self.fala_o_dono(&v) => {
                self.ouvidos = Ouvidos { trocou: true, ..Default::default() };
                self.conferir_senha();
                (self.avisar)();
            }
            "sala" => {
                if self.outros.get(&id).is_some_and(|o| passou(&v, o.hora)) {
                    return;
                }
                self.ouvidos.gente = true;
                self.ouvidos.dono |= v["dono"] == true || v["certa"] == true;
                self.conferir_senha();
                // O nome é de quem criou a sala; os outros só o lembram a quem chega.
                let nome = limpo(&v["nome_sala"], 40);
                let dono = v["dono"] == true && self.fala_o_dono(&v);
                if let Some(o) = self.painel.lock().unwrap().sala.as_mut().filter(|o| !o.minha) {
                    if dono || (o.nome.is_empty() && !nome.is_empty()) {
                        o.nome = nome;
                    }
                    let quando = v["cara"]["v"].as_u64().unwrap_or(0);
                    // Lembrada por outro, vale se for mais nova; uma do futuro ficaria para sempre.
                    if quando > 0 && (dono || (quando > o.cara && quando < agora_unix() + 86_400)) {
                        (o.rosto, o.cara) = (Rosto::da_sala(&v["cara"]), quando);
                    }
                }
                let agora = Instant::now();
                let (copia, pessoa) = (limpo(&v["c"], 32), limpo(&v[PESSOA], 64));
                let velho = self.outros.iter().filter(|(i, o)| !copia.is_empty() && o.copia == copia && (o.pessoa.is_empty() || o.pessoa == pessoa) && **i != id).max_by_key(|(_, o)| o.pessoa == pessoa).map(|(i, _)| i.clone());
                let anterior = velho.and_then(|velho| {
                    if self.ao_vivo.remove(&velho) {
                        self.ao_vivo.insert(id.clone());
                    }
                    self.remover(&velho);
                    let o = self.outros.remove(&velho);
                    self.partiram.insert(velho, agora);
                    o
                });
                if !self.outros.contains_key(&id) && self.outros.len() >= PRESENTES_MAX {
                    return;
                }
                // Quem já transmitia quando chegamos não está começando agora.
                let acompanhando = self.outros.contains_key(&id) || self.na_sala.is_some_and(|d| d.elapsed() > Duration::from_secs(5));
                let o = self.outros.entry(id.clone()).or_insert_with(|| Outro {
                    hora: 0,
                    nome: String::new(),
                    rosto: Rosto::default(),
                    cara: String::new(),
                    copia: copia.clone(),
                    pessoa: pessoa.clone(),
                    esperando: false,
                    no_ar: None,
                    pausada: false,
                    chegou: agora,
                    visto: agora,
                    stun: String::new(),
                    turn: String::new(),
                    escolha: None,
                    recepcao: None,
                    sessao: 0,
                    ligada: false,
                    pedido: agora,
                    volume: 1.0,
                    mudo: false,
                    problema: None,
                    insistencia: Insistencia::nova(format!("recebendo de {}", curto(&id))),
                    pedir_ja: false,
                    quadro: (0, agora),
                    resumido: 0,
                    rabiscavel: false,
                    riscos: Lousa::default(),
                    tem_leve: false,
                    leve: false,
                });
                o.visto = agora;
                let herdou = anterior.as_ref().is_some_and(|a| o.escolha.is_none() && a.escolha.is_some());
                if let Some(a) = anterior.filter(|_| herdou) {
                    (o.escolha, o.volume, o.mudo, o.leve) = (a.escolha, a.volume, a.mudo, a.leve);
                }
                let no_ar = v["no_ar"].as_str().is_some();
                if no_ar != o.no_ar.is_some() {
                    anotar!("{} {} transmitir", curto(&id), if no_ar { "começou a" } else { "parou de" });
                }
                o.nome = Some(limpo(&v["quem"], 24)).filter(|n| !n.is_empty()).unwrap_or_else(|| SEM_NOME.into());
                o.hora = v["h"].as_u64().unwrap_or(0);
                o.rosto = Rosto::da_sala(&v);
                o.cara = Rosto::da_sala(&v["cara"]).avatar;
                o.pausada = v["pausa"].as_bool().unwrap_or(false);
                let antes = std::mem::replace(&mut o.no_ar, v["no_ar"].as_str().map(|_| limpo(&v["no_ar"], 60)));
                if let Some(app) = o.no_ar.as_deref().filter(|a| antes.as_deref() != Some(a)) {
                    if let Some(x) = volume_guardado(&self.cfg.volumes, &chave_de(&o.pessoa, &o.copia), app, antes.is_none()) {
                        o.volume = x;
                        if let Some(r) = &o.recepcao {
                            r.volume(o.ganho());
                        }
                    }
                }
                let dura = v["rab"].as_u64().filter(|_| no_ar);
                o.rabiscavel = dura.is_some();
                o.tem_leve = no_ar && v["leve"] == true;
                {
                    let mut q = o.riscos.lock().unwrap();
                    match dura {
                        Some(s) => q.dura = Duration::from_secs(s.clamp(1, 60)),
                        None => q.limpar(),
                    }
                }
                o.stun = limpo(&v["stun"], 200);
                if pessoa.is_empty() {
                    o.turn = limpo(&v["turn"], 300);
                }
                if !no_ar {
                    self.ao_vivo.remove(&id);
                } else if self.ao_vivo.insert(id.clone()) && acompanhando {
                    (self.tocar)(Aviso::AoVivo);
                }
                // A escolha dura o que durar a transmissão: a próxima não abre sozinha.
                let acabou = !no_ar && o.escolha.is_some();
                let voltou = (self.saudades.remove(&id) || (no_ar && self.reatar.remove(&pessoa))) && no_ar && o.escolha.is_none();
                if acabou {
                    (o.escolha, o.recepcao, o.ligada, o.problema) = (None, None, false, None);
                    o.insistencia.terminou("a transmissão acabou, sem conectar, depois de");
                    o.pedir_ja = false;
                } else if voltou {
                    o.escolha = Some(true);
                }
                if herdou || acabou || voltou {
                    self.oi();
                }
            }
            "avatar?" => return self.mandar_avatar(&v),
            "avatar" => return self.receber_avatar(&v),
            "rede" => {
                if let Some(r) = self.outros.get(&id).and_then(|o| o.recepcao.as_ref()) {
                    r.medidor.remoto(v["volta"].as_f64().unwrap_or(-1.0), v["captura"].as_f64().unwrap_or(-1.0));
                }
                return;
            }
            "risco" | "apaga" => {
                let quem = v["q"].as_str().unwrap_or_default();
                let Some(o) = self.outros.get(&id).filter(|o| o.rabiscavel && o.escolha == Some(true)) else { return };
                let mut q = o.riscos.lock().unwrap();
                match v["t"].as_str() {
                    // Os nossos já estão lá, mais novos.
                    _ if quem == self.eu || quem.len() > 64 => {}
                    Some("risco") if !quem.is_empty() => {
                        q.receber(quem, &v);
                    }
                    Some("apaga") if quem.is_empty() => q.limpar(),
                    Some("apaga") => q.apagar(quem, &v),
                    _ => {}
                }
                drop(q);
                return (self.avisar)();
            }
            "espera" => {
                if let Some(o) = self.outros.get_mut(&id).filter(|o| o.escolha == Some(true) && !o.ligada) {
                    (o.esperando, o.problema, o.pedido) = (true, None, Instant::now());
                }
            }
            "mudou" => {
                // Só quem criou a sala, e só em particular.
                let novo = v["codigo"].as_str().filter(|c| v["selada"] == true && sala_de(c).is_ok());
                if let (Some(c), true) = (novo, self.fala_o_dono(&v) && v[PESSOA].is_string()) {
                    let mut p = self.painel.lock().unwrap();
                    if p.sala.as_ref().is_some_and(|o| !o.minha && o.segredo != c && !o.dono.is_empty()) {
                        p.codigo_novo = Some(c.into());
                    }
                }
                return (self.avisar)();
            }
            "cheia" => {
                if let Some(o) = self.outros.get_mut(&id) {
                    o.escolha = Some(false);
                    o.esperando = false;
                    o.problema = Some(if v["por"] == "amigos" { "esta transmissão é só para amigos" } else { "os lugares desta transmissão estão ocupados" }.into());
                    o.insistencia.terminou("sem lugar depois de");
                    o.pedir_ja = false;
                }
            }
            "caiu" => {
                if let Some(o) = self.outros.get_mut(&id) {
                    // Quem transmite notou antes de nós que não conectaria.
                    if o.recepcao.take().is_some() && !o.ligada {
                        o.problema = Some(BLOQUEIO.into());
                    }
                    o.ligada = false;
                    o.pedido = Instant::now();
                    self.oi();
                }
            }
            "oferta" => {
                let sessao = v["s"].as_u64().unwrap_or(0);
                let (tx, ha_quadro, de) = (self.tx.clone(), self.ha_quadro.clone(), id.clone());
                // Só de quem escolhemos: ninguém nos faz abrir conexão à força.
                let Some(o) = self.outros.get_mut(&id).filter(|o| o.escolha == Some(true)) else { return };
                o.sessao = sessao;
                o.ligada = false;
                o.pedido = Instant::now();
                (o.pedir_ja, o.esperando) = (false, false);
                o.insistencia.tentou();
                if v["turn"].is_string() {
                    o.turn = limpo(&v["turn"], 300);
                }
                match Recepcao::nova(&id, sessao, &o.stun, &o.turn, v["sdp"].as_str().unwrap_or_default(), o.ganho(), tx, Arc::new(move || ha_quadro(&de))) {
                    Ok(r) => {
                        o.recepcao = Some(r);
                        (o.quadro, o.resumido) = ((0, Instant::now()), 0);
                    }
                    Err(e) => {
                        anotar!("recebendo de {}: {e:#}", curto(&id));
                        o.problema = Some(format!("{e:#}"));
                    }
                }
            }
            "ice" => {
                let r = self.outros.get(&id).filter(|o| v["s"].as_u64() == Some(o.sessao)).and_then(|o| o.recepcao.as_ref());
                if let (Some(r), Some(c)) = (r, v["c"].as_str()) {
                    anotar!("recebendo de {}: rota do outro {}", curto(&id), rota(c));
                    r.candidato(v["m"].as_u64().unwrap_or(0) as u32, c);
                }
                return;
            }
            _ => return,
        }
        self.mostrar_transmissoes();
    }

    /// Quem reabre o app depois de uma queda chega com outro id, e a transmissão
    /// antiga ficaria congelada ao lado. A nova assume o lugar e as escolhas.
    fn trocar_quem_voltou(&mut self) -> bool {
        let par = self.outros.iter().find_map(|(velho, v)| {
            let parou = v.recepcao.is_none() || v.quadro.1.elapsed() > Duration::from_secs(2);
            let novo = self.outros.iter().find(|(_, n)| n.nome == v.nome && n.pessoa == v.pessoa && n.chegou > v.chegou)?.0;
            (parou && v.nome != SEM_NOME && v.escolha.is_some()).then(|| (velho.clone(), novo.clone()))
        });
        let Some((velho, novo)) = par else { return false };
        let v = self.outros.remove(&velho).unwrap();
        let n = self.outros.get_mut(&novo).unwrap();
        if n.escolha.is_none() && n.no_ar.is_some() {
            (n.escolha, n.volume, n.mudo, n.leve) = (v.escolha, v.volume, v.mudo, v.leve);
        }
        self.oi();
        true
    }

    fn receber_de_novo(&mut self, de: &str, motivo: String) {
        let Some(o) = self.outros.get_mut(de) else { return };
        anotar!("recebendo de {}: {motivo}; tentando de novo", curto(de));
        o.recepcao = None;
        o.ligada = false;
        o.problema = Some(motivo);
        o.pedir_ja = o.pedido.elapsed() < Duration::from_secs(2);
        if !o.pedir_ja {
            self.refazer(de);
        }
        self.mostrar_transmissoes();
    }

    fn refazer(&mut self, de: &str) {
        let Some(o) = self.outros.get_mut(de) else { return };
        o.pedir_ja = false;
        o.pedido = Instant::now();
        let s = o.sessao;
        self.pedir(de, json!({"t": "refazer", "s": s}));
    }

    /// Insiste até conectar ou a pessoa cancelar: cada tentativa abre portas novas,
    /// e uma rede que bloqueou a anterior muitas vezes deixa passar a seguinte.
    fn insistir(&mut self) {
        let faltam = |o: &&mut Outro| o.escolha == Some(true) && o.no_ar.is_some() && !o.ligada;
        let (mut vencidas, mut pedir, mut perdidas) = (vec![], vec![], vec![]);
        for (id, o) in self.outros.iter_mut().filter(|(_, o)| faltam(o)) {
            if o.pedir_ja {
                pedir.push(id.clone());
            } else if o.pedido.elapsed() > PRAZO {
                if o.recepcao.is_some() { &mut vencidas } else { &mut perdidas }.push(id.clone());
            }
        }
        for id in pedir {
            self.refazer(&id);
        }
        for id in vencidas {
            self.receber_de_novo(&id, BLOQUEIO.into());
        }
        // Nem a oferta chegou. Sem dizer a sessão, porque a perdida seria outra.
        for id in perdidas {
            anotar!("recebendo de {}: sem resposta; pedindo de novo", curto(&id));
            self.outros.get_mut(&id).unwrap().pedido = Instant::now();
            self.pedir(&id, json!({"t": "refazer"}));
        }
    }

    fn mostrar_transmissoes(&self) {
        let fora = self.painel.lock().unwrap().sala.as_ref().is_some_and(|o| o.do_lado_de_fora);
        let mut v: Vec<Transmissao> = self
            .outros
            .iter()
            .filter(|_| !fora)
            .filter_map(|(id, o)| {
                Some(Transmissao {
                    id: id.clone(),
                    quem: o.nome.clone(),
                    rosto: o.rosto.clone(),
                    app: o.no_ar.clone()?,
                    pausada: o.pausada,
                    vendo: o.escolha == Some(true),
                    esperando: o.esperando,
                    ligada: o.ligada,
                    imagem: o.recepcao.as_ref().map(|r| r.imagem.clone()),
                    medidor: o.recepcao.as_ref().map(|r| r.medidor.clone()),
                    volume: o.volume,
                    chave: chave_de(&o.pessoa, &o.copia),
                    mudo: o.mudo,
                    problema: o.problema.clone(),
                    tentativa: o.insistencia.vezes,
                    rabiscavel: o.rabiscavel,
                    riscos: o.riscos.clone(),
                    tem_leve: o.tem_leve,
                    leve: o.leve,
                })
            })
            .collect();
        v.sort_by(|a, b| (&a.quem, &a.id).cmp(&(&b.quem, &b.id)));
        plataforma::ASSISTINDO.store(v.iter().any(|t| t.vendo), Ordering::Relaxed);
        self.painel.lock().unwrap().transmissoes = v;
        (self.avisar)();
    }

    /// Abre a conexão com quem pediu, se há transmissão e lugar.
    fn atender(&mut self, id: &str) {
        let lotada = self.presentes.values().filter(|p| p.conexao.is_some()).count() >= self.cfg.max_espectadores;
        let Some(p) = self.presentes.get_mut(id) else { return };
        if self.captura.is_none() || !p.quer || p.conexao.is_some() {
            return;
        }
        let (pessoa, chave) = (p.pessoa.clone(), chave_de(&p.pessoa, &p.copia));
        match self.pode_ver(id, &pessoa, &chave) {
            Some(true) => {}
            Some(false) => return self.recusar(id),
            None => return self.perguntar(id, false),
        }
        let p = self.presentes.get_mut(id).unwrap();
        if lotada {
            p.quer = false;
            return self.falar(id, json!({"t": "cheia"}));
        }
        if pessoa.is_empty() && !self.cfg.turn.is_empty() {
            self.anunciar(id);
        }
        let p = self.presentes.get_mut(id).unwrap();
        self.sessoes += 1;
        match Espectador::novo(id, self.sessoes, &self.cfg.stun, &self.cfg.turn, &self.relogio, self.base, self.tx.clone()) {
            Ok(e) => {
                p.conexao = Some(e);
                p.sessao = self.sessoes;
                p.ligado = false;
                p.insistencia.tentou();
                p.desde = Instant::now();
                self.quer_chave = [true; 2];
            }
            Err(e) => self.painel.lock().unwrap().aviso = Some(format!("falha ao conectar {}: {e:#}", p.nome)),
        }
        self.atualizar_plateia();
    }

    /// A conexão caiu. Quem é da 0.3 continua na sala e pede de novo.
    fn soltar(&mut self, id: &str) {
        match self.presentes.get_mut(id) {
            Some(p) if !p.antigo => {
                p.conexao = None;
                p.ligado = false;
                self.atualizar_plateia();
                self.falar(id, json!({"t": "caiu"}));
            }
            _ => self.remover(id),
        }
    }

    fn remover(&mut self, id: &str) {
        if self.presentes.remove(id).is_some() {
            anotar!("{} saiu", curto(id));
            self.atualizar_plateia();
            self.falar(id, json!({"t": "caiu"}));
            self.anunciar("");
        }
    }

    fn atualizar_plateia(&self) {
        *self.plateia.write().unwrap() = self.presentes.values().filter_map(|p| p.conexao.clone()).collect();
    }

    /// Avisa quando alguém passa a nos ver ou deixa de ver. Uma conexão que cai e
    /// volta em seguida não conta como saída.
    fn avisar_plateia(&mut self) {
        if self.captura.is_none() {
            return self.na_plateia.clear();
        }
        let (mut entrou, antes) = (false, Instant::now());
        for (id, _) in self.presentes.iter().filter(|(_, p)| p.ligado) {
            entrou |= self.na_plateia.insert(id.clone(), antes).is_none();
        }
        let quantos = self.na_plateia.len();
        let presentes = &self.presentes;
        self.na_plateia.retain(|id, visto| presentes.get(id).is_some_and(|p| p.quer && visto.elapsed() < Duration::from_secs(6)));
        if entrou {
            (self.tocar)(Aviso::Entrou);
        }
        if self.na_plateia.len() < quantos {
            (self.tocar)(Aviso::Saiu);
        }
    }

    /// De tempos em tempos, como vai cada conexão.
    fn resumir(&mut self) {
        let segundos = self.ultimo_resumo.elapsed().as_secs_f32();
        self.ultimo_resumo = Instant::now();
        if self.captura.is_some() {
            let (fps, kbps) = { let p = self.painel.lock().unwrap(); (p.fps, p.kbps) };
            let quem: Vec<String> = self
                .presentes
                .iter()
                .filter_map(|(id, p)| {
                    let m = *p.conexao.as_ref()?.medicao.lock().unwrap();
                    Some(format!("{} {} {:.0} ms {:.1}% de perda, {:?}", curto(id), if p.ligado { "ligado" } else { "conectando" }, m.rtt_ms, m.perda * 100.0, p.conexao.as_ref()?.faixa()))
                })
                .collect();
            anotar!("no ar: {fps:.0} fps {kbps} kbps, sinal {}, assistindo [{}]", self.sinal.conectados(), quem.join("; "));
        }
        for (id, o) in &mut self.outros {
            let Some(r) = &o.recepcao else { continue };
            let n = r.imagem.numero.load(Ordering::Relaxed);
            let (l, a) = *r.imagem.tamanho.lock().unwrap();
            anotar!("vendo {}: {:.0} fps {l}x{a}, ligada {}, volume {:.0}%", curto(id), n.saturating_sub(o.resumido) as f32 / segundos, o.ligada, o.ganho() * 100.0);
            o.resumido = n;
        }
    }

    fn cada_segundo(&mut self, dt: f32) {
        self.olhar_a_espera();
        self.conferir_senha();
        for q in self.outros.values().map(|o| &o.riscos).chain([&self.riscos]) {
            q.lock().unwrap().caducar();
        }
        if self.ecos > 0 {
            self.ecos -= 1;
            if self.ecos != 1 {
                self.anunciar("");
            }
        }
        if self.captura.is_some() {
            self.painel.lock().unwrap().com_audio = self.mesa.tem_som();
        }
        if self.na_sala.is_none() && self.sinal.conectados() > 0 {
            self.na_sala = Some(Instant::now());
        }
        self.partiram.retain(|_, t| t.elapsed() < Duration::from_secs(60));
        self.cuidar_das_pessoas();
        let mut sumidos: Vec<String> =
            self.presentes.iter().filter(|(_, p)| (!p.ligado || !p.antigo) && p.visto.elapsed() > AUSENCIA).map(|(i, _)| i.clone()).collect();
        // Antes da 1.0 ninguém dizia que era a mesma cópia. Um homônimo que
        // continua falando enquanto este se calou é a mesma pessoa de volta.
        let calados = self.presentes.iter().filter(|(i, p)| {
            let volta = |(j, o): (&String, &Presente)| j != *i && o.nome == p.nome && o.visto.elapsed() < CALADO / 2;
            p.copia.is_empty() && !p.ligado && p.visto.elapsed() > CALADO && !["Convidado", SEM_NOME].contains(&p.nome.as_str()) && self.presentes.iter().any(volta)
        });
        sumidos.extend(calados.map(|(i, _)| i.clone()));
        for id in sumidos {
            self.remover(&id);
        }
        let travados: Vec<String> = self
            .presentes
            .iter()
            .filter(|(_, p)| p.conexao.is_some() && !p.ligado && p.desde.elapsed() > Duration::from_secs(30))
            .map(|(i, _)| i.clone())
            .collect();
        for id in travados {
            anotar!("enviando a {}: 30 s sem conectar", curto(&id));
            self.soltar(&id);
        }
        if self.ultimo_oi.elapsed() > Duration::from_secs(8) {
            self.oi();
        }
        if self.ultimo_resumo.elapsed() > Duration::from_secs(30) {
            self.resumir();
        }
        self.insistir();
        let antes = self.outros.len();
        for o in self.outros.values_mut() {
            let n = o.recepcao.as_ref().map_or(0, |r| r.imagem.numero.load(Ordering::Relaxed));
            if n != o.quadro.0 {
                o.quadro = (n, Instant::now());
            }
        }
        let voltou = self.trocar_quem_voltou();
        // Com a imagem chegando, a falta de sinal é só do broker.
        let saudades = &mut self.saudades;
        self.outros.retain(|id, o| {
            let fica = o.visto.elapsed() < AUSENCIA || (o.ligada && o.quadro.1.elapsed() < AUSENCIA);
            if !fica && o.escolha == Some(true) {
                saudades.insert(id.clone());
            }
            fica
        });
        if voltou || self.outros.len() != antes {
            self.mostrar_transmissoes();
        }
        let [pior, pior_leve] = self.repartir();
        let mut pessoas = vec![];
        for (id, p) in &self.presentes {
            let (mut m, mut leve) = (Medicao::default(), false);
            if let Some(c) = p.conexao.as_ref().filter(|_| p.ligado) {
                m = *c.medicao.lock().unwrap();
                leve = c.faixa() == Faixa::Leve;
                c.medir();
            }
            let chave = chave_de(&p.pessoa, &p.copia);
            pessoas.push(Pessoa { id: id.clone(), nome: p.nome.clone(), rosto: p.rosto.clone(), assistindo: p.ligado, vendo: p.vendo.clone(), medicao: m, recusada: self.decididos.get(self.quem_e(id, &chave)) == Some(&false), leve, pessoa: p.pessoa.clone(), chave });
        }
        pessoas.sort_by(|a, b| a.nome.cmp(&b.nome));
        // Poucos bytes, e sem isto quem assiste não teria como saber a parte de cá.
        if let (Some(c), true) = (&self.captura, self.ultima_rede.elapsed() > Duration::from_secs(3)) {
            self.ultima_rede = Instant::now();
            let demora = |d: &AtomicU64| d.load(Ordering::Relaxed) as f64 / 1000.0;
            for x in pessoas.iter().filter(|x| x.assistindo && x.medicao.rtt_ms > 0.0) {
                let captura = demora(self.leve.as_ref().filter(|_| x.leve).map_or(&c.demora, |l| &l.demora));
                self.falar(&x.id, json!({"t": "rede", "volta": x.medicao.rtt_ms, "captura": captura}));
            }
        }
        self.avisar_plateia();
        self.cuidar_dos_avatares();
        let plateia = self.quem_me_ve();
        if plateia != self.plateia_dita {
            self.plateia_dita = plateia;
            self.anunciar("");
        }
        let mut painel = self.painel.lock().unwrap();
        // De fora de uma sala fechada não se vê quem está dentro.
        painel.pessoas = if painel.sala.as_ref().is_some_and(|o| o.do_lado_de_fora) { vec![] } else { pessoas };
        painel.sinal_ok = self.sinal.conectados() > 0;
        painel.fps = 0.0;
        painel.kbps = 0;
        if let Some(c) = &mut self.captura {
            c.ajustar(self.regulador.passo(pior));
            if let Some(l) = &mut self.leve {
                l.ajustar(self.regulador_leve.passo(pior_leve));
            }
            painel.fps = c.quadros.swap(0, Ordering::Relaxed) as f32 / dt;
            painel.kbps = c.kbps;
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Bolinha que anda: na pausa os quadros saem todos iguais, e param de sair se
    /// a captura for remontada, para nada novo aparecer.
    #[test]
    fn pausa_congela_a_imagem() {
        gst::init().unwrap();
        let mesa = Arc::new(Mesa::default());
        let montar = || {
            let p = gst::parse::launch("videotestsrc is-live=true pattern=ball ! video/x-raw,format=GRAY8,width=64,height=64,framerate=60/1 ! identity name=i ! appsink name=s sync=false").unwrap().downcast::<gst::Pipeline>().unwrap();
            congelar_na_pausa(&p.by_name("i").unwrap().static_pad("sink").unwrap(), &mesa);
            p.set_state(gst::State::Playing).unwrap();
            let s = p.by_name("s").unwrap().downcast::<gst_app::AppSink>().unwrap();
            (p, s)
        };
        let quadro = |s: &gst_app::AppSink| s.try_pull_sample(gst::ClockTime::from_mseconds(700)).map(|a| (a.buffer().unwrap().pts().unwrap(), a.buffer().unwrap().map_readable().unwrap().to_vec()));
        let (p, s) = montar();
        assert!(quadro(&s).unwrap().1 != quadro(&s).unwrap().1);
        mesa.pausar(true);
        while s.try_pull_sample(gst::ClockTime::ZERO).is_some() {}
        quadro(&s);
        let (a, b) = (quadro(&s).unwrap(), quadro(&s).unwrap());
        assert!(a.1 == b.1 && a.0 < b.0, "mesma imagem, com o tempo correndo");
        let _ = p.set_state(gst::State::Null);
        let (p, s) = montar();
        assert!(quadro(&s).is_none());
        mesa.pausar(false);
        assert!(quadro(&s).unwrap().1 != quadro(&s).unwrap().1);
        let _ = p.set_state(gst::State::Null);
    }

    fn motor() -> (Motor, Receiver<Evento>) {
        gst::init().unwrap();
        let (tx, rx) = channel();
        let cfg = Config { stun: String::new(), brokers: vec![], ..Default::default() };
        let sinal = Sinal::mudo(Sessao::nova(Identidade::passageira()));
        (Motor::novo(cfg, sinal, tx, Default::default(), Default::default(), Arc::new(|| {}), Arc::new(|_| {})), rx)
    }

    #[test]
    fn so_se_assiste_ao_que_se_escolheu_e_enquanto_durar() {
        let (mut m, _rx) = motor();
        let sala = |m: &mut Motor, id: &str, no_ar: bool| {
            m.de_quem_transmite(json!({"t": "sala", "de": id, "quem": "Ana", "no_ar": no_ar.then_some("Elden Ring")}));
            m.outros.get_mut(id).unwrap().chegou -= Duration::from_secs(5);
            m.cada_segundo(1.0);
            m.outros[id].escolha
        };
        assert_eq!(sala(&mut m, "a", true), None, "a única transmissão não abre sozinha");
        m.tratar(Evento::Assistir("a".into(), true));
        assert_eq!(sala(&mut m, "a", true), Some(true));
        // A rede caiu por um tempo e voltou: a transmissão é a mesma.
        m.outros.get_mut("a").unwrap().visto -= AUSENCIA;
        m.cada_segundo(1.0);
        assert!(m.outros.is_empty());
        assert_eq!(sala(&mut m, "a", true), Some(true));
        // Parou e começou outra.
        assert_eq!(sala(&mut m, "a", false), None);
        assert_eq!(sala(&mut m, "a", true), None);
        // O app dela caiu e voltou com outro id, primeiro sem transmitir.
        m.tratar(Evento::Assistir("a".into(), true));
        m.outros.get_mut("a").unwrap().visto -= Duration::from_secs(3);
        sala(&mut m, "b", false);
        assert_eq!(sala(&mut m, "b", true), None);
    }

    #[test]
    fn jogo_minimizado_vai_ao_ar_quando_a_pessoa_volta() {
        thread_local!(static MINIMIZADO: std::cell::Cell<bool> = const { std::cell::Cell::new(true) });
        let (mut m, _rx) = motor();
        m.tocar = |_| ();
        m.minimizada = |j| j.app == "Jogo" && MINIMIZADO.get();
        let q = Qualidade { altura_max: 360, fps: 30, kbps: 1000 };
        let janela = |app: &str| Janela { id: plataforma::TESTE.into(), app: app.into(), ..Default::default() };
        let ve = |m: &Motor| {
            let p = m.painel.lock().unwrap();
            assert!(p.aviso.is_none() && p.esperando.is_some() == m.espera.is_some());
            (p.no_ar.as_ref().map(|j| j.app.clone()), p.esperando.is_some())
        };
        // O que já estava no ar continua até o jogo voltar.
        m.tratar(Evento::Transmitir(janela("Outro"), q));
        m.tratar(Evento::Transmitir(janela("Jogo"), q));
        m.cada_segundo(1.0);
        m.cada_segundo(1.0);
        assert_eq!(ve(&m), (Some("Outro".into()), true));
        MINIMIZADO.set(false);
        m.cada_segundo(1.0);
        assert_eq!(ve(&m), (Some("Outro".into()), true), "espera o jogo se firmar");
        m.cada_segundo(1.0);
        assert_eq!(ve(&m), (Some("Jogo".into()), false));
        // Mudar a qualidade com ele minimizado também não derruba nada.
        MINIMIZADO.set(true);
        m.tratar(Evento::Transmitir(janela("Jogo"), q));
        assert_eq!(ve(&m), (Some("Jogo".into()), true));
        m.tratar(Evento::Desistir);
        assert_eq!(ve(&m), (Some("Jogo".into()), false));
        m.tratar(Evento::Transmitir(janela("Jogo"), q));
        m.tratar(Evento::Parar);
        MINIMIZADO.set(false);
        m.cada_segundo(1.0);
        m.cada_segundo(1.0);
        assert_eq!(ve(&m), (None, false), "quem parou não volta ao ar sozinho");
        // Não fica armado para sempre.
        MINIMIZADO.set(true);
        m.tratar(Evento::Transmitir(janela("Jogo"), q));
        m.espera.as_mut().unwrap().desde -= ESPERA_MAX;
        m.cada_segundo(1.0);
        let p = m.painel.lock().unwrap();
        assert!(m.espera.is_none() && p.esperando.is_none() && p.no_ar.is_none() && p.aviso.is_some());
    }

    #[test]
    fn quem_transmite_ve_a_propria_imagem_so_quando_quer() {
        let (mut m, rx) = motor();
        let q = Qualidade { altura_max: 480, fps: 30, kbps: 1500 };
        m.tratar(Evento::Transmitir(Janela { id: plataforma::TESTE.into(), app: "Teste".into(), ..Default::default() }, q));
        assert!(m.captura.is_some() && m.painel.lock().unwrap().minha.is_none(), "desligada, não gasta nada");
        m.tratar(Evento::VerMinha(true));
        let comeco = Instant::now();
        let quadros = |m: &Motor| m.painel.lock().unwrap().minha.as_ref().and_then(|t| t.imagem.as_ref()).map_or(0, |i| i.numero.load(Ordering::Relaxed));
        while quadros(&m) < 20 && comeco.elapsed() < Duration::from_secs(20) {
            if let Ok(e) = rx.recv_timeout(Duration::from_millis(20)) {
                let chave = matches!(e, Evento::QuadroChave(_));
                m.tratar(e);
                if let (true, Some(c)) = (chave, &m.captura) {
                    c.pedir_chave();
                }
            }
        }
        assert!(quadros(&m) >= 20, "{:?}", m.painel.lock().unwrap().minha);
        m.tratar(Evento::Parar);
        assert!(m.painel.lock().unwrap().minha.is_none() && m.reflexo.read().unwrap().is_none());
    }

    thread_local!(static TOCADOS: std::cell::RefCell<Vec<Aviso>> = const { std::cell::RefCell::new(vec![]) });
    fn tocados() -> Vec<Aviso> {
        TOCADOS.with(|t| t.take())
    }

    #[test]
    fn cada_aviso_toca_uma_vez_e_na_hora_certa() {
        let (mut m, _rx) = motor();
        m.tocar = |a| TOCADOS.with(|t| t.borrow_mut().push(a));
        let sala = |m: &mut Motor, id: &str, no_ar: bool| m.de_quem_transmite(json!({"t": "sala", "de": id, "quem": id, "no_ar": no_ar.then_some("Jogo")}));
        // Já transmitia quando entramos.
        sala(&mut m, "velha", true);
        // Já estava na sala e começou agora; anúncios repetidos não contam.
        sala(&mut m, "bia", false);
        assert_eq!(tocados(), []);
        sala(&mut m, "bia", true);
        sala(&mut m, "bia", true);
        assert_eq!(tocados(), [Aviso::AoVivo]);
        // O nosso sinal caiu e todos reaparecem.
        m.na_sala = Some(Instant::now() - Duration::from_secs(60));
        m.outros.clear();
        sala(&mut m, "bia", true);
        assert_eq!(tocados(), []);
        // Parou e voltou; e alguém chega transmitindo.
        sala(&mut m, "bia", false);
        sala(&mut m, "bia", true);
        sala(&mut m, "caio", true);
        assert_eq!(tocados(), [Aviso::AoVivo, Aviso::AoVivo]);

        let q = Qualidade { altura_max: 360, fps: 30, kbps: 1000 };
        let teste = || Janela { id: plataforma::TESTE.into(), app: "Teste".into(), ..Default::default() };
        let eu = m.eu.clone();
        let oi = |m: &mut Motor, ver: &[&str]| m.de_quem_assiste(json!({"t": "oi", "d": "ana", "nome": "Ana", "ver": ver}));
        m.tratar(Evento::Transmitir(teste(), q));
        // Trocar o que se transmite não é começar de novo.
        m.tratar(Evento::Transmitir(teste(), q));
        assert_eq!(tocados(), [Aviso::Comecei]);
        oi(&mut m, &[]);
        m.avisar_plateia();
        assert_eq!(tocados(), [], "está na sala, mas não assiste");
        oi(&mut m, &[&eu]);
        m.presentes.get_mut("ana").unwrap().ligado = true;
        m.avisar_plateia();
        m.avisar_plateia();
        assert_eq!(tocados(), [Aviso::Entrou]);
        // Uma queda curta passa em silêncio; uma longa é saída.
        m.presentes.get_mut("ana").unwrap().ligado = false;
        m.avisar_plateia();
        assert_eq!(tocados(), []);
        *m.na_plateia.get_mut("ana").unwrap() = Instant::now() - Duration::from_secs(10);
        m.avisar_plateia();
        assert_eq!(tocados(), [Aviso::Saiu]);
        m.presentes.get_mut("ana").unwrap().ligado = true;
        m.avisar_plateia();
        oi(&mut m, &[]);
        m.avisar_plateia();
        assert_eq!(tocados(), [Aviso::Entrou, Aviso::Saiu]);
        m.tratar(Evento::Parar);
        m.tratar(Evento::Parar);
        m.avisar_plateia();
        assert_eq!(tocados(), [Aviso::Encerrei]);
    }

    #[test]
    fn cada_transmissao_de_cada_pessoa_volta_no_volume_que_demos() {
        let (mut m, _rx) = motor();
        let sala = |m: &mut Motor, id: &str, c: &str, app: Option<&str>| m.de_quem_transmite(json!({"t": "sala", "de": id, "quem": c, "no_ar": app, "c": c}));
        let volume = |m: &Motor, id: &str| m.outros[id].volume;
        sala(&mut m, "a1", "ana", Some("Elden Ring"));
        assert_eq!(volume(&m, "a1"), 1.0);
        m.tratar(Evento::Volume("a1".into(), 1.5));
        // Trocar de janela para algo que nunca ouvimos não muda nada.
        sala(&mut m, "a1", "ana", Some("Valorant"));
        assert_eq!(volume(&m, "a1"), 1.5);
        m.tratar(Evento::Volume("a1".into(), 0.4));
        sala(&mut m, "a1", "ana", Some("Elden Ring"));
        assert_eq!(volume(&m, "a1"), 1.5);
        // Outra pessoa com o mesmo jogo tem o volume dela.
        sala(&mut m, "b1", "bia", Some("Elden Ring"));
        assert_eq!(volume(&m, "b1"), 1.0);
        // Dias depois, em outra sessão: cada uma no seu, e o que é novo no último.
        m.outros.clear();
        sala(&mut m, "a9", "ana", None);
        sala(&mut m, "a9", "ana", Some("Elden Ring"));
        assert_eq!(volume(&m, "a9"), 1.5);
        sala(&mut m, "a9", "ana", None);
        sala(&mut m, "a9", "ana", Some("Minecraft"));
        assert_eq!(volume(&m, "a9"), 0.4);
        // O aviso que se repete não desfaz o que a pessoa acabou de mudar.
        m.tratar(Evento::Volume("a9".into(), 2.0));
        sala(&mut m, "a9", "ana", Some("Minecraft"));
        assert_eq!(volume(&m, "a9"), 2.0);
    }

    #[test]
    fn quem_volta_com_outro_id_nao_aparece_duas_vezes() {
        let (mut m, _rx) = motor();
        let oi = |m: &mut Motor, id: &str, c: &str| m.de_quem_assiste(json!({"t": "oi", "d": id, "nome": "Ana", "ver": [], "c": c}));
        let sala = |m: &mut Motor, id: &str, c: &str| m.de_quem_transmite(json!({"t": "sala", "de": id, "quem": "Ana", "no_ar": "Elden Ring", "c": c}));
        let ids = |m: &Motor| {
            let mut v: Vec<String> = m.presentes.keys().chain(m.outros.keys()).cloned().collect();
            v.sort();
            v.dedup();
            v
        };
        // O app caiu e reabriu: a escolha e o volume passam para o id novo.
        oi(&mut m, "a1", "ana");
        sala(&mut m, "a1", "ana");
        let o = m.outros.get_mut("a1").unwrap();
        (o.escolha, o.volume) = (Some(true), 1.5);
        oi(&mut m, "a2", "ana");
        sala(&mut m, "a2", "ana");
        assert_eq!(ids(&m), ["a2"]);
        assert_eq!((m.outros["a2"].escolha, m.outros["a2"].volume), (Some(true), 1.5));
        // Mensagens atrasadas do id antigo, ou de quem já saiu, não contam.
        oi(&mut m, "a1", "ana");
        sala(&mut m, "a1", "ana");
        assert_eq!(ids(&m), ["a2"]);
        m.de_quem_transmite(json!({"t": "fechou", "de": "a2"}));
        m.de_quem_assiste(json!({"t": "tchau", "d": "a2"}));
        oi(&mut m, "a2", "ana");
        assert!(ids(&m).is_empty());
        // Só assistindo, sem nunca se anunciar.
        oi(&mut m, "p1", "pagina");
        oi(&mut m, "p2", "pagina");
        assert_eq!(ids(&m), ["p2"]);
        // Duas pessoas de mesmo nome continuam sendo duas.
        oi(&mut m, "x", "outra");
        m.cada_segundo(1.0);
        assert_eq!(ids(&m), ["p2", "x"]);
        // Versão antiga: o que se calou sai antes, se o homônimo está falando.
        m.presentes.remove("p2");
        for id in ["v1", "v2"] {
            m.de_quem_assiste(json!({"t": "oi", "d": id, "nome": "Leo", "ver": []}));
        }
        m.presentes.get_mut("v1").unwrap().visto = Instant::now() - Duration::from_secs(21);
        m.presentes.get_mut("x").unwrap().visto = Instant::now() - Duration::from_secs(21);
        m.cada_segundo(1.0);
        assert_eq!(ids(&m), ["v2", "x"]);
    }

    #[test]
    fn nome_da_sala_e_de_quem_a_criou_e_senha_errada_se_nota() {
        let (mut m, _rx) = motor();
        let entrar = |m: &mut Motor, minha| m.tratar(Evento::Entrar(Destino { segredo: "k7m2p-9xq4t".into(), senha: "abacate".into(), minha, ..Default::default() }));
        let onde = |m: &Motor| m.painel.lock().unwrap().sala.clone().unwrap();
        let sala = |m: &mut Motor, id: &str, nome: &str, dono: bool| m.de_quem_transmite(json!({"t": "sala", "de": id, "quem": id, "nome_sala": nome, "dono": dono}));
        let ilegivel = |m: &mut Motor| {
            m.de_quem_assiste(json!({"t": "ilegivel"}));
            *m.ouvidos.estranhos.as_mut().unwrap() -= DUVIDA + Duration::from_millis(1);
            m.cada_segundo(1.0);
        };
        entrar(&mut m, false);
        m.de_quem_assiste(json!({"t": "ilegivel"}));
        assert!(!onde(&m).senha_errada, "quem tem a certa pode falar logo depois");
        ilegivel(&mut m);
        assert!(onde(&m).com_senha && onde(&m).senha_errada);
        sala(&mut m, "bia", "Antigo", false);
        assert_eq!((onde(&m).nome.as_str(), onde(&m).senha_errada), ("Antigo", true), "outro com a mesma senha não prova nada");
        sala(&mut m, "ana", "Jogatina", true);
        sala(&mut m, "bia", "Antigo", false);
        assert_eq!(onde(&m).nome, "Jogatina");
        ilegivel(&mut m);
        assert!(!onde(&m).senha_errada, "quem erra agora é outra pessoa");
        m.tratar(Evento::Entrar(Destino { segredo: "k7m2p-9xq4t".into(), ..Default::default() }));
        sala(&mut m, "bia", "", false);
        ilegivel(&mut m);
        assert!(onde(&m).senha_errada, "duas pessoas sem a senha se entendem, e nem por isso estão certas");
        sala(&mut m, "ana", "Jogatina", true);
        assert!(!onde(&m).senha_errada);
        m.de_quem_transmite(json!({"t": "senha", "de": "ana"}));
        sala(&mut m, "bia", "", false);
        assert!(onde(&m).senha_errada, "a senha mudou");
        entrar(&mut m, true);
        ilegivel(&mut m);
        sala(&mut m, "bia", "Outro", true);
        assert!(onde(&m).nome.is_empty() && !onde(&m).senha_errada, "na nossa sala, quem manda somos nós");
        m.tratar(Evento::SairDaSala);
        let p = m.painel.lock().unwrap();
        assert!(p.sala.is_none() && p.pessoas.is_empty() && p.transmissoes.is_empty());
    }

    #[test]
    fn cara_da_sala_e_de_quem_a_criou_e_os_outros_a_lembram() {
        let (mut m, _rx) = motor();
        let (foto, outra) = (crate::retrato::de_teste([200, 40, 40]), crate::retrato::de_teste([40, 40, 200]));
        let entrar = |m: &mut Motor, d: Destino| m.tratar(Evento::Entrar(Destino { segredo: "k7m2p-9xq4t".into(), ..d }));
        let onde = |m: &Motor| m.painel.lock().unwrap().sala.clone().unwrap();
        let sala = |m: &mut Motor, id: &str, av: &str, cor: &str, v: u64, dono: bool| m.de_quem_transmite(json!({"t": "sala", "de": id, "quem": id, "dono": dono, "cara": {"av": av, "cor": cor, "v": v}}));
        entrar(&mut m, Destino::default());
        sala(&mut m, "bia", &outra.hash, "010203", 5, false);
        assert_eq!((onde(&m).rosto.avatar, onde(&m).cara), (outra.hash.clone(), 5), "quem chega sabe pelos outros");
        sala(&mut m, "ana", &foto.hash, "c18ae0", 9, true);
        sala(&mut m, "bia", &outra.hash, "010203", 5, false);
        sala(&mut m, "caio", &outra.hash, "010203", u64::MAX, false);
        assert_eq!((onde(&m).rosto, onde(&m).cara), (Rosto { avatar: foto.hash.clone(), cor: Some([0xc1, 0x8a, 0xe0]) }, 9));
        m.cada_segundo(1.0);
        assert!(m.avatares_pedidos.contains_key(&foto.hash));
        m.de_quem_transmite(json!({"t": "avatar", "de": "ana", "av": foto.hash, "img": foto.em_base64()}));
        m.cada_segundo(1.0);
        assert!(m.painel.lock().unwrap().avatares.contains_key(&foto.hash));
        // Uma versão antiga não fala disso, e a sala continua como estava.
        m.de_quem_transmite(json!({"t": "sala", "de": "ana", "quem": "ana", "dono": true}));
        assert_eq!(onde(&m).cara, 9);
        sala(&mut m, "ana", "", "", 10, true);
        m.cada_segundo(1.0);
        assert!(onde(&m).rosto == Rosto::default() && m.avatares.is_empty(), "quem criou tirou");
        // Na nossa, ninguém manda além de nós, e a foto já vem dos ajustes.
        entrar(&mut m, Destino { minha: true, avatar: foto.em_base64().into(), cor: Some([1, 2, 3]), cara: 3, ..Default::default() });
        sala(&mut m, "bia", &outra.hash, "010203", 50, true);
        assert_eq!((onde(&m).rosto, onde(&m).cara), (Rosto { avatar: foto.hash.clone(), cor: Some([1, 2, 3]) }, 3));
        assert!(m.avatares.contains_key(&foto.hash));
        m.de_quem_assiste(json!({"t": "avatar?", "d": "z", "av": foto.hash}));
        assert!(m.avatares_enviados.contains_key(&foto.hash));
        m.tratar(Evento::CaraDaSala(None, None, 4));
        assert_eq!((onde(&m).rosto, onde(&m).cara), (Rosto::default(), 4));
    }

    #[test]
    fn conexao_bloqueada_se_tenta_ate_dar_certo_ou_cancelar() {
        let (mut m, _rx) = motor();
        m.de_quem_transmite(json!({"t": "sala", "de": "bia", "quem": "Bia", "no_ar": "Jogo"}));
        m.tratar(Evento::Assistir("bia".into(), true));
        let vencer = |m: &mut Motor| {
            m.outros.get_mut("bia").unwrap().pedido -= PRAZO + Duration::from_secs(1);
            m.cada_segundo(1.0);
            m.outros["bia"].pedido.elapsed() < Duration::from_secs(1)
        };
        assert!(vencer(&mut m), "a oferta se perdeu: pede outra");
        let oferta = |m: &mut Motor, s: u64| m.de_quem_transmite(json!({"t": "oferta", "de": "bia", "s": s, "sdp": "v=0\r\no=- 1 1 IN IP4 0.0.0.0\r\ns=-\r\nt=0 0\r\n"}));
        for s in 1..=3 {
            oferta(&mut m, s);
            assert!(m.outros["bia"].recepcao.is_some());
            assert!(vencer(&mut m) && m.outros["bia"].recepcao.is_none(), "passou do prazo: larga esta e pede outra");
        }
        let t = m.painel.lock().unwrap().transmissoes[0].clone();
        assert_eq!((t.tentativa, t.problema.as_deref()), (3, Some(BLOQUEIO)));
        // Falhar na hora não vira uma rajada de pedidos.
        oferta(&mut m, 4);
        m.tratar(Evento::Recebendo("bia".into(), 4, Pc::Failed));
        assert!(m.outros["bia"].pedir_ja);
        m.cada_segundo(1.0);
        assert!(!m.outros["bia"].pedir_ja);
        oferta(&mut m, 5);
        m.tratar(Evento::Recebendo("bia".into(), 5, Pc::Connected));
        assert!(m.outros["bia"].ligada && m.outros["bia"].problema.is_none() && m.outros["bia"].insistencia.vezes == 0);
        // Caiu, voltou a tentar, e a pessoa desistiu.
        m.tratar(Evento::Recebendo("bia".into(), 5, Pc::Failed));
        oferta(&mut m, 6);
        m.tratar(Evento::Assistir("bia".into(), false));
        assert_eq!((m.outros["bia"].insistencia.vezes, m.outros["bia"].recepcao.is_none()), (0, true));
        assert!(!vencer(&mut m), "cancelada, não insiste mais");

        let mut i = Insistencia::nova("recebendo de bia".into());
        assert_eq!(i.terminou("conectou com"), None);
        (0..3).for_each(|_| i.tentou());
        assert_eq!(i.terminou("conectou com").unwrap(), "recebendo de bia: conectou com 3 tentativas, em 0 s");
    }

    #[test]
    fn mensagem_atrasada_nao_desfaz_a_mais_nova() {
        let (mut m, _rx) = motor();
        let sala = |m: &mut Motor, pausa: bool, h: u64| m.de_quem_transmite(json!({"t": "sala", "de": "bia", "quem": "Bia", "no_ar": "Jogo", "pausa": pausa, "h": h}));
        sala(&mut m, true, 100);
        sala(&mut m, false, 200);
        sala(&mut m, true, 150);
        assert!(!m.outros["bia"].pausada, "a pausa antiga chegou depois da retomada");
        sala(&mut m, true, 200);
        assert!(m.outros["bia"].pausada, "no mesmo instante vale a ordem de chegada");
        let eu = m.eu.clone();
        let oi = |m: &mut Motor, ver: Value, h: u64| m.de_quem_assiste(json!({"t": "oi", "d": "leo", "nome": "Leo", "ver": ver, "h": h}));
        oi(&mut m, json!([eu]), 20);
        oi(&mut m, json!([]), 10);
        assert!(m.presentes["leo"].quer, "o pedido antigo não desliga quem já assiste");
        oi(&mut m, json!([]), 30);
        assert!(!m.presentes["leo"].quer);
    }

    #[test]
    fn rabisco_so_com_permissao_e_a_todos_que_assistem() {
        let (mut m, _rx) = motor();
        m.tocar = |_| ();
        let risco = |n: u32| {
            let mut v = crate::riscos::mensagem(n, 0, [255, 0, 0], 74, &[[1, 2], [3, 4]]);
            (v["d"], v["a"]) = (json!("ana"), json!(null));
            v
        };
        let quantos = |m: &Motor| m.riscos.lock().unwrap().riscos.len();
        m.de_quem_assiste(json!({"t": "oi", "d": "ana", "nome": "Ana", "ver": [m.eu.clone()]}));
        m.tratar(Evento::Transmitir(Janela::de_teste(), Qualidade { altura_max: 360, fps: 30, kbps: 1000 }));
        m.presentes.get_mut("ana").unwrap().ligado = true;
        m.de_quem_assiste(risco(1));
        assert_eq!(quantos(&m), 0, "desligado por padrão");
        assert!(m.camada.is_none());
        m.tratar(Evento::Rabiscos(Some(10)));
        m.de_quem_assiste(risco(1));
        assert_eq!((quantos(&m), m.riscos.lock().unwrap().dura.as_secs()), (1, 10));
        m.presentes.get_mut("ana").unwrap().ligado = false;
        m.de_quem_assiste(risco(2));
        assert_eq!(quantos(&m), 1, "só quem está assistindo");
        let p = m.presentes.get_mut("ana").unwrap();
        (p.ligado, p.ritmo) = (true, (Instant::now(), 0));
        for n in 0..200 {
            m.de_quem_assiste(risco(n));
        }
        assert_eq!(m.riscos.lock().unwrap().riscos.iter().map(|r| r.n).max(), Some(RISCOS_POR_SEGUNDO - 1));
        m.tratar(Evento::LimparRabiscos);
        assert_eq!(quantos(&m), 0);
        m.presentes.get_mut("ana").unwrap().ritmo.1 = 0;
        m.de_quem_assiste(risco(1));
        m.tratar(Evento::Rabiscos(None));
        assert_eq!(quantos(&m), 0, "desligar apaga");
        m.tratar(Evento::Parar);

        // Do outro lado: os de quem transmite valem, os que voltam para nós não.
        let sala = |rab: Value| json!({"t": "sala", "de": "bia", "quem": "Bia", "no_ar": "Jogo", "rab": rab});
        let repassado = |quem: &str| {
            let mut v = risco(5);
            (v["de"], v["q"]) = (json!("bia"), json!(quem));
            v
        };
        let vejo = |m: &Motor| m.painel.lock().unwrap().transmissoes[0].riscos.lock().unwrap().riscos.len();
        m.de_quem_transmite(sala(json!(3)));
        m.de_quem_transmite(repassado("caio"));
        assert_eq!(vejo(&m), 0, "ainda não assistimos");
        m.tratar(Evento::Assistir("bia".into(), true));
        assert!(m.painel.lock().unwrap().transmissoes[0].rabiscavel);
        m.de_quem_transmite(repassado("caio"));
        let eu = m.eu.clone();
        m.de_quem_transmite(repassado(&eu));
        assert_eq!(vejo(&m), 1);
        m.de_quem_transmite(json!({"t": "apaga", "de": "bia", "q": "caio", "r": [4]}));
        assert_eq!(vejo(&m), 1);
        m.de_quem_transmite(json!({"t": "apaga", "de": "bia", "q": "caio", "r": [5]}));
        assert_eq!(vejo(&m), 0);
        m.de_quem_transmite(repassado("caio"));
        m.de_quem_transmite(sala(json!(null)));
        assert_eq!(vejo(&m), 0);
        assert!(!m.painel.lock().unwrap().transmissoes[0].rabiscavel);
    }

    #[test]
    fn avatar_se_pede_uma_vez_e_so_vale_o_anunciado() {
        let (mut m, _rx) = motor();
        let (ana, falso) = (crate::retrato::de_teste([200, 40, 40]), crate::retrato::de_teste([40, 40, 200]));
        let oi = |m: &mut Motor, av: &str| m.de_quem_assiste(json!({"t": "oi", "d": "ana", "nome": "Ana", "ver": ["bia"], "av": av, "cor": "c18ae0"}));
        let chega = |m: &mut Motor, av: &str, r: &Retrato| m.de_quem_transmite(json!({"t": "avatar", "de": "x", "av": av, "img": r.em_base64()}));
        let tem = |m: &Motor| m.painel.lock().unwrap().avatares.contains_key(&ana.hash);
        chega(&mut m, &ana.hash, &ana);
        assert!(!tem(&m), "de quem não está na sala não se guarda");
        oi(&mut m, &ana.hash);
        m.cada_segundo(1.0);
        assert!(m.avatares_pedidos.contains_key(&ana.hash));
        chega(&mut m, &ana.hash, &falso);
        assert!(!tem(&m));
        // Pode vir por qualquer pessoa que o tenha, em qualquer das direções.
        m.de_quem_assiste(json!({"t": "avatar", "d": "y", "av": ana.hash, "img": ana.em_base64()}));
        assert!(tem(&m));
        m.cada_segundo(1.0);
        let p = m.painel.lock().unwrap().pessoas[0].clone();
        assert_eq!((p.rosto, p.vendo), (Rosto { avatar: ana.hash.clone(), cor: Some([0xc1, 0x8a, 0xe0]) }, vec!["bia".to_string()]));
        // Quem o tem repassa, mas não a cada um que pede junto.
        m.de_quem_assiste(json!({"t": "avatar?", "d": "z", "av": ana.hash}));
        let t = m.avatares_enviados[&ana.hash];
        m.de_quem_transmite(json!({"t": "avatar?", "de": "w", "av": ana.hash}));
        assert_eq!(m.avatares_enviados[&ana.hash], t);
        oi(&mut m, "../nada");
        m.cada_segundo(1.0);
        assert!(!tem(&m) && m.avatares_pedidos.len() == 1 && m.presentes["ana"].rosto.avatar.is_empty(), "trocou por nenhum: o antigo se esquece");
    }

    /// Como chega do sinal: já conferida, com a pessoa que assinou em `#`.
    fn chega(m: &mut Motor, d: Direcao, mut v: Value) {
        v["i"] = json!("1");
        m.tratar(Evento::Sinal(m.entrada, d, v));
    }
    fn oi_de(m: &mut Motor, id: &str, pessoa: &str, ver: bool) {
        let ver = if ver { vec![m.eu.clone()] } else { vec![] };
        chega(m, Direcao::AQuemTransmite, json!({"t": "oi", "d": id, "#": pessoa, "nome": id, "ver": ver, "c": format!("c-{id}")}));
    }
    fn sala_de_(m: &mut Motor, id: &str, pessoa: &str, mais: Value) {
        let mut v = json!({"t": "sala", "de": id, "#": pessoa, "quem": id, "no_ar": "Jogo", "c": format!("c-{id}")});
        v.as_object_mut().unwrap().extend(mais.as_object().unwrap().clone());
        chega(m, Direcao::AQuemAssiste, v);
    }
    fn no_ar(m: &mut Motor) {
        m.tocar = |_| ();
        m.tratar(Evento::Transmitir(Janela::de_teste(), Qualidade { altura_max: 360, fps: 30, kbps: 1000 }));
    }
    fn conhecida(chave: &str, relacao: Relacao) -> Conhecida {
        Conhecida { chave: chave.into(), nome: chave.into(), relacao }
    }

    #[test]
    fn bloqueada_some_dos_dois_lados_e_nao_volta_com_outro_id() {
        let (mut m, _rx) = motor();
        no_ar(&mut m);
        oi_de(&mut m, "k1", "ana", true);
        sala_de_(&mut m, "k1", "ana", json!({}));
        oi_de(&mut m, "00", "", true);
        assert!(m.presentes["k1"].conexao.is_some() && m.presentes["00"].conexao.is_some());
        let lista = vec![conhecida("ana", Relacao::Bloqueada), conhecida("c:c-00", Relacao::Bloqueada)];
        m.tratar(Evento::Pessoas(lista, QuemVe::Todos));
        assert!(m.presentes.is_empty() && m.outros.is_empty() && m.plateia.read().unwrap().is_empty());
        oi_de(&mut m, "k2", "ana", true);
        sala_de_(&mut m, "k2", "ana", json!({}));
        chega(&mut m, Direcao::AQuemTransmite, json!({"t": "refazer", "d": "k2", "#": "ana"}));
        // Da 1.x, com outro id e a mesma cópia.
        chega(&mut m, Direcao::AQuemTransmite, json!({"t": "oi", "d": "01", "nome": "x", "c": "c-00"}));
        assert!(m.presentes.is_empty() && m.outros.is_empty());
        m.tratar(Evento::Pessoas(vec![], QuemVe::Todos));
        oi_de(&mut m, "k2", "ana", true);
        assert!(m.presentes["k2"].conexao.is_some(), "desbloqueada, volta sozinha");
        m.tratar(Evento::Parar);
    }

    #[test]
    fn so_assiste_quem_a_pessoa_deixa() {
        let (mut m, _rx) = motor();
        no_ar(&mut m);
        let ve = |m: &Motor, id: &str| m.presentes[id].conexao.is_some();
        let pedidos = |m: &Motor| m.painel.lock().unwrap().pedidos.iter().map(|p| p.id.clone()).collect::<Vec<_>>();
        oi_de(&mut m, "k0", "antiga", true);
        m.tratar(Evento::Pessoas(vec![conhecida("ana", Relacao::Amiga)], QuemVe::Perguntar));
        assert!(ve(&m, "k0") && pedidos(&m).is_empty(), "quem já assistia continua");
        oi_de(&mut m, "k1", "ana", true);
        oi_de(&mut m, "k2", "bia", true);
        oi_de(&mut m, "k2", "bia", true);
        oi_de(&mut m, "k3", "caio", true);
        oi_de(&mut m, "04", "", true);
        assert!(ve(&m, "k1") && !ve(&m, "k2") && !ve(&m, "04"));
        assert_eq!(pedidos(&m), ["k2", "k3", "04"]);
        m.tratar(Evento::Decidir("k2".into(), true));
        m.tratar(Evento::Decidir("k3".into(), false));
        assert!(ve(&m, "k2") && !ve(&m, "k3") && !m.presentes["k3"].quer);
        // Pedir de novo não muda a resposta, nem com outro id.
        oi_de(&mut m, "k5", "caio", true);
        assert!(!ve(&m, "k5") && pedidos(&m) == ["04"]);
        // Desistiu de pedir.
        oi_de(&mut m, "04", "", false);
        assert!(pedidos(&m).is_empty());
        m.tratar(Evento::TirarDaPlateia("k2".into()));
        oi_de(&mut m, "k2", "bia", true);
        assert!(!ve(&m, "k2"));
        m.tratar(Evento::Pessoas(vec![conhecida("ana", Relacao::Amiga)], QuemVe::Amigos));
        assert!(ve(&m, "k1") && ve(&m, "k0"), "deixado antes, continua");
        oi_de(&mut m, "k6", "duda", true);
        assert!(!ve(&m, "k6") && pedidos(&m).is_empty());
        // Virou amigo: o "não" de antes deixa de valer.
        m.tratar(Evento::Pessoas(vec![conhecida("ana", Relacao::Amiga), conhecida("bia", Relacao::Amiga)], QuemVe::Amigos));
        oi_de(&mut m, "k2", "bia", true);
        assert!(ve(&m, "k2"));
        m.tratar(Evento::Parar);
    }

    #[test]
    fn repetir_a_copia_de_alguem_nao_o_tira_da_sala() {
        let (mut m, _rx) = motor();
        let oi = |m: &mut Motor, id: &str, pessoa: &str| chega(m, Direcao::AQuemTransmite, json!({"t": "oi", "d": id, "#": pessoa, "nome": "Ana", "ver": [], "c": "a mesma"}));
        oi(&mut m, "00", "");
        oi(&mut m, "k1", "ana");
        assert!(!m.presentes.contains_key("00"), "atualizou o app: a mesma cópia agora com identidade");
        oi(&mut m, "k2", "eva");
        oi(&mut m, "01", "");
        assert!(m.presentes.contains_key("k1") && m.presentes.len() == 3);
        oi(&mut m, "k3", "ana");
        assert!(!m.presentes.contains_key("k1") && m.presentes.contains_key("k3"));
    }

    #[test]
    fn primeira_identidade_dona_fica_marcada() {
        let (mut m, _rx) = motor();
        m.tratar(Evento::Entrar(Destino { segredo: "k7m2p-9xq4t".into(), ..Default::default() }));
        let onde = |m: &Motor| m.painel.lock().unwrap().sala.clone().unwrap();
        sala_de_(&mut m, "00", "", json!({"dono": true, "nome_sala": "Da 1.5"}));
        assert_eq!((onde(&m).nome.as_str(), onde(&m).dono.as_str()), ("Da 1.5", ""));
        sala_de_(&mut m, "k1", "ana", json!({"dono": true, "nome_sala": "Jogatina"}));
        for (id, quem) in [("k2", "eva"), ("01", "")] {
            sala_de_(&mut m, id, quem, json!({"dono": true, "nome_sala": "Tomada"}));
            chega(&mut m, Direcao::AQuemAssiste, json!({"t": "senha", "de": id, "#": quem}));
        }
        assert_eq!((onde(&m).nome.as_str(), onde(&m).dono.as_str(), m.ouvidos.trocou), ("Jogatina", "ana", false));
        // O código novo só vale de quem a criou, e só em particular.
        let mudou = |m: &mut Motor, id: &str, quem: &str| chega(m, Direcao::AQuemAssiste, json!({"t": "mudou", "de": id, "#": quem, "codigo": "00000-00000", "selada": true}));
        mudou(&mut m, "k2", "eva");
        mudou(&mut m, "k1", "ana");
        assert!(m.painel.lock().unwrap().codigo_novo.is_none());
    }

    #[test]
    fn oferta_so_quem_assiste_le_e_codigo_novo_so_quem_fica() {
        let (mut m, _rx) = motor();
        m.cfg.turn = "turn://u:s@h:1".into();
        m.tratar(Evento::Entrar(Destino { segredo: "k7m2p-9xq4t".into(), minha: true, ..Default::default() }));
        let ana = Sessao::nova(Identidade::passageira());
        let oi = |m: &mut Motor, s: &Sessao| chega(m, Direcao::AQuemTransmite, json!({"t": "oi", "d": s.id, "#": s.identidade.pessoa, "nome": "Ana", "ver": [], "dh": s.dh()}));
        oi(&mut m, &ana);
        let par = ana.par(m.sinal.sessao.dh(), &m.eu).unwrap();
        let v = m.selar(&ana.id, json!({"t": "oferta", "s": 3, "sdp": "segredo"}));
        assert!(!v.to_string().contains("segredo") && v["s"] == 3);
        let v = par.abrir(v["z"].as_str().unwrap()).unwrap();
        assert_eq!((v["sdp"].as_str(), v["turn"].as_str()), (Some("segredo"), Some("turn://u:s@h:1")));
        assert_eq!(m.selar("00", json!({"t": "ice", "c": "x"}))["c"], "x", "a 1.x não tem como");
        // De lá para cá; o que vem fechado não muda quem fala.
        let z = par.fechar(&json!({"t": "ice", "c": "rota", "d": "outro", "#": "outro"}));
        let v = m.filtrar(json!({"t": "ice", "d": ana.id, "#": ana.identidade.pessoa, "i": "1", "z": z})).unwrap();
        assert_eq!((v["c"].as_str(), v["d"].as_str(), v["#"].as_str(), v["selada"].as_bool()), (Some("rota"), Some(&*ana.id), Some(&*ana.identidade.pessoa), Some(true)));
        assert!(m.filtrar(json!({"t": "ice", "d": ana.id, "#": ana.identidade.pessoa, "i": "1", "z": "AAAA"})).is_none());

        let eva = Sessao::nova(Identidade::passageira());
        oi(&mut m, &eva);
        m.tratar(Evento::Expulsar(eva.id.clone()));
        assert!(!m.presentes.contains_key(&eva.id));
        let (codigo, fora, _) = m.expulsao.clone().unwrap();
        assert_eq!((fora, m.painel.lock().unwrap().codigo_novo.is_none()), (eva.identidade.pessoa.clone(), true), "primeiro conta a quem fica");
        (0..3).for_each(|_| m.cada_segundo(1.0));
        assert_eq!(m.painel.lock().unwrap().codigo_novo.as_ref(), Some(&codigo));
    }

    #[test]
    fn sala_fechada_so_entende_quem_foi_aprovado() {
        let (mut m, _rx) = motor();
        no_ar(&mut m);
        let pedidos = |m: &Motor| m.painel.lock().unwrap().pedidos.iter().map(|p| (p.id.clone(), p.entrar)).collect::<Vec<_>>();
        m.tratar(Evento::Entrar(Destino { segredo: "k7m2p-9xq4t".into(), minha: true, ..Default::default() }));
        let eu = m.identidade.pessoa.clone();
        assert!(m.regra.is_null());
        oi_de(&mut m, "k1", "ana", true);
        oi_de(&mut m, "00", "", true);
        m.tratar(Evento::Regras(Regras { fechada: true, ..Default::default() }));
        assert!(m.presentes.contains_key("k1") && !m.presentes.contains_key("00"), "quem estava fica, menos quem não prova quem é");
        oi_de(&mut m, "k2", "bia", true);
        oi_de(&mut m, "k3", "caio", true);
        oi_de(&mut m, "00", "", true);
        assert_eq!((pedidos(&m), m.presentes.len()), (vec![("k2".into(), true), ("k3".into(), true)], 1));
        // O anúncio de quem espera não tira o pedido; a despedida, sim.
        sala_de_(&mut m, "k2", "bia", json!({}));
        m.cuidar_das_pessoas();
        assert!(pedidos(&m).len() == 2 && m.outros.is_empty());
        oi_de(&mut m, "k5", "duda", false);
        chega(&mut m, Direcao::AQuemTransmite, json!({"t": "tchau", "d": "k5", "#": "duda"}));
        m.cuidar_das_pessoas();
        assert_eq!(pedidos(&m).len(), 2, "quem foi embora não espera mais");
        m.tratar(Evento::Decidir("k2".into(), true));
        m.tratar(Evento::Decidir("k3".into(), false));
        oi_de(&mut m, "k2", "bia", true);
        oi_de(&mut m, "k3", "caio", true);
        assert!(m.presentes["k2"].conexao.is_some() && !m.presentes.contains_key("k3") && pedidos(&m).is_empty());
        m.tratar(Evento::Pessoas(vec![conhecida("leo", Relacao::Amiga)], QuemVe::Todos));
        oi_de(&mut m, "k4", "leo", false);
        oi_de(&mut m, "k4", "leo", false);
        assert!(m.presentes.contains_key("k4"), "amigo de quem criou entra direto");
        let regra = m.regra.clone();
        m.tratar(Evento::Parar);

        // Do outro lado da porta.
        let (mut b, _rx) = motor();
        b.tratar(Evento::Entrar(Destino { segredo: "k7m2p-9xq4t".into(), dono: eu.clone(), ..Default::default() }));
        let fora = |b: &Motor| b.painel.lock().unwrap().sala.as_ref().unwrap().do_lado_de_fora;
        sala_de_(&mut b, "k1", "ana", json!({}));
        assert!(!fora(&b) && b.painel.lock().unwrap().transmissoes.len() == 1);
        // Assinada por outra pessoa, ou mudada no caminho.
        let falsa = Identidade::passageira().assinar_regra(&b.sinal.sala, r#"{"v":9,"fechada":true,"dentro":[]}"#);
        let mut mexida = regra.clone();
        mexida["x"] = json!(regra["x"].as_str().unwrap().replace("ana", "eva"));
        for r in [falsa, mexida] {
            sala_de_(&mut b, "k9", "eva", json!({"regra": r, "dono": true}));
            assert!(!fora(&b));
        }
        sala_de_(&mut b, "k1", "ana", json!({"regra": regra}));
        assert!(fora(&b) && b.painel.lock().unwrap().transmissoes.is_empty());
        assert_eq!(b.regra, regra, "repassa a quem chegar");
        // Aprovada agora, e uma regra velha não desfaz.
        let nova = |v: u64, dentro: &str| m.identidade.assinar_regra(&m.sinal.sala, &json!({"v": v, "fechada": true, "dentro": ["ana", dentro]}).to_string());
        let ela = b.identidade.pessoa.clone();
        sala_de_(&mut b, "k1", "ana", json!({"regra": nova(agora_unix() + 100, &ela)}));
        assert!(!fora(&b));
        sala_de_(&mut b, "k1", "ana", json!({"regra": regra}));
        assert!(!fora(&b));
        oi_de(&mut b, "k3", "caio", false);
        assert!(!b.presentes.contains_key("k3"), "todos da sala cumprem, não só quem a criou");
    }

    #[test]
    fn mudanca_se_repete_duas_vezes() {
        let (mut m, _rx) = motor();
        m.anunciar_mudanca();
        let ecos: Vec<u8> = (0..5).map(|_| { m.cada_segundo(1.0); m.ecos }).collect();
        assert_eq!(ecos, [2, 1, 0, 0, 0]);
    }

    #[test]
    fn nome_novo_troca_o_antigo_na_hora() {
        let (mut m, _rx) = motor();
        for n in ["Bia", "Beatriz"] {
            m.de_quem_assiste(json!({"t": "oi", "d": "x", "nome": n, "ver": []}));
            m.de_quem_transmite(json!({"t": "sala", "de": "x", "quem": n, "no_ar": "Elden Ring"}));
            assert_eq!((m.presentes["x"].nome.as_str(), m.outros["x"].nome.as_str()), (n, n));
        }
    }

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
