//! O que muda entre sistemas: listar janelas, capturar uma delas na GPU e
//! capturar só o áudio do processo dono dela.
//!
//! Cada sistema exporta `listar`, `montar_video` e `montar_audio`.

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
mod linux_audio;
#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::*;

mod nomes;

mod camera;
pub use camera::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Janela {
    /// Identificador da janela no sistema (HWND no Windows, handle no Wayland).
    pub id: String,
    pub titulo: String,
    pub app: String,
    /// 0 quando o sistema não informa; nesse caso não há áudio isolado.
    pub pid: u32,
}

/// Se este app está tocando a transmissão de alguém. Quem transmite a tela
/// inteira precisa deixar esse som de fora, senão a sala ouve o próprio eco.
pub static ASSISTINDO: AtomicBool = AtomicBool::new(false);

/// Se o ponteiro do mouse aparece na transmissão. Vale na hora.
pub static CURSOR: AtomicBool = AtomicBool::new(true);

/// Transmissão de teste: imagem e tom gerados no próprio app, sem capturar nada
/// nem tocar som neste computador.
pub const TESTE: &str = "teste";

/// Prefixo do id quando o que se transmite é um monitor inteiro.
pub const TELA: &str = "tela:";

/// Discord e clientes alternativos. Numa transmissão de tela, a voz deles
/// voltaria como eco para quem está na chamada e assistindo.
pub fn e_discord(texto: &str) -> bool {
    let t = texto.to_lowercase();
    ["discord", "vesktop", "vencord", "equibop", "legcord", "armcord", "webcord", "goofcord"].iter().any(|n| t.contains(n))
}

impl Janela {
    pub fn de_tela(id: &str, titulo: String, largura: u32, altura: u32) -> Self {
        Self { id: format!("{TELA}{id}"), titulo, app: format!("{largura}×{altura}"), pid: 0 }
    }

    /// Identificador do monitor, se isto for uma tela inteira.
    pub fn tela(&self) -> Option<&str> {
        self.id.strip_prefix(TELA)
    }

    pub fn e_camera(&self) -> bool {
        self.id.starts_with(CAMERA)
    }

    /// Nome mostrado à sala. É o do programa, porque o título da janela pode ser
    /// íntimo; o gamescope é exceção, já que o título dele é o nome do jogo.
    pub fn nome(&self) -> &str {
        if self.tela().is_some() {
            "Tela inteira"
        } else if self.e_camera() {
            // O nome do aparelho pode ter o nome da pessoa.
            "Câmera"
        } else if self.app == "gamescope" && !self.titulo.trim().is_empty() {
            &self.titulo
        } else {
            &self.app
        }
    }

    pub fn de_teste() -> Self {
        Self { id: TESTE.into(), titulo: "Transmissão de teste".into(), app: "Teste".into(), pid: 0 }
    }
}

/// Imagem pequena de uma janela ou monitor, para a pessoa reconhecer o que vai
/// transmitir. Fica só neste computador.
pub struct Miniatura {
    pub largura: usize,
    pub altura: usize,
    pub rgb: Vec<u8>,
}

impl Miniatura {
    /// Reduz pela média de alguns pontos de cada bloco. `ponto` devolve RGB.
    pub fn reduzir(l: usize, a: usize, largura_max: usize, ponto: impl Fn(usize, usize) -> [u8; 3]) -> Self {
        let largura = l.min(largura_max).max(1);
        let altura = (a * largura / l.max(1)).max(1);
        let mut rgb = Vec::with_capacity(largura * altura * 3);
        const N: usize = 4;
        for y in 0..altura {
            for x in 0..largura {
                let mut soma = [0u32; 3];
                for k in 0..N * N {
                    let (px, py) = ((x * N + k % N) * l / (largura * N), (y * N + k / N) * a / (altura * N));
                    for (s, v) in soma.iter_mut().zip(ponto(px, py)) {
                        *s += v as u32;
                    }
                }
                rgb.extend(soma.map(|s| (s / (N * N) as u32) as u8));
            }
        }
        Self { largura, altura, rgb }
    }
}

