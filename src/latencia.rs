//! Quanto tempo a imagem leva da captura em quem transmite até a nossa tela.
//!
//! Os relógios dos dois computadores não combinam, então a conta usa o que já
//! viaja com o vídeo: os relatórios RTCP dizem a que horas, no relógio de lá,
//! cada quadro saiu. A menor demora entre relatórios e metade da ida e volta da
//! rede dão a diferença entre os relógios. O resto, da captura ao envio, quem
//! transmite mede e conta.

use gst::prelude::*;
use gst_video::prelude::*;
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{Instant, SystemTime, UNIX_EPOCH},
};

/// Em milissegundos.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Latencia {
    /// Captura e codificação, em quem transmite.
    pub captura: f64,
    pub rede: f64,
    /// Do último pacote à imagem pronta, aqui.
    pub decodificacao: f64,
}

impl Latencia {
    pub fn total(&self) -> f64 {
        self.captura + self.rede + self.decodificacao
    }
}

#[derive(Default)]
struct Conta {
    /// Hora de saída (relógio de lá) e carimbo RTP do último relatório.
    relatorio: Option<(f64, u32)>,
    /// Chegada menos saída dos últimos relatórios.
    demoras: VecDeque<f64>,
    /// Carimbo local, carimbo RTP e chegada dos quadros a caminho da tela.
    quadros: VecDeque<(gst::ClockTime, u32, Instant)>,
    /// Últimas idas e voltas da rede, contadas por quem transmite.
    voltas: VecDeque<f64>,
    /// Demora da captura ao envio, idem.
    captura: Option<f64>,
    media: Option<Latencia>,
    /// Medida na imagem de teste, quando ela traz o relógio.
    real: Option<f64>,
}

#[derive(Default)]
pub struct Medidor(Mutex<Conta>);

impl std::fmt::Debug for Medidor {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Medidor({:?})", self.ler())
    }
}

/// Ligado sem interface: compara a conta com o relógio da imagem de teste.
pub static CONFERIR: AtomicBool = AtomicBool::new(false);

pub fn agora() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64() * 1000.0
}

/// NTP em 32.32 bits, desde 1900, para milissegundos desde 1970.
fn de_ntp(t: u64) -> f64 {
    (t as f64 / 4_294_967_296.0 - 2_208_988_800.0) * 1000.0
}

/// Uma janela só para as duas medidas: a rede varia, e a menor demora de um
/// sentido só combina com a menor ida e volta do mesmo período.
fn guardar(v: &mut VecDeque<f64>, x: f64) {
    v.push_back(x);
    if v.len() > 10 {
        v.pop_front();
    }
}

fn menor(v: &VecDeque<f64>) -> f64 {
    v.iter().copied().fold(f64::INFINITY, f64::min)
}

fn suave(antes: f64, novo: f64) -> f64 {
    antes + (novo - antes) * 0.1
}

impl Medidor {
    pub fn remoto(&self, ida_e_volta: f64, captura: f64) {
        let valido = |x: f64| x.is_finite() && (0.0..60_000.0).contains(&x);
        if valido(ida_e_volta) && valido(captura) {
            let mut c = self.0.lock().unwrap();
            c.captura = Some(captura);
            guardar(&mut c.voltas, ida_e_volta);
        }
    }

    pub fn relatorio(&self, ntp: u64, rtp: u32, chegada: f64) {
        let mut c = self.0.lock().unwrap();
        let saida = de_ntp(ntp);
        if c.relatorio.is_some_and(|(s, _)| s == saida) {
            return;
        }
        c.relatorio = Some((saida, rtp));
        guardar(&mut c.demoras, chegada - saida);
    }

    pub fn chegou(&self, pts: gst::ClockTime, rtp: u32) {
        let mut c = self.0.lock().unwrap();
        match c.quadros.back_mut() {
            // Mais um pacote do mesmo quadro.
            Some(q) if q.1 == rtp => q.2 = Instant::now(),
            _ => c.quadros.push_back((pts, rtp, Instant::now())),
        }
        if c.quadros.len() > 120 {
            c.quadros.pop_front();
        }
    }

