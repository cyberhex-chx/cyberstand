//! O que muda entre sistemas: listar janelas, capturar uma delas na GPU e
//! capturar só o áudio do processo dono dela.
//!
//! Cada sistema exporta `listar`, `montar_video` e `montar_audio`.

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

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Janela {
    /// Identificador da janela no sistema (HWND no Windows, handle no Wayland).
    pub id: String,
    pub titulo: String,
    pub app: String,
    /// 0 quando o sistema não informa; nesse caso não há áudio isolado.
    pub pid: u32,
}

/// Transmissão de teste: imagem e tom gerados no próprio app, sem capturar nada
/// nem tocar som neste computador.
pub const TESTE: &str = "teste";

impl Janela {
    pub fn de_teste() -> Self {
        Self { id: TESTE.into(), titulo: "Transmissão de teste".into(), app: "Teste".into(), pid: 0 }
    }
}

pub fn video_de_teste(q: Qualidade) -> anyhow::Result<gst::Bin> {
    let enc = if gst::ElementFactory::find("nvh264enc").is_some() {
        format!("nvh264enc name=enc preset=p4 tune=ultra-low-latency zerolatency=true rc-mode=cbr bitrate={} gop-size=-1 repeat-sequence-header=true", q.kbps)
    } else {
        format!("x264enc name=enc tune=zerolatency speed-preset=veryfast bitrate={} key-int-max=1024", q.kbps)
    };
    let (l, a) = (q.altura_max * 16 / 9 & !1, q.altura_max & !1);
    Ok(gst::parse::bin_from_description(
        &format!("videotestsrc is-live=true pattern=ball ! video/x-raw,format=NV12,width={l},height={a},framerate={}/1 ! {enc}", q.fps),
        true,
    )?)
}

pub fn audio_de_teste() -> anyhow::Result<Option<gst::Bin>> {
    Ok(Some(gst::parse::bin_from_description(
        "audiotestsrc is-live=true volume=0.05 freq=440 samplesperbuffer=480 ! audio/x-raw,rate=48000,channels=2 ! \
         audioconvert ! opusenc bitrate=160000 audio-type=restricted-lowdelay frame-size=10",
        true,
    )?))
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
    use super::tamanho_de_saida;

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
