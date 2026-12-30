//! Pelo wlr-layer-shell, que o Hyprland, o Sway e o KDE oferecem. A superfície
//! cobre o monitor inteiro. De uma janela só o Hyprland diz o lugar.

use super::{olhar, Mudou, Tamanho, PASSO};
use crate::{
    plataforma::{lugar_da_janela, Janela, Memoria},
    riscos::{encaixe, juntar, Lousa, Lugar, Tela},
};
use anyhow::{anyhow, Context, Result};
use std::{
    os::fd::AsFd,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use wayland_client::{
    delegate_noop,
    globals::{registry_queue_init, GlobalListContents},
    protocol::{
        wl_buffer::{self, WlBuffer},
        wl_compositor::WlCompositor,
        wl_output::{self, WlOutput},
        wl_region::WlRegion,
        wl_registry::WlRegistry,
        wl_shm::{self, WlShm},
        wl_shm_pool::WlShmPool,
        wl_surface::WlSurface,
    },
    Connection, Dispatch, QueueHandle,
};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1},
    zwlr_layer_surface_v1::{self as superficie, Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1},
};

struct Estado {
    monitores: Vec<(WlOutput, String)>,
    /// Largura e altura, quando o compositor as diz.
    tamanho: Option<(u32, u32)>,
    fechada: bool,
    livres: [bool; 2],
}

