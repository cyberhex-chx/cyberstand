//! Captura no Windows: janela por Windows Graphics Capture e som por WASAPI
//! process loopback (Windows 10 2004 ou mais novo), tudo em memória D3D11.

use super::{elemento, openh264, tamanho_de_saida, OPUS, Janela, Qualidade};
use anyhow::{bail, Result};
use gst::prelude::*;
use std::{
    ffi::c_void,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};
use windows::{
    core::{BOOL, PWSTR},
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM, RECT, TRUE},
        Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS},
        System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION},
        UI::WindowsAndMessaging::{
            EnumWindows, GetWindowLongW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, GWL_EXSTYLE,
            WS_EX_TOOLWINDOW,
        },
    },
};

fn nome_do_processo(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut b = [0u16; 1024];
        let mut n = b.len() as u32;
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n);
        let _ = CloseHandle(h);
        r.ok()?;
        let c = String::from_utf16_lossy(&b[..n as usize]);
        let arq = c.rsplit('\\').next()?;
        Some(arq.strip_suffix(".exe").unwrap_or(arq).to_string())
    }
}

unsafe extern "system" fn visitar(h: HWND, l: LPARAM) -> BOOL {
    let lista = &mut *(l.0 as *mut Vec<Janela>);
    let mut oculta = 0u32;
    let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut oculta as *mut u32 as *mut c_void, 4);
    let ferramenta = GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0;
    if !IsWindowVisible(h).as_bool() || oculta != 0 || ferramenta {
        return TRUE;
    }
    let mut b = [0u16; 512];
    let n = GetWindowTextW(h, &mut b);
    let mut pid = 0u32;
    GetWindowThreadProcessId(h, Some(&mut pid));
    if n > 0 && pid != 0 && pid != std::process::id() {
        lista.push(Janela {
            id: (h.0 as usize).to_string(),
            titulo: String::from_utf16_lossy(&b[..n as usize]),
            app: nome_do_processo(pid).unwrap_or_else(|| "aplicativo".into()),
            pid,
        });
    }
    TRUE
}

pub fn listar() -> Result<Vec<Janela>> {
    let mut v: Vec<Janela> = vec![];
    unsafe { EnumWindows(Some(visitar), LPARAM(&mut v as *mut _ as isize))? };
    Ok(v)
}

