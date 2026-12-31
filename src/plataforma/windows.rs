//! Captura no Windows: janela por Windows Graphics Capture e som por WASAPI
//! process loopback (Windows 10 2004 ou mais novo), tudo em memória D3D11.

use super::{e_discord, elemento, openh264, tamanho_de_saida, PONTE, Janela, Miniatura, Qualidade};
use crate::mesa::{Aparelho, Canal, Fonte, Mesa, Oferta, Programa};
use anyhow::{bail, Result};
use std::{
    ffi::c_void,
    sync::{
        atomic::{AtomicBool, Ordering}, Mutex,
        Arc,
    },
};
use windows::{
    core::{HSTRING, BOOL, PWSTR},
    core::Interface,
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM, RECT, TRUE},
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        Graphics::Direct3D11::{ID3D11RenderTargetView, ID3D11Texture2D, D3D11_BOX, D3D11_TEXTURE2D_DESC},
        Graphics::Gdi::{
            BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, EnumDisplayMonitors, GetDC, GetDIBits, GetMonitorInfoW,
            ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, HDC, HMONITOR, MONITORINFO, SRCCOPY,
        },
        Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW},
        Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS},
        Media::Audio::{
            eCapture, eRender, AudioSessionStateExpired, EDataFlow, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
        },
        System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ},
        System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS},
        Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS},
        System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION},
        UI::WindowsAndMessaging::{
            EnumWindows, GetWindowLongW, GetWindowTextW, GetWindowRect, GetWindowThreadProcessId, IsHungAppWindow, IsIconic, IsWindow, IsWindowVisible, GWL_EXSTYLE,
            WS_EX_TOOLWINDOW,
        },
    },
};

/// O executável de um processo.
pub fn programa(pid: u32) -> Option<std::path::PathBuf> {
    caminho_do_processo(pid).map(Into::into)
}

/// Os programas de um processo e o número dele na Steam.
pub fn processo_do_jogo(pid: u32) -> (Vec<String>, Option<String>) {
    let c = caminho_do_processo(pid);
    let steam = c.as_ref().and_then(|c| super::nomes::numero_na_steam(std::path::Path::new(c)));
    (c.into_iter().collect(), steam)
}

fn nome_do_processo(pid: u32) -> Option<String> {
    let c = caminho_do_processo(pid)?;
    Some(super::nomes::do_executavel(&c, || escrito_no_executavel(&c)))
}

fn caminho_do_processo(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut b = [0u16; 1024];
        let mut n = b.len() as u32;
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n);
        let _ = CloseHandle(h);
        r.ok()?;
        Some(String::from_utf16_lossy(&b[..n as usize]))
    }
}

/// Descrição e nome do produto que quem fez o programa gravou nele.
fn escrito_no_executavel(caminho: &str) -> Vec<String> {
    let caminho = HSTRING::from(caminho);
    unsafe {
        let n = GetFileVersionInfoSizeW(&caminho, None);
        let mut dados = vec![0u8; n as usize];
        if n == 0 || GetFileVersionInfoW(&caminho, None, n, dados.as_mut_ptr() as *mut c_void).is_err() {
            return vec![];
        }
        // O ponteiro devolvido aponta para dentro de `dados`.
        let ler = |chave: &str| -> Option<&[u16]> {
            let (mut p, mut n) = (std::ptr::null_mut(), 0u32);
            VerQueryValueW(dados.as_ptr() as *const c_void, &HSTRING::from(chave), &mut p, &mut n).as_bool().then_some(())?;
            (!p.is_null() && n > 0).then(|| std::slice::from_raw_parts(p as *const u16, n as usize))
        };
        // Aqui o tamanho vem em bytes: dois números de 16 bits por idioma.
        let idioma = ler("\\VarFileInfo\\Translation").filter(|t| t.len() >= 4).map_or((0x0409, 0x04b0), |t| (t[0], t[1]));
        ["FileDescription", "ProductName"]
            .iter()
            .filter_map(|c| ler(&format!("\\StringFileInfo\\{:04x}{:04x}\\{c}", idioma.0, idioma.1)))
            .map(|t| String::from_utf16_lossy(t.split(|c| *c == 0).next().unwrap_or_default()))
            .collect()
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

unsafe extern "system" fn visitar_monitor(m: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> BOOL {
    (*(l.0 as *mut Vec<HMONITOR>)).push(m);
    TRUE
}

fn area_do_monitor(m: HMONITOR) -> Option<RECT> {
    let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(m, &mut i) }.as_bool().then_some(i.rcMonitor)
}

fn moldura(h: HWND) -> windows::core::Result<RECT> {
    let mut r = RECT::default();
    unsafe { DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut RECT as *mut c_void, size_of::<RECT>() as u32)? };
    Ok(r)
}

/// Onde está na tela o que se transmite: esquerda, topo, largura e altura. `None`
/// se não está à vista.
pub fn lugar_na_tela(j: &Janela) -> Option<[f32; 4]> {
    let id: usize = j.tela().unwrap_or(&j.id).parse().ok()?;
    let r = if j.tela().is_some() {
        area_do_monitor(HMONITOR(id as *mut c_void))?
    } else {
        let h = HWND(id as *mut c_void);
        let mut escondida = 0u32;
        unsafe {
            let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut escondida as *mut u32 as *mut c_void, size_of::<u32>() as u32);
            if escondida != 0 || !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
                return None;
            }
        }
        moldura(h).ok()?
    };
    (r.right > r.left && r.bottom > r.top).then(|| [r.left, r.top, r.right - r.left, r.bottom - r.top].map(|v| v as f32))
}

