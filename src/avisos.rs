//! Sons curtos do que acontece na sala, sintetizados aqui mesmo.

use anyhow::{anyhow, bail, Result};
use gst::prelude::*;
use std::sync::{
    atomic::{AtomicBool, Ordering},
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
}

pub const TODOS: [(Aviso, &str); 5] = [
    (Aviso::Comecei, "Comecei"),
    (Aviso::Encerrei, "Encerrei"),
    (Aviso::Entrou, "Entrou"),
    (Aviso::Saiu, "Saiu"),
    (Aviso::AoVivo, "Outra pessoa ao vivo"),
];

/// Só a janela do app avisa; sem interface ele fica calado.
pub static LIGADOS: AtomicBool = AtomicBool::new(false);

const TAXA: f32 = 48_000.0;
/// Baixo o bastante para não assustar no meio do jogo.
const PICO: f32 = 0.2;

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
        Aviso::Comecei => &[(392.0, 0.0, 0.28), (587.33, 0.1, 0.3), (783.99, 0.2, 0.55)],
        Aviso::Encerrei => &[(783.99, 0.0, 0.28), (587.33, 0.1, 0.3), (392.0, 0.2, 0.55)],
        Aviso::Entrou => &[(880.0, 0.0, 0.16), (1318.51, 0.08, 0.3)],
        Aviso::Saiu => &[(880.0, 0.0, 0.16), (587.33, 0.08, 0.3)],
        Aviso::AoVivo => &[(1046.5, 0.0, 0.22), (1046.5, 0.16, 0.22), (1567.98, 0.32, 0.6)],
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
            // Ataque curto e queda até o zero: nenhuma ponta estala.
            let forca = (t / 0.006).min(1.0) * (-5.0 * t / duracao).exp() * (1.0 - t / duracao);
            let f = std::f32::consts::TAU * hz * t;
            *x += forca * (f.sin() + 0.25 * (2.0 * f).sin() * (-14.0 * t).exp() + 0.08 * (3.0 * f).sin() * (-22.0 * t).exp());
        }
    }
    let maior = v.iter().fold(0f32, |m, x| m.max(x.abs()));
    v.iter_mut().for_each(|x| *x *= PICO / maior);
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
    let v = onda(a);
    let mut b = gst::Buffer::from_slice(v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>());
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
    fn sons_curtos_diferentes_e_sem_estalo() {
        let ondas: Vec<_> = TODOS.iter().map(|(a, _)| onda(*a)).collect();
        for (i, v) in ondas.iter().enumerate() {
            let maior = v.iter().fold(0f32, |m, x| m.max(x.abs()));
            assert!((maior - PICO).abs() < 0.001 && v.len() < 60_000, "{:?}: {maior}, {}", TODOS[i], v.len());
            assert!(v[0].abs() < 0.001 && v.last() == Some(&0.0));
            let salto = v.windows(2).map(|p| (p[1] - p[0]).abs()).fold(0.0, f32::max);
            assert!(salto < 0.08, "{:?} estala: {salto}", TODOS[i]);
            assert!(!ondas[..i].contains(v));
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