/// Descreve um elemento só com as opções que a versão instalada conhece. Os
/// encoders mudam nomes de opções entre placas e versões do GStreamer, e uma
/// opção desconhecida impediria a transmissão.
pub fn elemento(nome: &str, opcoes: &[(&str, String)]) -> anyhow::Result<String> {
    use gst::{glib, prelude::*};
    let e = gst::ElementFactory::make(nome).build()?;
    let mut d = nome.to_string();
    for (k, v) in opcoes {
        let Some(p) = e.find_property(k) else { continue };
        if let Some(c) = glib::EnumClass::with_type(p.value_type()) {
            if c.value_by_nick(v).is_none() {
                continue;
            }
        }
        d += &format!(" {k}={v}");
    }
    Ok(d)
}

/// Trecho de pipeline entre a captura e o encoder que `repetir` mantém vivo.
#[cfg(any(windows, test))]
pub const PONTE: &str = "appsink name=capturado sync=false async=false max-buffers=1 drop=true \
    appsrc name=repetidor is-live=true format=time do-timestamp=true max-buffers=2 leaky-type=downstream";

/// Repassa os quadros pela `PONTE` e repete o último quando a captura para. O
/// Windows só entrega quadros quando a janela muda; sem isto, quem entra com o
/// jogo parado nunca recebe um quadro-chave. Bloqueia até `continua` negar.
#[cfg(any(windows, test))]
pub fn repetir(bin: &gst::Bin, mut continua: impl FnMut() -> bool) {
    use gst::prelude::*;
    let capturado = bin.by_name("capturado").unwrap().downcast::<gst_app::AppSink>().unwrap();
    let repetidor = bin.by_name("repetidor").unwrap().downcast::<gst_app::AppSrc>().unwrap();
    let mut ultimo: Option<gst::Buffer> = None;
    while continua() {
        let antes = Instant::now();
        if let Some(a) = capturado.try_pull_sample(gst::ClockTime::from_mseconds(100)) {
            if repetidor.caps() != a.caps_owned() {
                repetidor.set_caps(a.caps_owned().as_ref());
            }
            ultimo = a.buffer_owned();
        } else {
            // Antes de o pipeline iniciar, a espera acima retorna na hora.
            std::thread::sleep(Duration::from_millis(100).saturating_sub(antes.elapsed()));
        }
        if let Some(b) = &ultimo {
            // Cópia rasa sem carimbo: o repetidor data com a hora do envio.
            let mut b = b.copy();
            let r = b.make_mut();
            r.set_pts(gst::ClockTime::NONE);
            r.set_dts(gst::ClockTime::NONE);
            let _ = repetidor.push_buffer(b);
        }
    }
}

/// Codifica alguns quadros com `encoder` e diz por que não deu. A imagem chega
/// com o formato já fechado, como a da `PONTE`; uma fonte flexível se adaptaria
/// ao encoder e esconderia a recusa.
#[cfg(any(windows, test))]
pub fn codifica(encoder: &str, l: u32, a: u32, fps: u32) -> anyhow::Result<()> {
    use gst::prelude::*;
    let p = gst::parse::launch(&format!("appsrc name=entrada format=time ! {encoder} ! appsink name=saida sync=false"))?.downcast::<gst::Pipeline>().unwrap();
    let info = gst_video::VideoInfo::builder(gst_video::VideoFormat::Nv12, l, a).fps(gst::Fraction::new(fps as i32, 1)).build()?;
    let entrada = p.by_name("entrada").unwrap().downcast::<gst_app::AppSrc>().unwrap();
    let saida = p.by_name("saida").unwrap().downcast::<gst_app::AppSink>().unwrap();
    entrada.set_caps(Some(&info.to_caps()?));
    let testar = || {
        p.set_state(gst::State::Playing)?;
        let passo = gst::ClockTime::SECOND / fps as u64;
        for n in 0..10 {
            let mut b = gst::Buffer::from_mut_slice(vec![128u8; info.size()]);
            let r = b.get_mut().unwrap();
            r.set_pts(passo * n);
            r.set_duration(passo);
            let _ = entrada.push_buffer(b);
        }
        let _ = entrada.end_of_stream();
        if saida.try_pull_sample(gst::ClockTime::from_seconds(5)).is_some() {
            return Ok(());
        }
        match p.bus().unwrap().pop_filtered(&[gst::MessageType::Error]).as_ref().map(|m| m.view()) {
            Some(gst::MessageView::Error(e)) => anyhow::bail!("{} ({})", e.error(), e.debug().unwrap_or_default().lines().last().unwrap_or_default()),
            _ => anyhow::bail!("não devolveu nenhum quadro"),
        }
    };
    let r = testar();
    let _ = p.set_state(gst::State::Null);
    r
}