/// Todos os processos: o pai e o nome do executável de cada um.
fn processos() -> std::collections::BTreeMap<u32, (u32, String)> {
    let mut v = std::collections::BTreeMap::new();
    unsafe {
        let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return v };
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut tem = Process32FirstW(s, &mut p).is_ok();
        while tem {
            let n = p.szExeFile.iter().position(|c| *c == 0).unwrap_or(p.szExeFile.len());
            v.insert(p.th32ProcessID, (p.th32ParentProcessID, String::from_utf16_lossy(&p.szExeFile[..n])));
            tem = Process32NextW(s, &mut p).is_ok();
        }
        let _ = CloseHandle(s);
    }
    v
}

/// Processo principal do Discord, o que não é filho de outro Discord.
fn raiz_do_discord() -> Option<u32> {
    let mut p = processos();
    p.retain(|_, (_, nome)| e_discord(nome));
    p.iter().find(|(_, (pai, _))| !p.contains_key(pai)).map(|(pid, _)| *pid)
}

pub fn listar() -> Result<Vec<Janela>> {
    let mut monitores: Vec<HMONITOR> = vec![];
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(visitar_monitor), LPARAM(&mut monitores as *mut _ as isize)) };
    let mut v: Vec<Janela> = monitores
        .iter()
        .filter_map(|m| area_do_monitor(*m).map(|r| (m, r)))
        .enumerate()
        .map(|(i, (m, r))| {
            let (l, a) = ((r.right - r.left) as u32, (r.bottom - r.top) as u32);
            Janela::de_tela(&(m.0 as usize).to_string(), format!("Tela {}", i + 1), l, a)
        })
        .collect();
    unsafe { EnumWindows(Some(visitar), LPARAM(&mut v as *mut _ as isize))? };
    Ok(v)
}

/// Edição e compilação do Windows, para o registro.
pub fn sistema() -> String {
    use windows::{core::{w, PCWSTR}, Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ}};
    let ler = |nome: PCWSTR| {
        let mut b = [0u16; 128];
        let mut n = size_of_val(&b) as u32;
        let chave = w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");
        let r = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, chave, nome, RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as *mut c_void), Some(&mut n)) };
        if r.is_err() {
            return String::new();
        }
        String::from_utf16_lossy(&b).trim_end_matches('\0').to_string()
    };
    format!("{} {}, compilação {}", ler(w!("ProductName")), ler(w!("DisplayVersion")), ler(w!("CurrentBuild")))
}

/// Fotografa cada item da lista, um por vez. `cada` devolve falso para parar.
pub fn miniaturas(lista: &[Janela], largura_max: usize, mut cada: impl FnMut(&Janela, Option<Miniatura>) -> bool) -> Result<()> {
    for j in lista {
        if !cada(j, unsafe { miniatura(j, largura_max) }) {
            break;
        }
    }
    Ok(())
}

