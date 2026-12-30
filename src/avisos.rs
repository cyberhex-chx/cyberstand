//! Sons curtos do que acontece na sala, sintetizados aqui mesmo.

use anyhow::{anyhow, bail, Result};
use gst::prelude::*;
use std::sync::{
    atomic::{AtomicBool, AtomicU32, Ordering},
    mpsc::{sync_channel, SyncSender},
    OnceLock,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Aviso {
    Comecei,
    Encerrei,
    /// Alguém passou a ver a nossa transmissão.
    Entrou,
    Saiu,
    /// Outra pessoa da sala começou a transmitir.
    AoVivo,
    /// Os últimos segundos foram salvos.
    Clipe,
}

pub const TODOS: [(Aviso, &str); 6] = [
    (Aviso::Comecei, "Comecei"),
    (Aviso::Encerrei, "Encerrei"),
    (Aviso::Entrou, "Entrou"),
    (Aviso::Saiu, "Saiu"),
    (Aviso::AoVivo, "Outra pessoa ao vivo"),
    (Aviso::Clipe, "Clipe salvo"),
];

/// Só a janela do app avisa; sem interface ele fica calado.
pub static LIGADOS: AtomicBool = AtomicBool::new(false);

const TAXA: f32 = 48_000.0;
/// Volume escolhido nos ajustes, em porcentagem.
pub static VOLUME: AtomicU32 = AtomicU32::new(100);

/// Abaixo do som de um jogo, mas audível. Os amigos compararam a primeira
/// versão, mais alta e de ataque seco, a um susto de filme de terror; a segunda,
/// com um terço disto, mal se ouvia.
fn pico(a: Aviso) -> f32 {
    match a {
        // Acontecem a toda hora e no meio do jogo.
        Aviso::Entrou | Aviso::Saiu => 0.09,
        _ => 0.135,
    }
}

/// Tempo que cada nota leva para surgir. É o ataque seco que assusta.
const SURGIR: f32 = 0.07;

pub fn tocar(a: Aviso) {
    if LIGADOS.load(Ordering::Relaxed) {
        ouvir(a);
    }
}

/// Toca mesmo com os avisos desligados, para a pessoa conhecê-los.
pub fn ouvir(a: Aviso) {
    static FILA: OnceLock<SyncSender<Aviso>> = OnceLock::new();
    let fila = FILA.get_or_init(|| {
        let (tx, rx) = sync_channel(3);
        let _ = std::thread::Builder::new().name("avisos".into()).spawn(move || {
            for a in rx {
                if let Err(e) = executar(a, &crate::assistir::saida_de_som()) {
                    crate::anotar!("aviso sonoro: {e:#}");
                }
            }
        });
        tx
    });
    // Com a fila cheia, mais um aviso só atrapalharia.
    let _ = fila.try_send(a);
}

/// Frequência, início e duração de cada nota, em Hz e segundos. Subir é chegar
/// ou começar; descer é sair ou parar.
fn notas(a: Aviso) -> &'static [(f32, f32, f32)] {
    match a {
        Aviso::Comecei => &[(293.66, 0.0, 0.5), (440.0, 0.14, 0.65)],
        Aviso::Encerrei => &[(440.0, 0.0, 0.5), (293.66, 0.14, 0.65)],
        Aviso::Entrou => &[(349.23, 0.0, 0.32), (440.0, 0.1, 0.42)],
        Aviso::Saiu => &[(440.0, 0.0, 0.32), (349.23, 0.1, 0.42)],
        Aviso::Clipe => &[(392.0, 0.0, 0.4)],
        Aviso::AoVivo => &[(329.63, 0.0, 0.45), (493.88, 0.16, 0.7)],
    }
}