impl Dispatch<WlRegistry, GlobalListContents> for Estado {
    fn event(_: &mut Self, _: &WlRegistry, _: wayland_client::protocol::wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<WlOutput, usize> for Estado {
    fn event(s: &mut Self, _: &WlOutput, e: wl_output::Event, i: &usize, _: &Connection, _: &QueueHandle<Self>) {
        if let (wl_output::Event::Name { name }, Some(m)) = (e, s.monitores.get_mut(*i)) {
            m.1 = name;
        }
    }
}

impl Dispatch<ZwlrLayerSurfaceV1, ()> for Estado {
    fn event(s: &mut Self, p: &ZwlrLayerSurfaceV1, e: superficie::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match e {
            superficie::Event::Configure { serial, width, height } => {
                p.ack_configure(serial);
                s.tamanho = Some((width, height));
            }
            superficie::Event::Closed => s.fechada = true,
            _ => {}
        }
    }
}

impl Dispatch<WlBuffer, usize> for Estado {
    fn event(s: &mut Self, _: &WlBuffer, e: wl_buffer::Event, i: &usize, _: &Connection, _: &QueueHandle<Self>) {
        if let wl_buffer::Event::Release = e {
            s.livres[*i] = true;
        }
    }
}

delegate_noop!(Estado: WlCompositor);
delegate_noop!(Estado: WlRegion);
delegate_noop!(Estado: ZwlrLayerShellV1);
delegate_noop!(Estado: ignore WlShm);
delegate_noop!(Estado: ignore WlShmPool);
delegate_noop!(Estado: ignore WlSurface);

/// A superfície na tela, com duas folhas: uma à vista enquanto a outra se desenha.
struct Folhas {
    superficie: WlSurface,
    camada: ZwlrLayerSurfaceV1,
    monitor: String,
    tamanho: (u32, u32),
    folhas: Vec<Folha>,
    visto: Option<[i32; 4]>,
}

struct Folha {
    buffer: WlBuffer,
    memoria: Memoria,
    sujo: Option<[i32; 4]>,
}

impl Drop for Folhas {
    fn drop(&mut self) {
        self.folhas.iter().for_each(|f| f.buffer.destroy());
        self.camada.destroy();
        self.superficie.destroy();
    }
}

pub fn rodar(j: &Janela, lousa: &Lousa, video: &Tamanho, parar: &AtomicBool) -> Result<()> {
    let conexao = Connection::connect_to_env().context("sem sessão Wayland")?;
    let (globais, mut fila) = registry_queue_init::<Estado>(&conexao)?;
    let qh = fila.handle();
    let compositor: WlCompositor = globais.bind(&qh, 1..=4, ())?;
    let shm: WlShm = globais.bind(&qh, 1..=1, ())?;
    let casca: ZwlrLayerShellV1 = globais.bind(&qh, 1..=4, ()).map_err(|_| anyhow!("o compositor não deixa desenhar por cima da tela"))?;
    let mut e = Estado { monitores: vec![], tamanho: None, fechada: false, livres: [true; 2] };
    for g in globais.contents().clone_list().into_iter().filter(|g| g.interface == "wl_output") {
        let i = e.monitores.len();
        e.monitores.push((globais.registry().bind(g.name, g.version.min(4), &qh, i), String::new()));
    }
    fila.roundtrip(&mut e)?;
    fila.roundtrip(&mut e)?;

    let mut folhas: Option<Folhas> = None;
    let (mut versao, mut onde, mut olhado) = (0, None::<(String, Option<Lugar>)>, None::<Instant>);
    while !parar.load(Ordering::Relaxed) {
        std::thread::sleep(PASSO);
        fila.roundtrip(&mut e)?;
        let mut mudou = match olhar(lousa, &mut versao) {
            Mudou::Vazia => {
                (folhas, olhado) = (None, None);
                fila.flush()?;
                continue;
            }
            m => matches!(m, Mudou::Sim),
        };
        if olhado.is_none_or(|t| t.elapsed() > Duration::from_millis(150)) {
            olhado = Some(Instant::now());
            // Um monitor inteiro não muda de lugar.
            let novo = match j.tela() {
                Some(nome) => Some((nome.to_string(), None)),
                None => lugar_da_janela(&j.id).map(|(m, l)| (m, Some(l))),
            };
            mudou |= novo != onde;
            onde = novo;
        }
        let Some((monitor, janela)) = &onde else {
            folhas = None;
            continue;
        };
        if e.fechada || folhas.as_ref().is_some_and(|f| f.monitor != *monitor) {
            folhas = None;
        }
        if folhas.is_none() {
            let Some((saida, _)) = e.monitores.iter().find(|m| m.1 == *monitor) else { continue };
            let s = compositor.create_surface(&qh, ());
            let camada = casca.get_layer_surface(&s, Some(saida), Layer::Overlay, "cyberstand-rabiscos".into(), &qh, ());
            camada.set_anchor(Anchor::all());
            camada.set_exclusive_zone(-1);
            camada.set_keyboard_interactivity(KeyboardInteractivity::None);
            // Sem nenhuma área de entrada, os cliques vão para o que está embaixo.
            let nada = compositor.create_region(&qh, ());
            s.set_input_region(Some(&nada));
            nada.destroy();
            s.commit();
            (e.tamanho, e.fechada) = (None, false);
            folhas = Some(Folhas { superficie: s, camada, monitor: monitor.clone(), tamanho: (0, 0), folhas: vec![], visto: None });
            fila.roundtrip(&mut e)?;
        }
        let (Some(f), Some((l, a))) = (&mut folhas, e.tamanho.filter(|(l, a)| *l > 0 && *a > 0)) else { continue };
        if f.tamanho != (l, a) {
            f.folhas.drain(..).for_each(|f| f.buffer.destroy());
            let tam = l as usize * a as usize * 4;
            for i in 0..2 {
                let memoria = Memoria::nova(tam)?;
                let pool = shm.create_pool(memoria.as_fd(), tam as i32, &qh, ());
                let buffer = pool.create_buffer(0, l as i32, a as i32, l as i32 * 4, wl_shm::Format::Argb8888, &qh, i);
                pool.destroy();
                f.folhas.push(Folha { buffer, memoria, sujo: None });
            }
            (f.tamanho, f.visto, e.livres) = ((l, a), None, [true; 2]);
            mudou = true;
        }
        if !mudou {
            continue;
        }
        let Some(i) = e.livres.iter().position(|x| *x) else {
            // O compositor ainda usa as duas; na próxima volta se desenha.
            versao = u64::MAX;
            continue;
        };
        let lugar = encaixe(video.ler(), janela.unwrap_or([0.0, 0.0, l as f32, a as f32]));
        let folha = &mut f.folhas[i];
        let dados = folha.memoria.escrever();
        if let Some([x0, y0, x1, y1]) = folha.sujo {
            for y in y0..y1 {
                dados[(y as usize * l as usize + x0 as usize) * 4..][..(x1 - x0) as usize * 4].fill(0);
            }
        }
        let limite = [0, 0, l as i32, a as i32];
        let q = lousa.lock().unwrap();
        folha.sujo = q.caixa(lugar, limite);
        q.pintar(&mut Tela { dados, origem: [0, 0], largura: l as usize, altura: a as usize }, lugar);
        drop(q);
        f.superficie.attach(Some(&folha.buffer), 0, 0);
        if let Some([x0, y0, x1, y1]) = juntar(f.visto, folha.sujo) {
            f.superficie.damage_buffer(x0, y0, x1 - x0, y1 - y0);
        }
        f.visto = folha.sujo;
        f.superficie.commit();
        e.livres[i] = false;
    }
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::{camada::Camada, riscos};
    use std::sync::Arc;

    /// Precisa de um compositor só dele: `testes/camada.sh` abre um sem monitor e
    /// roda este. Nunca na sessão de alguém.
    #[test]
    #[ignore]
    fn rabisco_aparece_por_cima_e_some() {
        let fotografar = || {
            let arquivo = std::env::temp_dir().join(format!("camada-{}.png", std::process::id()));
            assert!(std::process::Command::new("grim").arg(&arquivo).status().unwrap().success());
            let i = image::open(&arquivo).unwrap().to_rgb8();
            let _ = std::fs::remove_file(arquivo);
            i
        };
        assert!(std::env::var("CYBERSTAND_COMPOSITOR_DE_TESTE").is_ok(), "rode por testes/camada.sh");
        let monitor = std::env::var("CYBERSTAND_COMPOSITOR_DE_TESTE").unwrap();
        let vermelhos = || fotografar().enumerate_pixels().filter(|(_, _, p)| p.0 == [255, 0, 0]).map(|(x, y, _)| (x, y)).collect::<Vec<_>>();
        assert_eq!(vermelhos(), []);
        let lousa = riscos::de_teste([255, 0, 0]);
        let c = Camada::abrir(&Janela::de_tela(&monitor, String::new(), 1, 1), lousa.clone(), Arc::new(Tamanho::default())).unwrap();
        std::thread::sleep(Duration::from_millis(700));
        let v = vermelhos();
        let i = fotografar();
        let (l, a) = (i.width() as f32, i.height() as f32);
        let lados = v.iter().fold((u32::MAX, 0, u32::MAX, 0), |r, (x, y)| (r.0.min(*x), r.1.max(*x), r.2.min(*y), r.3.max(*y)));
        println!("{l}x{a}: {lados:?}");
        assert!((lados.0 as f32 / l - 0.09).abs() < 0.02 && (lados.1 as f32 / l - 0.91).abs() < 0.02);
        assert!((lados.2 as f32 / a - 0.48).abs() < 0.01 && (lados.3 as f32 / a - 0.52).abs() < 0.01);
        // Apagado, some; e a camada vai embora com a opção.
        lousa.lock().unwrap().limpar();
        std::thread::sleep(Duration::from_millis(400));
        assert_eq!(vermelhos(), []);
        lousa.lock().unwrap().riscar("ana", 2, 0, [255, 0, 0], 400, vec![[1000, 5000], [9000, 5000]]);
        std::thread::sleep(Duration::from_millis(400));
        assert!(!vermelhos().is_empty());
        drop(c);
        std::thread::sleep(Duration::from_millis(400));
        assert_eq!(vermelhos(), []);
    }
}