    pub fn pronto(&self, pts: gst::ClockTime, agora: f64) {
        let mut c = self.0.lock().unwrap();
        let Some(i) = c.quadros.iter().rposition(|q| q.0 <= pts) else { return };
        let (_, rtp, chegada) = c.quadros[i];
        c.quadros.drain(..i);
        let (Some((saida, base)), Some(captura)) = (c.relatorio, c.captura) else { return };
        let relogios = menor(&c.demoras) - menor(&c.voltas) / 2.0;
        // O carimbo dá a volta; a diferença com sinal continua certa.
        let enviado = saida + rtp.wrapping_sub(base) as i32 as f64 / 90.0;
        let decodificacao = chegada.elapsed().as_secs_f64() * 1000.0;
        let rede = (agora - enviado - relogios - decodificacao).max(0.0);
        let m = c.media.unwrap_or(Latencia { captura, rede, decodificacao });
        c.media = Some(Latencia { captura: suave(m.captura, captura), rede: suave(m.rede, rede), decodificacao: suave(m.decodificacao, decodificacao) });
    }

    /// `None` enquanto não se sabe, e sempre que a versão de lá não conta a parte dela.
    pub fn ler(&self) -> Option<Latencia> {
        self.0.lock().unwrap().media
    }

    pub fn real(&self) -> Option<f64> {
        self.0.lock().unwrap().real
    }

    /// Liga a medição ao caminho do vídeo recebido.
    pub fn observar(self: &std::sync::Arc<Self>, webrtc: &gst::Element, pad: &gst::Pad, ssrc: u32) {
        let eu = self.clone();
        pad.add_probe(gst::PadProbeType::BUFFER, move |_, i| {
            if let Some(b) = i.buffer() {
                let mut rtp = [0; 4];
                if let (Some(pts), Ok(())) = (b.pts(), b.copy_to_slice(4, &mut rtp)) {
                    eu.chegou(pts, u32::from_be_bytes(rtp));
                }
            }
            gst::PadProbeReturn::Ok
        });
        let Some(rtpbin) = webrtc.downcast_ref::<gst::Bin>().and_then(|b| b.by_name("rtpbin")) else { return };
        let eu = self.clone();
        rtpbin.connect("on-ssrc-active", false, move |v| {
            let chegada = agora();
            let (bin, sessao, quem) = (v[0].get::<gst::Element>().ok()?, v[1].get::<u32>().ok()?, v[2].get::<u32>().ok()?);
            if quem != ssrc {
                return None;
            }
            let s = bin.emit_by_name::<Option<gst::glib::Object>>("get-internal-session", &[&sessao])?;
            let f = s.emit_by_name::<Option<gst::glib::Object>>("get-source-by-ssrc", &[&ssrc])?;
            let e = f.property::<gst::Structure>("stats");
            if e.get::<bool>("have-sr") == Ok(true) {
                if let (Ok(ntp), Ok(rtp)) = (e.get::<u64>("sr-ntptime"), e.get::<u32>("sr-rtptime")) {
                    eu.relatorio(ntp, rtp, chegada);
                }
            }
            None
        });
    }

    pub fn quadro_na_mao(&self, s: &gst::Sample) {
        let agora = agora();
        if let Some(p) = s.buffer().and_then(|b| b.pts()) {
            self.pronto(p, agora);
        }
        if CONFERIR.load(Ordering::Relaxed) {
            if let Some(t) = ler_relogio(s, agora) {
                let mut c = self.0.lock().unwrap();
                c.real = Some(c.real.map_or(t, |r| suave(r, t)));
            }
        }
    }
}

/// Bits da hora na imagem de teste: 16 s de alcance, com um claro e um escuro
/// antes para reconhecê-los.
const BITS: usize = 14;
const BLOCOS: usize = BITS + 2;