fn onda(a: Aviso) -> Vec<f32> {
    let notas = notas(a);
    let fim = notas.iter().map(|(_, i, d)| i + d).fold(0.0, f32::max);
    let mut v = vec![0f32; (fim * TAXA) as usize];
    for (hz, inicio, duracao) in notas {
        let de = (inicio * TAXA) as usize;
        for (i, x) in v[de..].iter_mut().take((duracao * TAXA) as usize).enumerate() {
            let t = i as f32 / TAXA;
            // Surge e some em curva, sem ponta nenhuma, quase só a nota pura.
            let surgir = 0.5 - 0.5 * (std::f32::consts::PI * (t / SURGIR).min(1.0)).cos();
            let sumir = 0.5 + 0.5 * (std::f32::consts::PI * t / duracao).cos();
            let f = std::f32::consts::TAU * hz * t;
            *x += surgir * sumir * (f.sin() + 0.08 * (2.0 * f).sin());
        }
    }
    let maior = v.iter().fold(0f32, |m, x| m.max(x.abs()));
    v.iter_mut().for_each(|x| *x *= pico(a) / maior);
    // Folga para a placa não cortar o fim.
    v.resize(v.len() + (TAXA * 0.15) as usize, 0.0);
    v
}

fn executar(a: Aviso, saida: &str) -> Result<()> {
    gst::init()?;
    let p = gst::parse::launch(&format!(
        "appsrc name=aviso format=time caps=audio/x-raw,format=F32LE,rate=48000,channels=1,layout=interleaved ! audioconvert ! audioresample ! {saida}"
    ))?
    .downcast::<gst::Pipeline>()
    .map_err(|_| anyhow!("sem pipeline"))?;
    let fonte = p.by_name("aviso").and_then(|e| e.downcast::<gst_app::AppSrc>().ok()).ok_or_else(|| anyhow!("sem fonte"))?;
    let volume = VOLUME.load(Ordering::Relaxed).min(200) as f32 / 100.0;
    let v = onda(a);
    let mut b = gst::Buffer::from_slice(v.iter().flat_map(|x| (x * volume).to_le_bytes()).collect::<Vec<u8>>());
    {
        let b = b.get_mut().unwrap();
        b.set_pts(gst::ClockTime::ZERO);
        b.set_duration(gst::ClockTime::from_nseconds((v.len() as f64 / TAXA as f64 * 1e9) as u64));
    }
    let tocado = (|| {
        p.set_state(gst::State::Playing)?;
        fonte.push_buffer(b)?;
        fonte.end_of_stream()?;
        let m = p.bus().unwrap().timed_pop_filtered(gst::ClockTime::from_seconds(5), &[gst::MessageType::Eos, gst::MessageType::Error]);
        match m.as_ref().map(|m| m.view()) {
            Some(gst::MessageView::Eos(_)) => Ok(()),
            Some(gst::MessageView::Error(e)) => bail!("{}", e.error()),
            _ => bail!("a saída de som não respondeu"),
        }
    })();
    let _ = p.set_state(gst::State::Null);
    tocado
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn sons_suaves_curtos_e_diferentes() {
        let ondas: Vec<_> = TODOS.iter().map(|(a, _)| onda(*a)).collect();
        for (i, v) in ondas.iter().enumerate() {
            let maior = |v: &[f32]| v.iter().fold(0f32, |m, x| m.max(x.abs()));
            let ms = |n: usize| n * TAXA as usize / 1000;
            assert!(maior(v) < 0.15 && v.len() < ms(1100), "{:?}: {}, {}", TODOS[i], maior(v), v.len());
            // Nada de susto: os primeiros 15 ms são quase silêncio.
            assert!(maior(&v[..ms(15)]) < maior(v) * 0.2, "{:?} começa de repente", TODOS[i]);
            assert!(v[0] == 0.0 && v.last() == Some(&0.0));
            // Salto acima do que a própria nota faz é estalo.
            let salto = v.windows(2).map(|p| (p[1] - p[0]).abs()).fold(0.0, f32::max);
            assert!(salto < 0.015, "{:?} estala: {salto}", TODOS[i]);
            assert!(!ondas[..i].contains(v));
            if let Ok(d) = std::env::var("ARQ_SONS") {
                executar(TODOS[i].0, &format!("wavenc ! filesink location={d}/{}-{:?}.wav", i + 1, TODOS[i].0)).unwrap();
            }
        }
    }

    #[test]
    fn toca_ate_o_fim_e_conta_quando_nao_da() {
        for (a, _) in TODOS {
            executar(a, "fakesink sync=true").unwrap();
        }
        assert!(executar(Aviso::Entrou, "filesink location=/nao/existe").is_err());
    }
}