/// Encoder por software incluído no pacote do Windows; último recurso.
pub fn openh264(q: Qualidade) -> anyhow::Result<String> {
    let s = |v: &str| v.to_string();
    let e = elemento(
        "openh264enc",
        &[
            ("name", s("enc")),
            ("bitrate", (q.kbps * 1000).to_string()),
            ("rate-control", s("bitrate")),
            ("usage-type", s("screen")),
            ("complexity", s("low")),
            ("gop-size", s("1024")),
            ("multi-thread", s("0")),
        ],
    )?;
    Ok(format!("videoconvert ! video/x-raw,format=I420 ! {e}"))
}

pub fn video_de_teste(q: Qualidade) -> anyhow::Result<gst::Bin> {
    use gst::prelude::*;
    let tem = |n: &str| gst::ElementFactory::find(n).is_some();
    let enc = if tem("nvh264enc") {
        format!("nvh264enc name=enc preset=p4 tune=ultra-low-latency zerolatency=true rc-mode=cbr bitrate={} gop-size=-1 repeat-sequence-header=true", q.kbps)
    } else if tem("openh264enc") {
        openh264(q)?
    } else {
        format!("x264enc name=enc tune=zerolatency speed-preset=veryfast bitrate={} key-int-max=1024", q.kbps)
    };
    let (l, a) = (q.altura_max * 16 / 9 & !1, q.altura_max & !1);
    let bin = gst::parse::bin_from_description(
        &format!("videotestsrc is-live=true pattern=ball ! video/x-raw,format=NV12,width={l},height={a},framerate={}/1 ! identity name=relogio ! {enc}", q.fps),
        true,
    )?;
    let info = gst_video::VideoInfo::builder(gst_video::VideoFormat::Nv12, l, a).build()?;
    bin.by_name("relogio").unwrap().static_pad("src").unwrap().add_probe(gst::PadProbeType::BUFFER, move |_, i| {
        if let Some(b) = i.buffer_mut() {
            crate::latencia::escrever_relogio(b.make_mut(), &info);
        }
        gst::PadProbeReturn::Ok
    });
    Ok(bin)
}

/// De som cru a Opus, igual em todos os sistemas. `perfect-timestamp` data os
/// pacotes pela contagem de amostras; pela hora de chegada, que oscila alguns
/// milissegundos, o navegador estica e corta o som para compensar.
pub const OPUS: &str = "audioconvert ! opusenc perfect-timestamp=true bitrate=160000 audio-type=restricted-lowdelay frame-size=10";

/// Entrada de som cru empurrado pelo app em blocos, como o PipeWire entrega.
pub const SOM: &str = "appsrc name=som is-live=true format=time do-timestamp=true max-time=100000000 leaky-type=downstream \
    caps=audio/x-raw,format=F32LE,rate=48000,channels=2,layout=interleaved";