/// Desenha a hora em blocos claros e escuros no alto da imagem NV12.
pub fn escrever_relogio(b: &mut gst::BufferRef, info: &gst_video::VideoInfo) {
    let hora = agora() as u64;
    let Ok(mut q) = gst_video::VideoFrameRef::from_buffer_ref_writable(b, info) else { return };
    let (lado, passo) = (info.width() as usize / 32, q.plane_stride()[0] as usize);
    let Ok(y) = q.plane_data_mut(0) else { return };
    for n in 0..BLOCOS {
        let claro = match n {
            0 => true,
            1 => false,
            n => hora >> (n - 2) & 1 == 1,
        };
        for l in 0..lado {
            y[l * passo + n * lado..][..lado].fill(if claro { 235 } else { 16 });
        }
    }
}

/// Há quantos milissegundos o quadro foi gerado.
fn ler_relogio(s: &gst::Sample, agora: f64) -> Option<f64> {
    let info = gst_video::VideoInfo::from_caps(s.caps()?).ok()?;
    let q = gst_video::VideoFrameRef::from_buffer_ref_readable(s.buffer()?, &info).ok()?;
    let (lado, passo) = (info.width() as usize / 32, q.plane_stride()[0] as usize);
    let y = q.plane_data(0).ok()?;
    let claro = |n: usize| y.get(lado / 2 * passo + n * lado + lado / 2).map(|v| *v > 125);
    if claro(0)? == claro(1)? || !claro(0)? {
        return None;
    }
    let mut hora = 0u64;
    for n in 0..BITS {
        hora |= (claro(n + 2)? as u64) << n;
    }
    let volta = (1u64 << BITS) as f64;
    Some((agora - hora as f64).rem_euclid(volta))
}

#[cfg(test)]
mod testes {
    use super::*;

    const NTP_EM_1970: u64 = 2_208_988_800 << 32;
    fn ntp(ms: f64) -> u64 {
        NTP_EM_1970 + (ms / 1000.0 * 4_294_967_296.0) as u64
    }

    /// O relógio de lá está 5 s adiantado, a rede leva 40 ms para cada lado e
    /// alguns relatórios se atrasam na fila.
    #[test]
    fn relogios_diferentes_nao_enganam_a_conta() {
        let m = Medidor::default();
        let (adiantado, rede, codificacao) = (5000.0, 40.0, 7.0);
        let inicio = 1_000_000.0;
        // Perto do fim da contagem do carimbo, que volta a zero no meio.
        let rtp = |t: f64| (u32::MAX - 90_000).wrapping_add((t * 90.0) as u32);
        for (i, fila) in [30.0, 0.0, 12.0].into_iter().enumerate() {
            let t = i as f64 * 1000.0;
            m.relatorio(ntp(inicio + t + adiantado), rtp(t), inicio + t + rede + fila);
        }
        let quadro = |k: u64| {
            let t = k as f64 * 16.0;
            m.chegou(gst::ClockTime::from_mseconds(k), rtp(t));
            m.pronto(gst::ClockTime::from_mseconds(k), inicio + t + rede);
        };
        quadro(1);
        assert_eq!(m.ler(), None, "versões antigas não contam a parte delas");
        m.remoto(f64::NAN, 1.0);
        m.remoto(2.0 * rede, codificacao);
        m.remoto(2.0 * rede + 25.0, codificacao);
        (2..150).for_each(quadro);
        let l = m.ler().unwrap();
        assert!((l.total() - rede - codificacao).abs() < 1.5, "{l:?}");
    }

    #[test]
    fn relogio_da_imagem_se_le_de_volta() {
        gst::init().unwrap();
        let info = gst_video::VideoInfo::builder(gst_video::VideoFormat::Nv12, 852, 480).build().unwrap();
        let mut b = gst::Buffer::with_size(info.size()).unwrap();
        escrever_relogio(b.get_mut().unwrap(), &info);
        let s = gst::Sample::builder().buffer(&b).caps(&info.to_caps().unwrap()).build();
        let t = ler_relogio(&s, agora() + 250.0).unwrap();
        assert!((250.0..300.0).contains(&t), "{t}");
        drop(s);
        b.get_mut().unwrap().map_writable().unwrap().fill(0);
        assert!(ler_relogio(&gst::Sample::builder().buffer(&b).caps(&info.to_caps().unwrap()).build(), agora()).is_none());
    }
}
