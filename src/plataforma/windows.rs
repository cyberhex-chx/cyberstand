//! Captura no Windows: janela por Windows Graphics Capture e som por WASAPI
//! process loopback (Windows 10 2004 ou mais novo), tudo em memória D3D11.

use super::{e_discord, elemento, openh264, tamanho_de_saida, OPUS, PONTE, Janela, Miniatura, Qualidade};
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
        Graphics::Gdi::{
            BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, EnumDisplayMonitors, GetDC, GetDIBits, GetMonitorInfoW,
            ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, HDC, HMONITOR, MONITORINFO, SRCCOPY,
        },
        Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW},
        Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS},
        Media::Audio::{
            eRender, AudioSessionStateExpired, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
        },
        System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED},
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

pub fn montar_video(j: &Janela, q: Qualidade, parar: Arc<AtomicBool>, ao_fechar: impl FnOnce(String) + Send + 'static) -> Result<gst::Bin> {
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
        let mut r = RECT::default();
        unsafe {
            if IsIconic(h).as_bool() {
                bail!("a janela está minimizada; restaure e tente de novo");
            }
            DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut RECT as *mut c_void, size_of::<RECT>() as u32)?;
        }
        r
    };
    let (l, a) = tamanho_de_saida((r.right - r.left).max(2) as u32, (r.bottom - r.top).max(2) as u32, q.altura_max);
    // Se a janela mudar de tamanho, a imagem é encaixada com bordas.
    let bin = gst::parse::bin_from_description(
        &format!(
            "{} ! video/x-raw(memory:D3D11Memory),framerate={}/1 ! d3d11convert add-borders=true ! \
             video/x-raw(memory:D3D11Memory),format=NV12,width={l},height={a},pixel-aspect-ratio=1/1 ! \
             {PONTE} ! {}",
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
    let b = bin.clone();
    std::thread::Builder::new().name("captura".into()).spawn(move || {
        use gst::prelude::*;
        let origem = b.by_name("origem").unwrap();
        super::repetir(&b, || {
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

/// Programas com som aberto agora, menos o Discord e nós.
fn com_som() -> std::collections::BTreeSet<u32> {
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
    let processos = processos();
    let eu = std::process::id();
    v.retain(|p| *p != 0 && *p != eu && processos.get(p).is_some_and(|(_, nome)| !e_discord(nome)));
    // A captura inclui os filhos; um filho listado à parte sairia dobrado.
    let todos = v.clone();
    v.retain(|p| {
        let (mut atual, mut voltas) = (*p, 0);
        while let Some((pai, _)) = processos.get(&atual).filter(|_| voltas < 32) {
            if todos.contains(pai) {
                return false;
            }
            (atual, voltas) = (*pai, voltas + 1);
        }
        true
    });
    v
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

pub fn montar_audio(j: &Janela, parar: Arc<AtomicBool>, refazer: impl Fn() + Send + 'static) -> Result<Option<gst::Bin>> {
    let captura = |modo: &str, pid: u32| {
        format!(
            "wasapi2src loopback=true loopback-mode={modo}-process-tree loopback-target-pid={pid} low-latency=true ! \
             queue max-size-time=100000000 leaky=downstream ! audioconvert ! audioresample ! audio/x-raw,rate=48000,channels=2"
        )
    };
    let fonte = if j.tela().is_some() {
        let som = Som::agora();
        crate::anotar!("áudio: {som:?}");
        let d = match &som {
            Som::TudoMenos(pid) => captura("exclude", *pid),
            Som::Soma(pids) => {
                // O silêncio mantém o som correndo mesmo sem programa nenhum.
                let mut d = "audiomixer name=soma ! audio/x-raw,rate=48000,channels=2 \
                    audiotestsrc is-live=true wave=silence ! audio/x-raw,rate=48000,channels=2 ! soma. "
                    .to_string();
                for p in pids {
                    d += &format!("{} ! soma. ", captura("include", *p));
                }
                d
            }
        };
        std::thread::spawn(move || {
            while !parar.load(Ordering::Relaxed) {
                if !som.serve_para(&Som::agora()) {
                    return refazer();
                }
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
        });
        d
    } else {
        captura("include", j.pid)
    };
    // Na soma, a cadeia que segue o misturador precisa vir junto dele.
    let d = match fonte.split_once(" audiotestsrc ") {
        Some((mistura, ramos)) => format!("{} ! {OPUS} audiotestsrc {ramos}", mistura.trim_end()),
        None => format!("{fonte} ! {OPUS}"),
    };
    Ok(Some(gst::parse::bin_from_description(&d, true)?))
}

/// O programa não tem console no Windows; sem isto um erro ao abrir seria mudo.
pub fn mostrar_erro(texto: &str) {
    use windows::{core::HSTRING, Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR}};
    unsafe { MessageBoxW(None, &HSTRING::from(texto), &HSTRING::from("cyberstand."), MB_ICONERROR) };
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn le_o_nome_gravado_no_executavel() {
        let v = escrito_no_executavel(r"C:\Windows\explorer.exe");
        assert!(v.len() == 2 && v[0].contains("Explorer") && v[1].contains("Windows"), "{v:?}");
        assert!(escrito_no_executavel(r"C:\nada.exe").is_empty());
    }
}