/// Tom de 440 Hz em blocos de 256 amostras com atraso irregular, como numa
/// placa de som real. Um relógio perfeito esconderia defeitos de cadência.
pub fn audio_de_teste(parar: Arc<AtomicBool>) -> anyhow::Result<Option<gst::Bin>> {
    use gst::prelude::*;
    const BLOCO: u64 = 256;
    let bin = gst::parse::bin_from_description(&format!("{SOM} ! {OPUS}"), true)?;
    let fonte = bin.by_name("som").unwrap().downcast::<gst_app::AppSrc>().unwrap();
    std::thread::spawn(move || {
        let inicio = Instant::now();
        for n in 0u64.. {
            let atraso = Duration::from_micros(rand::random::<u64>() % 4000);
            let hora = inicio + Duration::from_nanos(n * BLOCO * 1_000_000_000 / 48_000) + atraso;
            std::thread::sleep(hora.saturating_duration_since(Instant::now()));
            if parar.load(Ordering::Relaxed) {
                break;
            }
            let mut b = Vec::with_capacity(BLOCO as usize * 8);
            for i in 0..BLOCO {
                let t = ((n * BLOCO + i) % 48_000) as f32 / 48_000.0;
                let v = (t * 440.0 * std::f32::consts::TAU).sin() * 0.05;
                b.extend(v.to_le_bytes());
                b.extend(v.to_le_bytes());
            }
            let _ = fonte.push_buffer(gst::Buffer::from_slice(b));
        }
    });
    Ok(Some(bin))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Qualidade {
    pub altura_max: u32,
    pub fps: u32,
    pub kbps: u32,
}

/// Reduz para caber na altura máxima, mantendo proporção e dimensões pares
/// (exigência do 4:2:0). Nunca amplia.
pub fn tamanho_de_saida(largura: u32, altura: u32, altura_max: u32) -> (u32, u32) {
    let par = |v: u32| (v & !1).max(2);
    if altura <= altura_max {
        return (par(largura), par(altura));
    }
    let l = (largura as u64 * altura_max as u64 / altura as u64) as u32;
    (par(l), par(altura_max))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn nome_do_jogo_no_gamescope_e_do_programa_no_resto() {
        let j = |app: &str, titulo: &str| Janela { app: app.into(), titulo: titulo.into(), ..Default::default() };
        assert_eq!(j("gamescope", "Team Fortress 2").nome(), "Team Fortress 2");
        assert_eq!(j("gamescope", "").nome(), "gamescope");
        assert_eq!(j("discord", "conversa particular").nome(), "discord");
        assert_eq!(Janela { id: "camera:/dev/video0".into(), ..j("Câmera", "iPhone de Fulano") }.nome(), "Câmera");
        assert_eq!(Janela::de_tela("DP-2", "Tela DP-2".into(), 1920, 1080).nome(), "Tela inteira");
    }

    #[test]
    fn encoder_que_recusa_a_imagem_e_descoberto_antes() {
        gst::init().unwrap();
        let q = Qualidade { altura_max: 360, fps: 30, kbps: 1000 };
        let bom = if gst::ElementFactory::find("openh264enc").is_some() { openh264(q).unwrap() } else { "videoconvert ! x264enc tune=zerolatency".into() };
        codifica(&bom, 640, 360, 30).unwrap();
        // Como o amfh264enc numa RX 580: anuncia que só aceita entrelaçado.
        let e = codifica(&format!("capsfilter caps=\"video/x-raw,interlace-mode=(string){{interleaved,mixed}}\" ! {bom}"), 640, 360, 30).unwrap_err();
        assert!(e.to_string().contains("not-negotiated"), "{e}");
    }

    #[test]
    fn reconhece_discord_e_clientes_alternativos() {
        assert!(e_discord("/opt/discord/Discord --type=utility"));
        assert!(e_discord("/usr/lib/electron/electron /usr/lib/vesktop/app.asar"));
        assert!(!e_discord("Warframe.x64.exe"));
    }

    /// Uma janela parada entrega um único quadro.
    #[test]
    fn janela_parada_continua_gerando_quadros() {
        use gst::prelude::*;
        gst::init().unwrap();
        let bin = gst::parse::bin_from_description(
            &format!("appsrc name=janela is-live=true format=time do-timestamp=true caps=video/x-raw,format=GRAY8,width=4,height=4,framerate=30/1 ! {PONTE} ! identity"),
            true,
        )
        .unwrap();
        let p = gst::Pipeline::new();
        // Igual ao da sala: espera o primeiro quadro para concluir a partida.
        let saida = gst_app::AppSink::builder().sync(false).build();
        p.add_many([bin.upcast_ref::<gst::Element>(), saida.upcast_ref()]).unwrap();
        bin.link(&saida).unwrap();
        let janela = bin.by_name("janela").unwrap().downcast::<gst_app::AppSrc>().unwrap();
        let parar = Arc::new(AtomicBool::new(false));
        let (b, pr) = (bin.clone(), parar.clone());
        let fio = std::thread::spawn(move || repetir(&b, || !pr.load(Ordering::Relaxed)));
        p.set_state(gst::State::Playing).unwrap();
        janela.push_buffer(gst::Buffer::with_size(16).unwrap()).unwrap();
        let quadros = (0..5).filter(|_| saida.try_pull_sample(gst::ClockTime::from_mseconds(800)).is_some()).count();
        parar.store(true, Ordering::Relaxed);
        fio.join().unwrap();
        p.set_state(gst::State::Null).unwrap();
        assert_eq!(quadros, 5);
    }

    /// Carimbos irregulares fazem o navegador esticar e cortar o som.
    #[test]
    fn audio_sai_em_cadencia_regular() {
        use gst::prelude::*;
        gst::init().unwrap();
        let parar = Arc::new(AtomicBool::new(false));
        let p = gst::Pipeline::new();
        let bin = audio_de_teste(parar.clone()).unwrap().unwrap();
        let saida = gst_app::AppSink::builder().sync(false).build();
        p.add_many([bin.upcast_ref::<gst::Element>(), saida.upcast_ref()]).unwrap();
        bin.link(&saida).unwrap();
        p.set_state(gst::State::Playing).unwrap();
        let pts: Vec<_> = (0..150).map(|_| saida.pull_sample().unwrap().buffer().unwrap().pts().unwrap().nseconds() as i64).collect();
        parar.store(true, Ordering::Relaxed);
        p.set_state(gst::State::Null).unwrap();
        // O primeiro intervalo é mais curto: o Opus desconta a própria partida.
        let pts = &pts[1..];
        let irregulares = pts.windows(2).filter(|w| (w[1] - w[0] - 10_000_000).abs() > 1_000).count();
        let onde: Vec<_> = pts.windows(2).enumerate().filter(|(_, w)| (w[1] - w[0] - 10_000_000).abs() > 1_000).map(|(i, w)| (i, w[1] - w[0])).collect();
        assert_eq!(irregulares, 0, "de {}: {onde:?}", pts.len());
    }

    #[test]
    fn elemento_ignora_opcoes_desconhecidas() {
        gst::init().unwrap();
        let o = |k, v: &str| (k, v.to_string());
        let d = elemento("videotestsrc", &[o("pattern", "ball"), o("nao-existe", "1"), o("animation-mode", "invalido")]).unwrap();
        assert_eq!(d, "videotestsrc pattern=ball");
    }

    #[test]
    fn reduz_mantendo_proporcao() {
        assert_eq!(tamanho_de_saida(2560, 1440, 1080), (1920, 1080));
        assert_eq!(tamanho_de_saida(1956, 2262, 1080), (932, 1080));
    }

    #[test]
    fn nao_amplia_e_fica_par() {
        assert_eq!(tamanho_de_saida(801, 601, 1080), (800, 600));
    }
}