unsafe fn miniatura(j: &Janela, largura_max: usize) -> Option<Miniatura> {
    let id: usize = j.tela().unwrap_or(&j.id).parse().ok()?;
    let tela = GetDC(None);
    let dc = CreateCompatibleDC(Some(tela));
    // O retângulo da janela inclui uma borda invisível, que fica de fora.
    let (r, corte, h) = if j.tela().is_some() {
        let r = area_do_monitor(HMONITOR(id as *mut c_void)).unwrap_or_default();
        (r, r, None)
    } else {
        let h = HWND(id as *mut c_void);
        let (mut r, mut c) = (RECT::default(), RECT::default());
        // Uma janela travada nos travaria junto.
        if !IsIconic(h).as_bool() && !IsHungAppWindow(h).as_bool() {
            let _ = GetWindowRect(h, &mut r);
            c = r;
            let _ = DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut c as *mut RECT as *mut c_void, size_of::<RECT>() as u32);
        }
        (r, c, Some(h))
    };
    let (l, a) = (r.right - r.left, r.bottom - r.top);
    let mut pontos = vec![];
    if l > 0 && a > 0 {
        let bmp = CreateCompatibleBitmap(tela, l, a);
        let antes = SelectObject(dc, bmp.into());
        let ok = match h {
            // 2 = PW_RENDERFULLCONTENT: sem isto, o que a GPU desenha sai preto.
            Some(h) => PrintWindow(h, dc, PRINT_WINDOW_FLAGS(2)).as_bool(),
            None => BitBlt(dc, 0, 0, l, a, Some(tela), r.left, r.top, SRCCOPY).is_ok(),
        };
        SelectObject(dc, antes);
        if ok {
            pontos = vec![0u8; (l * a * 4) as usize];
            let mut i = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: l,
                    biHeight: -a, // De cima para baixo.
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            if GetDIBits(dc, bmp, 0, a as u32, Some(pontos.as_mut_ptr() as *mut c_void), &mut i, DIB_RGB_COLORS) == 0 {
                pontos.clear();
            }
        }
        let _ = DeleteObject(bmp.into());
    }
    let _ = DeleteDC(dc);
    ReleaseDC(None, tela);
    // Tudo preto é o que devolvem programas que não se deixam fotografar.
    if pontos.chunks_exact(4).all(|p| p[..3] == [0, 0, 0]) {
        return None;
    }
    let (x0, y0) = ((corte.left - r.left).clamp(0, l - 1), (corte.top - r.top).clamp(0, a - 1));
    let (lc, ac) = ((corte.right - corte.left).clamp(1, l - x0), (corte.bottom - corte.top).clamp(1, a - y0));
    Some(Miniatura::reduzir(lc as usize, ac as usize, largura_max, |x, y| {
        let i = ((y + y0 as usize) * l as usize + x + x0 as usize) * 4;
        [pontos[i + 2], pontos[i + 1], pontos[i]]
    }))
}

/// Encoder para imagens NV12 que já estão na memória comum.
pub fn codificar_da_memoria(q: Qualidade) -> Result<String> {
    let (l, a) = (q.altura_max * 16 / 9 & !1, q.altura_max & !1);
    Ok(format!("{SUBIR} ! {}", encoder(q, l, a)?))
}

const SUBIR: &str = "d3d11upload ! d3d11convert ! video/x-raw(memory:D3D11Memory),format=NV12";

/// O primeiro encoder que codifica de verdade neste computador. Estar
/// registrado não basta: uma placa pode recusar o tamanho, o formato ou estar
/// com o driver ruim. O que foi aprovado vale até o app fechar.
fn encoder(q: Qualidade, l: u32, a: u32) -> Result<String> {
    static APROVADOS: Mutex<Vec<((u32, u32, u32), usize)>> = Mutex::new(vec![]);
    let (lista, chave) = (encoders(q)?, (l, a, q.fps));
    let sabido = APROVADOS.lock().unwrap().iter().find(|x| x.0 == chave).map(|x| x.1);
    if let Some(e) = sabido.and_then(|i| lista.get(i)) {
        return Ok(e.clone());
    }
    for (i, e) in lista.iter().enumerate() {
        let nome = e.split_whitespace().find(|p| p.ends_with("enc")).unwrap_or_default();
        match super::codifica(&format!("{SUBIR} ! {e}"), l, a, q.fps) {
            Ok(()) => {
                crate::anotar!("encoder {nome} aprovado para {l}×{a}");
                APROVADOS.lock().unwrap().push((chave, i));
                return Ok(e.clone());
            }
            Err(m) => crate::anotar!("encoder {nome} recusado para {l}×{a}: {m}"),
        }
    }
    bail!("nenhum codificador de vídeo deste computador funcionou; envie o registro para nós")
}