/// Encoders H.264 em ordem de preferência. Os de GPU só ficam registrados no
/// GStreamer quando a placa correspondente existe.
fn encoder(q: Qualidade) -> Result<String> {
    let tem = |n: &str| gst::ElementFactory::find(n).is_some();
    let s = |v: &str| v.to_string();
    let (k, vbv) = (q.kbps.to_string(), (q.kbps * 5 / 2 / q.fps).to_string());
    let comum = [("name", s("enc")), ("bitrate", k), ("b-frames", s("0")), ("bframes", s("0")), ("low-latency", s("true"))];
    let com = |extra: &[(&'static str, String)]| [&comum[..], extra].concat();
    if tem("nvd3d11h264enc") {
        return elemento(
            "nvd3d11h264enc",
            &com(&[
                ("preset", s("p4")),
                ("tune", s("ultra-low-latency")),
                ("zero-reorder-delay", s("true")),
                ("zerolatency", s("true")),
                ("rc-mode", s("cbr")),
                ("rate-control", s("cbr")),
                ("vbv-buffer-size", vbv),
                ("gop-size", s("-1")),
                ("spatial-aq", s("true")),
                ("repeat-sequence-header", s("true")),
            ]),
        );
    }
    if tem("amfh264enc") {
        return elemento("amfh264enc", &com(&[("usage", s("ultra-low-latency")), ("rate-control", s("cbr")), ("gop-size", s("1024"))]));
    }
    if tem("qsvh264enc") {
        return elemento("qsvh264enc", &com(&[("rate-control", s("cbr")), ("gop-size", s("1024"))]));
    }
    // Daqui para baixo pode não haver GPU de vídeo: entregar em memória comum.
    let enc = if tem("mfh264enc") {
        elemento("mfh264enc", &com(&[("rc-mode", s("cbr")), ("gop-size", s("1024"))]))?
    } else if tem("openh264enc") {
        openh264(q)?
    } else {
        bail!("nenhum encoder H.264 disponível");
    };
    Ok(format!("d3d11download ! video/x-raw,format=NV12 ! {enc}"))
}

pub fn montar_video(j: &Janela, q: Qualidade, parar: Arc<AtomicBool>, ao_fechar: impl FnOnce(String) + Send + 'static) -> Result<gst::Bin> {
    let id: usize = j.id.parse()?;
    let h = HWND(id as *mut c_void);
    let mut r = RECT::default();
    unsafe {
        if !IsWindow(Some(h)).as_bool() {
            bail!("a janela não existe mais");
        }
        if IsIconic(h).as_bool() {
            bail!("a janela está minimizada; restaure e tente de novo");
        }
        DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut RECT as *mut c_void, size_of::<RECT>() as u32)?;
    }
    let (l, a) = tamanho_de_saida((r.right - r.left).max(2) as u32, (r.bottom - r.top).max(2) as u32, q.altura_max);
    // Se a janela mudar de tamanho, a imagem é encaixada com bordas.
    let bin = gst::parse::bin_from_description(
        &format!(
            "{} ! video/x-raw(memory:D3D11Memory),framerate={}/1 ! d3d11convert add-borders=true ! \
             video/x-raw(memory:D3D11Memory),format=NV12,width={l},height={a},pixel-aspect-ratio=1/1 ! \
             appsink name=capturado sync=false max-buffers=1 drop=true \
             appsrc name=repetidor is-live=true format=time do-timestamp=true max-buffers=2 leaky-type=downstream ! {}",
            elemento(
                "d3d11screencapturesrc",
                &[
                    ("capture-api", "wgc".into()),
                    ("window-handle", id.to_string()),
                    ("show-cursor", "true".into()),
                    ("show-border", "false".into()),
                ],
            )?,
            q.fps,
            encoder(q)?
        ),
        true,
    )?;
    // O Windows só entrega quadros quando a janela muda. Sem repetir o último,
    // quem entra com o jogo parado nunca recebe um quadro-chave.
    let capturado = bin.by_name("capturado").unwrap().downcast::<gst_app::AppSink>().unwrap();
    let repetidor = bin.by_name("repetidor").unwrap().downcast::<gst_app::AppSrc>().unwrap();
    std::thread::Builder::new().name("captura".into()).spawn(move || {
        let mut ultimo: Option<gst::Buffer> = None;
        while !parar.load(Ordering::Relaxed) {
            if let Some(a) = capturado.try_pull_sample(gst::ClockTime::from_mseconds(100)) {
                if repetidor.caps().as_deref() != a.caps() {
                    repetidor.set_caps(a.caps_owned().as_ref());
                }
                ultimo = a.buffer_owned();
            } else if !unsafe { IsWindow(Some(HWND(id as *mut c_void))) }.as_bool() {
                return ao_fechar("a janela foi fechada".into());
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
    })?;
    Ok(bin)
}

pub fn montar_audio(j: &Janela, _parar: Arc<AtomicBool>) -> Result<Option<gst::Bin>> {
    Ok(Some(gst::parse::bin_from_description(
        &format!(
            "wasapi2src loopback=true loopback-mode=include-process-tree loopback-target-pid={} low-latency=true ! \
             queue max-size-time=100000000 leaky=downstream ! audioconvert ! audioresample ! audio/x-raw,rate=48000,channels=2 ! {OPUS}",
            j.pid
        ),
        true,
    )?))
}

/// O programa não tem console no Windows; sem isto um erro ao abrir seria mudo.
pub fn mostrar_erro(texto: &str) {
    use windows::{core::HSTRING, Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR}};
    unsafe { MessageBoxW(None, &HSTRING::from(texto), &HSTRING::from("cyberstand."), MB_ICONERROR) };
}