/// Encoders H.264 em ordem de preferência. Os de GPU só ficam registrados no
/// GStreamer quando a placa correspondente existe.
fn encoders(q: Qualidade) -> Result<Vec<String>> {
    let tem = |n: &str| gst::ElementFactory::find(n).is_some();
    let s = |v: &str| v.to_string();
    let (k, vbv) = (q.kbps.to_string(), (q.kbps * 5 / 2 / q.fps).to_string());
    let comum = [("name", s("enc")), ("bitrate", k), ("b-frames", s("0")), ("bframes", s("0")), ("low-latency", s("true"))];
    let com = |extra: &[(&'static str, String)]| [&comum[..], extra].concat();
    let mut lista = vec![];
    if tem("nvd3d11h264enc") {
        lista.push(elemento(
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
        )?);
    }
    if tem("amfh264enc") {
        let e = elemento("amfh264enc", &com(&[("usage", s("ultra-low-latency")), ("rate-control", s("cbr")), ("gop-size", s("1024"))]))?;
        // Nas AMD que também codificam entrelaçado, como a RX 580, o GStreamer
        // (1.28 e o atual) anuncia só entrelaçado e recusa a tela. Pedindo o
        // perfil básico, que não tem entrelaçado, ele volta a aceitar.
        let basico = format!("{e} ! video/x-h264,profile=(string){{constrained-baseline,baseline}}");
        lista.extend([e, basico]);
    }
    if tem("qsvh264enc") {
        lista.push(elemento("qsvh264enc", &com(&[("rate-control", s("cbr")), ("gop-size", s("1024"))]))?);
    }
    // Daqui para baixo pode não haver GPU de vídeo: entregar em memória comum.
    const DESCER: &str = "d3d11download ! video/x-raw,format=NV12";
    if tem("mfh264enc") {
        lista.push(format!("{DESCER} ! {}", elemento("mfh264enc", &com(&[("rc-mode", s("cbr")), ("gop-size", s("1024"))]))?));
    }
    if tem("openh264enc") {
        lista.push(format!("{DESCER} ! {}", openh264(q)?));
    }
    Ok(lista)
}

/// Jogos em tela cheia se minimizam assim que se clica em outra janela.
pub fn minimizada(j: &Janela) -> bool {
    j.tela().is_none() && j.id.parse::<usize>().is_ok_and(|h| unsafe { IsIconic(HWND(h as *mut c_void)) }.as_bool())
}

pub fn montar_video(j: &Janela, q: Qualidade, mesa: &Arc<Mesa>, parar: Arc<AtomicBool>, ao_fechar: impl FnOnce(String) + Send + 'static) -> Result<gst::Bin> {
    let id: usize = j.tela().unwrap_or(&j.id).parse()?;
    let tela = j.tela().is_some();
    let existe = move || {
        if tela {
            area_do_monitor(HMONITOR(id as *mut c_void)).is_some()
        } else {
            unsafe { IsWindow(Some(HWND(id as *mut c_void))) }.as_bool()
        }
    };
    if !existe() {
        bail!(if tela { "o monitor não está mais ligado" } else { "a janela não existe mais" });
    }
    let r = if tela {
        area_do_monitor(HMONITOR(id as *mut c_void)).unwrap_or_default()
    } else {
        let h = HWND(id as *mut c_void);
        if unsafe { IsIconic(h) }.as_bool() {
            bail!("a janela se minimizou; volte para ela e tente de novo");
        }
        moldura(h)?
    };
    let (l, a) = tamanho_de_saida((r.right - r.left).max(2) as u32, (r.bottom - r.top).max(2) as u32, q.altura_max);
    // Se a janela mudar de tamanho, a imagem é encaixada com bordas.
    // Com a câmera no canto há duas conversões a mais, então só entram com ela.
    let com_camera = mesa.canto.ligado();
    let (formato, camera) = if com_camera { ("RGBA", CAMERA_POR_CIMA) } else { ("NV12", "") };
    let bin = gst::parse::bin_from_description(
        &format!(
            "{} ! video/x-raw(memory:D3D11Memory),framerate={}/1 ! d3d11convert add-borders=true ! \
             video/x-raw(memory:D3D11Memory),format={formato},width={l},height={a},pixel-aspect-ratio=1/1 ! \
             {PONTE} ! {camera} {}",
            elemento(
                "d3d11screencapturesrc",
                &[
                    ("capture-api", "wgc".into()),
                    (if tela { "monitor-handle" } else { "window-handle" }, id.to_string()),
                    ("name", "origem".into()),
                    ("show-cursor", super::CURSOR.load(Ordering::Relaxed).to_string()),
                    ("show-border", "false".into()),
                ],
            )?,
            q.fps,
            encoder(q, l, a)?
        ),
        true,
    )?;
    if com_camera {
        desenhar_camera(&bin, mesa);
    }
    let b = bin.clone();
    // Numa janela parada, a câmera não pode andar aos trancos.
    let espera = if com_camera { 33 } else { 100 };
    std::thread::Builder::new().name("captura".into()).spawn(move || {
        use gst::prelude::*;
        let origem = b.by_name("origem").unwrap();
        super::repetir(&b, espera, || {
            let cursor = super::CURSOR.load(Ordering::Relaxed);
            if origem.property::<bool>("show-cursor") != cursor {
                origem.set_property("show-cursor", cursor);
            }
            !parar.load(Ordering::Relaxed) && existe()
        });
        if !parar.load(Ordering::Relaxed) {
            ao_fechar(if tela { "o monitor foi desligado" } else { "a janela foi fechada" }.into());
        }
    })?;
    Ok(bin)
}

/// Ligar a câmera do canto exige remontar a captura.
pub const CANTO_NA_HORA: bool = false;

/// O desenho muda a imagem recebida. A conversão antes dele garante que não seja
/// a que a `PONTE` guarda para repetir.
const CAMERA_POR_CIMA: &str = "d3d11convert ! video/x-raw(memory:D3D11Memory),format=BGRA ! d3d11overlay name=camera ! \
    d3d11convert ! video/x-raw(memory:D3D11Memory),format=NV12 !";

fn desenhar_camera(bin: &gst::Bin, mesa: &Arc<Mesa>) {
    use gst::prelude::*;
    let mesa = mesa.clone();
    bin.by_name("camera").unwrap().connect("draw", false, move |v| {
        // O elemento já segura a placa para nós durante a chamada.
        let alvo = v[2].get::<gst::glib::Pointer>().unwrap_or(std::ptr::null_mut());
        let desenhou = unsafe { ID3D11RenderTargetView::from_raw_borrowed(&alvo) }.map(|alvo| desenhar(alvo, &mesa));
        if let Some(Err(e)) = &desenhou {
            crate::anotar!("câmera no canto: {e}");
        }
        Some(matches!(desenhou, Some(Ok(true))).to_value())
    });
}

fn desenhar(alvo: &ID3D11RenderTargetView, mesa: &Mesa) -> windows::core::Result<bool> {
    unsafe {
        let imagem: ID3D11Texture2D = alvo.GetResource()?.cast()?;
        let mut d = D3D11_TEXTURE2D_DESC::default();
        imagem.GetDesc(&mut d);
        let Some((q, x, y)) = mesa.canto.agora(d.Width, d.Height) else { return Ok(false) };
        let onde = D3D11_BOX { left: x, top: y, front: 0, right: x + q.largura, bottom: y + q.altura, back: 1 };
        alvo.GetDevice()?.GetImmediateContext()?.UpdateSubresource(&imagem, 0, Some(&onde), q.pixels.as_ptr() as *const c_void, q.largura * 4, 0);
    }
    Ok(true)
}

/// Programas com som aberto agora.
fn sessoes() -> std::collections::BTreeSet<u32> {
    let ler = || -> windows::core::Result<std::collections::BTreeSet<u32>> {
        let mut v = std::collections::BTreeSet::new();
        unsafe {
            // Já iniciado nesta thread não é erro.
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let lista: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let saidas = lista.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            for i in 0..saidas.GetCount()? {
                let g: IAudioSessionManager2 = saidas.Item(i)?.Activate(CLSCTX_ALL, None)?;
                let sessoes = g.GetSessionEnumerator()?;
                for k in 0..sessoes.GetCount()? {
                    let s: IAudioSessionControl2 = sessoes.GetSession(k)?.cast()?;
                    if s.GetState()? != AudioSessionStateExpired {
                        v.insert(s.GetProcessId().unwrap_or(0));
                    }
                }
            }
        }
        Ok(v)
    };
    let mut v = ler().unwrap_or_default();
    v.retain(|p| *p != 0 && *p != std::process::id());
    v
}

/// Sem o Discord, nem nós.
fn com_som() -> std::collections::BTreeSet<u32> {
    let processos = processos();
    let mut v = sessoes();
    v.retain(|p| processos.get(p).is_some_and(|(_, nome)| !e_discord(nome)));
    sem_filhos(v, &processos)
}

type Processos = std::collections::BTreeMap<u32, (u32, String)>;

fn sem_filhos(mut v: std::collections::BTreeSet<u32>, processos: &Processos) -> std::collections::BTreeSet<u32> {
    // A captura inclui os filhos; um filho listado à parte sairia dobrado.
    let todos = v.clone();
    v.retain(|p| !pais(*p, processos).iter().any(|pai| todos.contains(pai)));
    v
}

fn pais(pid: u32, processos: &Processos) -> Vec<u32> {
    let mut v = vec![];
    let mut atual = pid;
    while let Some((pai, _)) = processos.get(&atual).filter(|(pai, _)| v.len() < 32 && *pai != atual) {
        v.push(*pai);
        atual = *pai;
    }
    v
}

fn aparelhos(fluxo: EDataFlow) -> windows::core::Result<Vec<Aparelho>> {
    let mut v = vec![];
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let lista: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let todos = lista.EnumAudioEndpoints(fluxo, DEVICE_STATE_ACTIVE)?;
        for i in 0..todos.GetCount()? {
            let a = todos.Item(i)?;
            let id = a.GetId()?;
            let texto = id.to_string().unwrap_or_default();
            CoTaskMemFree(Some(id.0 as *const c_void));
            let nome = a.OpenPropertyStore(STGM_READ).and_then(|p| p.GetValue(&PKEY_Device_FriendlyName)).map(|n| n.to_string()).unwrap_or_default();
            v.push(Aparelho { nome: if nome.is_empty() { "Aparelho sem nome".into() } else { nome }, id: texto });
        }
    }
    v.sort_by_key(|a| (a.nome.to_lowercase(), a.id.clone()));
    Ok(v)
}

/// Aparelhos e programas com som aberto agora. `j` já entra por conta própria.
pub fn oferta_de_som(j: Option<&Janela>) -> Result<Oferta> {
    let processos = processos();
    let nossa = j.map(|j| j.pid).filter(|p| *p != 0);
    let mut com = sessoes();
    com.retain(|p| processos.contains_key(p) && nossa.is_none_or(|n| *p != n && !pais(*p, &processos).contains(&n)));
    let mut programas: Vec<Programa> = sem_filhos(com, &processos).into_iter().map(|pid| Programa { pid, nome: nome_do_processo(pid).unwrap_or_else(|| processos[&pid].1.clone()) }).collect();
    programas.sort_by_key(|p| (p.nome.to_lowercase(), p.pid));
    Ok(Oferta { programas, saidas: aparelhos(eRender)?, microfones: aparelhos(eCapture)? })
}

/// Som atrasa quando o jogo ocupa o processador inteiro.
pub fn pressa() {
    use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
}

/// O que capturar quando a transmissão é a tela inteira.
#[derive(PartialEq, Debug)]
enum Som {
    /// Tudo menos um processo e seus filhos. O Windows só aceita um.
    TudoMenos(u32),
    /// Com o Discord aberto e o nosso próprio som (amigos ou avisos), são dois a
    /// excluir: em vez disso somamos os outros programas.
    Soma(std::collections::BTreeSet<u32>),
}

impl Som {
    fn agora() -> Self {
        match (raiz_do_discord(), super::ASSISTINDO.load(Ordering::Relaxed) || crate::avisos::LIGADOS.load(Ordering::Relaxed)) {
            (Some(_), true) => Self::Soma(com_som()),
            (Some(d), false) => Self::TudoMenos(d),
            // Sem Discord, excluir a nós mesmos equivale a capturar tudo.
            (None, _) => Self::TudoMenos(std::process::id()),
        }
    }

    /// Só vale refazer se algo que deveria estar (ou não) no som mudou.
    fn serve_para(&self, novo: &Self) -> bool {
        match (self, novo) {
            (Self::Soma(a), Self::Soma(b)) => b.is_subset(a),
            _ => self == novo,
        }
    }
}

const CRU: &str = "audio/x-raw,format=F32LE,rate=48000,channels=2,layout=interleaved";

/// Leva o som de `fonte` à mesa enquanto `vale`.
fn tocar(fonte: &str, canal: &Arc<Canal>, vale: impl Fn() -> bool) -> Result<()> {
    use gst::prelude::*;
    // Na soma, a cadeia que segue o misturador precisa vir junto dele.
    const FIM: &str = "appsink name=mesa sync=false async=false";
    let d = match fonte.split_once(" audiotestsrc ") {
        Some((mistura, ramos)) => format!("{} ! audioconvert ! {CRU} ! {FIM} audiotestsrc {ramos}", mistura.trim_end()),
        None => format!("{fonte} ! audioconvert ! {CRU} ! {FIM}"),
    };
    let p = gst::parse::launch(&d)?.downcast::<gst::Pipeline>().map_err(|_| anyhow::anyhow!("pipeline"))?;
    let c = canal.clone();
    p.by_name("mesa").unwrap().downcast::<gst_app::AppSink>().unwrap().set_callbacks(
        gst_app::AppSinkCallbacks::builder()
            .new_sample(move |s| {
                let s = s.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                if let Some(m) = s.buffer().and_then(|b| b.map_readable().ok()) {
                    c.empurrar(&m);
                    c.problema(None);
                }
                Ok(gst::FlowSuccess::Ok)
            })
            .build(),
    );
    let mut r = p.set_state(gst::State::Playing).map(|_| ()).map_err(|_| anyhow::anyhow!("não abriu"));
    while !canal.parou() && vale() {
        let espera = gst::ClockTime::from_mseconds(200);
        if let Some(gst::MessageView::Error(e)) = p.bus().unwrap().timed_pop_filtered(espera, &[gst::MessageType::Error]).as_ref().map(|m| m.view()) {
            r = Err(anyhow::anyhow!("{}", e.error()));
        }
        if r.is_err() {
            break;
        }
    }
    let _ = p.set_state(gst::State::Null);
    r
}

/// Leva o som de uma fonte à mesa até ela dispensar o canal.
pub fn captar(f: &Fonte, j: &Janela, canal: Arc<Canal>) -> Result<()> {
    const AJUSTE: &str = "low-latency=true ! queue max-size-time=100000000 leaky=downstream ! audioconvert ! audioresample ! audio/x-raw,rate=48000,channels=2";
    let processo = |modo: &str, pid: u32| format!("wasapi2src loopback=true loopback-mode={modo}-process-tree loopback-target-pid={pid} {AJUSTE}");
    let aparelho = |extra: &str, id: &str| {
        let id = if id.is_empty() { String::new() } else { format!("device=\"{id}\"") };
        format!("wasapi2src {extra} {id} {AJUSTE}")
    };
    while !canal.parou() {
        let r = match f {
            Fonte::Escolhida if j.tela().is_some() => {
                let som = Som::agora();
                crate::anotar!("áudio: {som:?}");
                let d = match &som {
                    Som::TudoMenos(pid) => processo("exclude", *pid),
                    Som::Soma(pids) => {
                        // O silêncio mantém o som correndo mesmo sem programa nenhum.
                        let mut d = "audiomixer name=soma ! audio/x-raw,rate=48000,channels=2 \
                            audiotestsrc is-live=true wave=silence ! audio/x-raw,rate=48000,channels=2 ! soma. "
                            .to_string();
                        for p in pids {
                            d += &format!("{} ! soma. ", processo("include", *p));
                        }
                        d
                    }
                };
                tocar(&d, &canal, || som.serve_para(&Som::agora()))
            }
            Fonte::Escolhida => tocar(&processo("include", j.pid), &canal, || true),
            Fonte::Programa(pid) => tocar(&processo("include", *pid), &canal, || true),
            Fonte::Aparelho(id) => tocar(&aparelho("loopback=true", id), &canal, || true),
            Fonte::Microfone(id) => tocar(&aparelho("", id), &canal, || true),
        };
        if let Err(e) = r {
            canal.problema(Some(format!("{e:#}")));
            // Um aparelho desligado pode voltar.
            for _ in 0..20 {
                if canal.parou() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
    }
    Ok(())
}

/// O programa não tem console no Windows; sem isto um erro ao abrir seria mudo.
pub fn mostrar_erro(texto: &str) {
    use windows::{core::HSTRING, Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR}};
    unsafe { MessageBoxW(None, &HSTRING::from(texto), &HSTRING::from("cyberstand."), MB_ICONERROR) };
}

#[cfg(test)]
mod testes {
    use super::*;

    /// O trecho de verdade, em Direct3D: o verde da câmera só no canto escolhido,
    /// e sem estragar a imagem que a `PONTE` guarda.
    #[test]
    fn camera_aparece_no_canto_na_gpu() {
        use gst::prelude::*;
        gst::init().unwrap();
        let mesa = Arc::new(Mesa::default());
        crate::canto::testes::verde(&mesa.canto, 640, 360);
        let bin = gst::parse::bin_from_description(
            &format!(
                "videotestsrc is-live=true num-buffers=1 pattern=red ! video/x-raw,format=RGBA,width=640,height=360,framerate=30/1 ! d3d11upload ! video/x-raw(memory:D3D11Memory),format=RGBA ! {PONTE} ! \
                 {CAMERA_POR_CIMA} d3d11convert ! video/x-raw(memory:D3D11Memory),format=RGBA ! d3d11download ! capsfilter caps=video/x-raw,format=RGBA"
            ),
            true,
        )
        .unwrap();
        desenhar_camera(&bin, &mesa);
        let p = gst::Pipeline::new();
        let saida = gst_app::AppSink::builder().sync(false).max_buffers(1).drop(true).build();
        p.add_many([bin.upcast_ref::<gst::Element>(), saida.upcast_ref()]).unwrap();
        bin.link(&saida).unwrap();
        let parar = Arc::new(AtomicBool::new(false));
        let (b, pr) = (bin.clone(), parar.clone());
        let fio = std::thread::spawn(move || crate::plataforma::repetir(&b, 33, || !pr.load(Ordering::Relaxed)));
        p.set_state(gst::State::Playing).unwrap();
        let ponto = |x: usize, y: usize| {
            let s = (0..4).map(|_| saida.try_pull_sample(gst::ClockTime::from_seconds(10)).expect("sem imagem")).last().unwrap();
            let passo = gst_video::VideoInfo::from_caps(s.caps().unwrap()).unwrap().stride()[0] as usize;
            let m = s.buffer().unwrap().map_readable().unwrap();
            let i = y * passo + x * 4;
            [m[i], m[i + 1], m[i + 2]]
        };
        let verde = |c: [u8; 3]| c[1] > 180 && c[0] < 80 && c[2] < 80;
        let vermelho = |c: [u8; 3]| c[0] > 180 && c[1] < 80;
        assert!(verde(ponto(570, 310)), "{:?}", ponto(570, 310));
        assert!(vermelho(ponto(570, 40)) && vermelho(ponto(60, 310)));
        // Só um quadro foi capturado: se o desenho o tivesse mudado, sobraria rastro.
        mesa.canto.mudar_lugar(crate::canto::Lugar { lado: crate::canto::Lado::CimaEsquerda, ..Default::default() });
        assert!(verde(ponto(60, 40)) && vermelho(ponto(570, 310)));
        parar.store(true, Ordering::Relaxed);
        fio.join().unwrap();
        p.set_state(gst::State::Null).unwrap();
    }

    #[test]
    fn lista_o_que_pode_ir_no_som() {
        // O computador do teste pode não ter aparelho nenhum, mas a consulta vale.
        let o = oferta_de_som(None).unwrap();
        println!("{o:?}");
        assert!(o.saidas.iter().chain(&o.microfones).all(|a| !a.id.is_empty()));
    }

    #[test]
    fn microfone_ausente_vira_aviso_e_nao_derruba_nada() {
        gst::init().unwrap();
        let mesa = Mesa::default();
        let id = "{0.0.1.00000000}.{00000000-0000-0000-0000-000000000000}";
        mesa.mudar(|e| (e.mic_ligado, e.microfone) = (true, id.into()));
        mesa.no_ar(&Janela { id: "camera:x".into(), ..Default::default() });
        let t = std::time::Instant::now();
        while mesa.ler(&Fonte::Microfone(id.into())).unwrap().problema.is_none() {
            assert!(t.elapsed().as_secs() < 10);
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    #[test]
    fn le_o_nome_gravado_no_executavel() {
        let v = escrito_no_executavel(r"C:\Windows\explorer.exe");
        assert!(v.len() == 2 && v[0].contains("Explorer") && v[1].contains("Windows"), "{v:?}");
        assert!(escrito_no_executavel(r"C:\nada.exe").is_empty());
    }
}
