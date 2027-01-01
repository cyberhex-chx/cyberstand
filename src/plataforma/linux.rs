//! Captura de janela por `ext-image-copy-capture-v1`: o compositor copia a
//! janela direto para um DMABuf nosso, que vai ao encoder sem passar pela CPU.

use super::{elemento, tamanho_de_saida, Janela, Miniatura, Qualidade, TELA};
use crate::mesa::Mesa;
use anyhow::{anyhow, bail, Context, Result};
use gst::prelude::*;
use gst_allocators::prelude::*;
use std::{
    collections::HashMap,
    fs::File,
    io::{Read, Write},
    os::{
        fd::{AsFd, AsRawFd, FromRawFd, IntoRawFd},
        unix::{fs::MetadataExt, net::UnixStream},
    },
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use wayland_client::{
    delegate_noop, event_created_child,
    protocol::{
        wl_buffer::WlBuffer,
        wl_output::{self, WlOutput},
        wl_registry,
        wl_shm::{self, WlShm},
        wl_shm_pool::WlShmPool,
    },
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum,
};
use wayland_protocols::{
    ext::{
        foreign_toplevel_list::v1::client::{
            ext_foreign_toplevel_handle_v1::{self as handle, ExtForeignToplevelHandleV1},
            ext_foreign_toplevel_list_v1::{self as lista, ExtForeignToplevelListV1},
        },
        image_capture_source::v1::client::{
            ext_foreign_toplevel_image_capture_source_manager_v1::ExtForeignToplevelImageCaptureSourceManagerV1 as GerenteFonte,
            ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1 as GerenteFonteTela,
            ext_image_capture_source_v1::ExtImageCaptureSourceV1,
        },
        image_copy_capture::v1::client::{
            ext_image_copy_capture_frame_v1::{self as quadro, ExtImageCopyCaptureFrameV1},
            ext_image_copy_capture_manager_v1::{
                ExtImageCopyCaptureManagerV1 as GerenteCaptura, Options,
            },
            ext_image_copy_capture_session_v1::{self as sessao, ExtImageCopyCaptureSessionV1},
        },
    },
    wp::linux_dmabuf::zv1::client::{
        zwp_linux_buffer_params_v1::{Flags, ZwpLinuxBufferParamsV1},
        zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1,
    },
};
use wayland_protocols_hyprland::toplevel_mapping::v1::client::{
    hyprland_toplevel_mapping_manager_v1::HyprlandToplevelMappingManagerV1 as GerenteMapa,
    hyprland_toplevel_window_mapping_handle_v1::{
        self as mapa, HyprlandToplevelWindowMappingHandleV1,
    },
};

pub use super::linux_audio::{captar, oferta_de_som};

/// O PipeWire já trata as threads de som; a mesa não precisa de prioridade.
pub fn pressa() {}

/// Quadros em voo: um sendo capturado, um retido para repetição e o resto
/// dentro do encoder.
const BUFFERS: usize = 6;
/// Janela parada não gera quadros; repetimos o último para que pedidos de
/// quadro-chave (alguém entrando) sejam atendidos.
const REPETIR_APOS: Duration = Duration::from_millis(100);

struct Topo {
    handle: ExtForeignToplevelHandleV1,
    id: String,
    titulo: String,
    app: String,
    endereco: Option<u64>,
}

struct Monitor {
    saida: WlOutput,
    nome: String,
    largura: u32,
    altura: u32,
}

#[derive(Default, Clone, PartialEq)]
struct Restricoes {
    largura: u32,
    altura: u32,
    dispositivo: u64,
    formatos: Vec<(u32, Vec<u64>)>,
    /// Formatos aceitos em memória comum, usada só nas miniaturas.
    comuns: Vec<wl_shm::Format>,
}

#[derive(Clone, Copy, PartialEq)]
enum Situacao {
    Ocioso,
    Aguardando,
    Pronto,
    Falhou,
}

struct Estado {
    globais: HashMap<String, (u32, u32)>,
    /// Há um `wl_output` por monitor, então eles não cabem em `globais`.
    saidas: Vec<(u32, u32)>,
    monitores: Vec<Monitor>,
    topos: Vec<Topo>,
    lendo: Restricoes,
    restricoes: Option<Restricoes>,
    situacao: Situacao,
    encerrada: bool,
}

impl Dispatch<wl_registry::WlRegistry, ()> for Estado {
    fn event(s: &mut Self, _: &wl_registry::WlRegistry, e: wl_registry::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_registry::Event::Global { name, interface, version } = e {
            if interface == WlOutput::interface().name {
                s.saidas.push((name, version));
            }
            s.globais.insert(interface, (name, version));
        }
    }
}

impl Dispatch<WlOutput, usize> for Estado {
    fn event(s: &mut Self, _: &WlOutput, e: wl_output::Event, i: &usize, _: &Connection, _: &QueueHandle<Self>) {
        let Some(m) = s.monitores.get_mut(*i) else { return };
        match e {
            wl_output::Event::Name { name } => m.nome = name,
            wl_output::Event::Mode { flags: WEnum::Value(f), width, height, .. } if f.contains(wl_output::Mode::Current) => {
                m.largura = width as u32;
                m.altura = height as u32;
            }
            _ => {}
        }
    }
}

impl Dispatch<ExtForeignToplevelListV1, ()> for Estado {
    fn event(s: &mut Self, _: &ExtForeignToplevelListV1, e: lista::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let lista::Event::Toplevel { toplevel } = e {
            s.topos.push(Topo { handle: toplevel, id: String::new(), titulo: String::new(), app: String::new(), endereco: None });
        }
    }
    event_created_child!(Estado, ExtForeignToplevelListV1, [
        lista::EVT_TOPLEVEL_OPCODE => (ExtForeignToplevelHandleV1, ()),
    ]);
}

impl Dispatch<ExtForeignToplevelHandleV1, ()> for Estado {
    fn event(s: &mut Self, h: &ExtForeignToplevelHandleV1, e: handle::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        let Some(t) = s.topos.iter_mut().find(|t| t.handle == *h) else { return };
        match e {
            handle::Event::Title { title } => t.titulo = title,
            handle::Event::AppId { app_id } => t.app = app_id,
            handle::Event::Identifier { identifier } => t.id = identifier,
            handle::Event::Closed => s.topos.retain(|t| t.handle != *h),
            _ => {}
        }
    }
}

impl Dispatch<HyprlandToplevelWindowMappingHandleV1, usize> for Estado {
    fn event(s: &mut Self, _: &HyprlandToplevelWindowMappingHandleV1, e: mapa::Event, i: &usize, _: &Connection, _: &QueueHandle<Self>) {
        if let mapa::Event::WindowAddress { address_hi, address } = e {
            if let Some(t) = s.topos.get_mut(*i) {
                t.endereco = Some((address_hi as u64) << 32 | address as u64);
            }
        }
    }
}

impl Dispatch<ExtImageCopyCaptureSessionV1, ()> for Estado {
    fn event(s: &mut Self, _: &ExtImageCopyCaptureSessionV1, e: sessao::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match e {
            sessao::Event::BufferSize { width, height } => {
                s.lendo.largura = width;
                s.lendo.altura = height;
            }
            sessao::Event::DmabufDevice { device } => {
                if let Ok(b) = device[..].try_into() {
                    s.lendo.dispositivo = u64::from_ne_bytes(b);
                }
            }
            sessao::Event::DmabufFormat { format, modifiers } => {
                let mods = modifiers.chunks_exact(8).map(|c| u64::from_ne_bytes(c.try_into().unwrap())).collect();
                s.lendo.formatos.retain(|(f, _)| *f != format);
                s.lendo.formatos.push((format, mods));
            }
            sessao::Event::ShmFormat { format: WEnum::Value(f) } => s.lendo.comuns.push(f),
            sessao::Event::Done => s.restricoes = Some(s.lendo.clone()),
            sessao::Event::Stopped => s.encerrada = true,
            _ => {}
        }
    }
}

impl Dispatch<ExtImageCopyCaptureFrameV1, ()> for Estado {
    fn event(s: &mut Self, _: &ExtImageCopyCaptureFrameV1, e: quadro::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match e {
            quadro::Event::Ready => s.situacao = Situacao::Pronto,
            quadro::Event::Failed { reason } => {
                s.situacao = Situacao::Falhou;
                if matches!(reason, WEnum::Value(quadro::FailureReason::Stopped)) {
                    s.encerrada = true;
                }
            }
            _ => {}
        }
    }
}

delegate_noop!(Estado: GerenteFonte);
delegate_noop!(Estado: GerenteFonteTela);
delegate_noop!(Estado: ExtImageCaptureSourceV1);
delegate_noop!(Estado: GerenteCaptura);
delegate_noop!(Estado: GerenteMapa);
delegate_noop!(Estado: ignore ZwpLinuxDmabufV1);
delegate_noop!(Estado: ignore ZwpLinuxBufferParamsV1);
delegate_noop!(Estado: ignore WlBuffer);
delegate_noop!(Estado: ignore WlShm);
delegate_noop!(Estado: ignore WlShmPool);

struct Sessao {
    conexao: Connection,
    fila: EventQueue<Estado>,
    registro: wl_registry::WlRegistry,
    e: Estado,
}

impl Sessao {
    fn abrir() -> Result<Self> {
        let conexao = Connection::connect_to_env().context("sem sessão Wayland")?;
        let mut fila = conexao.new_event_queue();
        let registro = conexao.display().get_registry(&fila.handle(), ());
        let mut e = Estado {
            globais: HashMap::new(),
            saidas: vec![],
            monitores: vec![],
            topos: vec![],
            lendo: Restricoes::default(),
            restricoes: None,
            situacao: Situacao::Ocioso,
            encerrada: false,
        };
        fila.roundtrip(&mut e)?;
        let mut s = Self { conexao, fila, registro, e };
        s.global::<ExtForeignToplevelListV1>(1)?;
        for (i, (nome, v)) in s.e.saidas.clone().into_iter().enumerate() {
            let saida = s.registro.bind(nome, v.min(4), &s.fila.handle(), i);
            s.e.monitores.push(Monitor { saida, nome: String::new(), largura: 0, altura: 0 });
        }
        s.fila.roundtrip(&mut s.e)?;
        s.fila.roundtrip(&mut s.e)?;
        Ok(s)
    }

    fn global<I>(&self, versao_max: u32) -> Result<I>
    where
        I: Proxy + 'static,
        Estado: Dispatch<I, ()>,
    {
        let nome = I::interface().name;
        let (id, v) = self.e.globais.get(nome).ok_or_else(|| anyhow!("o compositor não oferece {nome}"))?;
        Ok(self.registro.bind(*id, (*v).min(versao_max), &self.fila.handle(), ()))
    }

    /// Pergunta o endereço de cada janela no Hyprland.
    fn enderecar(&mut self) -> Result<()> {
        let mapa = self.global::<GerenteMapa>(1)?;
        let qh = self.fila.handle();
        for (i, t) in self.e.topos.iter().enumerate() {
            mapa.get_window_for_toplevel(&t.handle, &qh, i);
        }
        self.fila.roundtrip(&mut self.e)?;
        Ok(())
    }

    fn origem(&self, id: &str) -> Result<ExtImageCaptureSourceV1> {
        let qh = self.fila.handle();
        Ok(if let Some(nome) = id.strip_prefix(TELA) {
            let m = self.e.monitores.iter().find(|m| m.nome == nome).ok_or_else(|| anyhow!("o monitor não está mais ligado"))?;
            self.global::<GerenteFonteTela>(1)?.create_source(&m.saida, &qh, ())
        } else {
            let topo = self.e.topos.iter().find(|t| t.id == id).ok_or_else(|| anyhow!("a janela não existe mais"))?;
            self.global::<GerenteFonte>(1)?.create_source(&topo.handle, &qh, ())
        })
    }

    /// Processa eventos até a condição valer ou o prazo acabar.
    fn esperar(&mut self, prazo: Instant, pronto: impl Fn(&Estado) -> bool) -> Result<bool> {
        loop {
            self.fila.dispatch_pending(&mut self.e)?;
            if pronto(&self.e) {
                return Ok(true);
            }
            let resta = prazo.saturating_duration_since(Instant::now());
            if resta.is_zero() {
                return Ok(false);
            }
            self.fila.flush()?;
            let Some(leitura) = self.fila.prepare_read() else { continue };
            let mut p = libc::pollfd { fd: self.conexao.as_fd().as_raw_fd(), events: libc::POLLIN, revents: 0 };
            let t = libc::timespec { tv_sec: resta.as_secs() as _, tv_nsec: resta.subsec_nanos() as _ };
            if unsafe { libc::ppoll(&mut p, 1, &t, std::ptr::null()) } > 0 {
                leitura.read()?;
            }
        }
    }
}

fn perguntar_ao_hyprland(o_que: &str) -> Result<Vec<serde_json::Value>> {
    let caminho = format!(
        "{}/hypr/{}/.socket.sock",
        std::env::var("XDG_RUNTIME_DIR")?,
        std::env::var("HYPRLAND_INSTANCE_SIGNATURE")?
    );
    let mut s = UnixStream::connect(caminho)?;
    s.set_read_timeout(Some(Duration::from_secs(2)))?;
    s.write_all(format!("j/{o_que}").as_bytes())?;
    let mut txt = String::new();
    s.read_to_string(&mut txt)?;
    Ok(serde_json::from_str(&txt)?)
}

fn endereco(c: &serde_json::Value) -> Option<u64> {
    u64::from_str_radix(c["address"].as_str()?.trim_start_matches("0x"), 16).ok()
}

/// O endereço, no Hyprland, da janela deste programa com um título.
pub fn nossa_janela(titulo: &str) -> Option<u64> {
    achar_janela(&perguntar_ao_hyprland("clients").ok()?, std::process::id(), titulo)
}

fn achar_janela(clientes: &[serde_json::Value], pid: u32, titulo: &str) -> Option<u64> {
    clientes.iter().find(|c| c["pid"] == pid && c["title"] == titulo).and_then(endereco)
}

/// Endereço da janela no Hyprland → PID do dono.
fn pids_do_hyprland() -> Result<HashMap<u64, u32>> {
    Ok(perguntar_ao_hyprland("clients")?.iter().filter_map(|c| Some((endereco(c)?, c["pid"].as_u64()? as u32))).collect())
}

/// O monitor em que uma janela está à vista, e onde nele: esquerda, topo, largura e
/// altura. `None` se ela está em outra área, ou se não dá para saber.
pub fn lugar_da_janela(id: &str) -> Option<(String, [f32; 4])> {
    // O endereço não muda enquanto a janela existir; achá-lo é que custa.
    static ACHADAS: std::sync::Mutex<Option<(String, u64)>> = std::sync::Mutex::new(None);
    let guardado = ACHADAS.lock().unwrap().clone().filter(|(i, _)| i == id).map(|(_, e)| e);
    let e = guardado.or_else(|| {
        let mut s = Sessao::abrir().ok()?;
        s.enderecar().ok()?;
        s.e.topos.iter().find(|t| t.id == id)?.endereco
    })?;
    *ACHADAS.lock().unwrap() = Some((id.into(), e));
    no_monitor(e, &perguntar_ao_hyprland("clients").ok()?, &perguntar_ao_hyprland("monitors").ok()?)
}

fn no_monitor(e: u64, janelas: &[serde_json::Value], monitores: &[serde_json::Value]) -> Option<(String, [f32; 4])> {
    let c = janelas.iter().find(|c| endereco(c) == Some(e))?;
    let m = monitores.iter().find(|m| m["id"] == c["monitor"])?;
    let area = &c["workspace"]["id"];
    if c["hidden"] == true || !(c["pinned"] == true || *area == m["activeWorkspace"]["id"] || *area == m["specialWorkspace"]["id"]) {
        return None;
    }
    let n = |v: &serde_json::Value| v.as_f64().map(|v| v as f32);
    Some((m["name"].as_str()?.into(), [n(&c["at"][0])? - n(&m["x"])?, n(&c["at"][1])? - n(&m["y"])?, n(&c["size"][0])?, n(&c["size"][1])?]))
}

/// O Hyprland não minimiza: uma janela em outra área continua dando imagem.
pub fn minimizada(_: &Janela) -> bool {
    false
}

pub fn listar() -> Result<Vec<Janela>> {
    let mut s = Sessao::abrir()?;
    let _ = s.enderecar();
    let pids = pids_do_hyprland().unwrap_or_default();
    let eu = std::process::id();
    let mut telas: Vec<Janela> =
        s.e.monitores.iter().map(|m| Janela::de_tela(&m.nome, format!("Tela {}", m.nome), m.largura, m.altura)).collect();
    telas.sort_by(|a, b| a.id.cmp(&b.id));
    let janelas = s.e.topos
        .iter()
        .map(|t| Janela {
            id: t.id.clone(),
            titulo: t.titulo.clone(),
            app: super::nomes::do_app_id(&t.app),
            pid: t.endereco.and_then(|e| pids.get(&e).copied()).unwrap_or(0),
        })
        .filter(|j| j.pid != eu);
    Ok(telas.into_iter().chain(janelas).collect())
}

/// O executável de um processo.
pub fn programa(pid: u32) -> Option<std::path::PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/exe")).ok().filter(|p| p.exists())
}

/// Os programas de um processo e o número dele na Steam. No Proton o executável é o
/// do Wine, e no gamescope o próprio gamescope: o do jogo está na linha de comando.
pub fn processo_do_jogo(pid: u32) -> (Vec<String>, Option<String>) {
    let ler = |n: &str| std::fs::read(format!("/proc/{pid}/{n}")).unwrap_or_default();
    let partes = |b: &[u8]| b.split(|b| *b == 0).map(|p| String::from_utf8_lossy(p).into_owned()).collect::<Vec<_>>();
    let mut caminhos: Vec<String> = programa(pid).map(|p| p.display().to_string()).into_iter().collect();
    caminhos.extend(partes(&ler("cmdline")).into_iter().filter(|p| p.to_lowercase().ends_with(".exe")));
    // Só esta variável interessa; as outras podem ter senhas.
    let steam = ler("environ").split(|b| *b == 0).find_map(|v| v.strip_prefix(b"SteamAppId=").map(|n| String::from_utf8_lossy(n).into_owned()));
    let steam = steam.filter(|n| n != "0" && !n.is_empty()).or_else(|| caminhos.iter().find_map(|c| super::nomes::numero_na_steam(std::path::Path::new(c))));
    (caminhos, steam)
}

/// Distribuição, kernel e ambiente, para o registro.
pub fn sistema() -> String {
    let ler = |p: &str| std::fs::read_to_string(p).unwrap_or_default();
    let distro = ler("/etc/os-release").lines().find_map(|l| l.strip_prefix("PRETTY_NAME=").map(|v| v.trim_matches('"').to_string()));
    format!("{}, kernel {}, {}", distro.unwrap_or_default(), ler("/proc/sys/kernel/osrelease").trim(), std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default())
}

/// Memória comum dividida com o compositor.
pub struct Memoria {
    fd: std::os::fd::OwnedFd,
    dados: *mut u8,
    tam: usize,
}

impl AsFd for Memoria {
    fn as_fd(&self) -> std::os::fd::BorrowedFd<'_> {
        self.fd.as_fd()
    }
}

impl Memoria {
    pub fn nova(tam: usize) -> Result<Self> {
        unsafe {
            let fd = libc::memfd_create(c"cyberstand".as_ptr(), libc::MFD_CLOEXEC);
            if fd < 0 {
                bail!(std::io::Error::last_os_error());
            }
            let fd = std::os::fd::OwnedFd::from_raw_fd(fd);
            if libc::ftruncate(fd.as_raw_fd(), tam as _) != 0 {
                bail!(std::io::Error::last_os_error());
            }
            let dados = libc::mmap(std::ptr::null_mut(), tam, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, fd.as_raw_fd(), 0);
            if dados == libc::MAP_FAILED {
                bail!(std::io::Error::last_os_error());
            }
            Ok(Self { fd, dados: dados as *mut u8, tam })
        }
    }

    fn ler(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.dados, self.tam) }
    }

    pub fn escrever(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.dados, self.tam) }
    }
}

impl Drop for Memoria {
    fn drop(&mut self) {
        unsafe { libc::munmap(self.dados as *mut _, self.tam) };
    }
}

/// Fotografa cada item da lista, um por vez. `cada` devolve falso para parar.
pub fn miniaturas(lista: &[Janela], largura_max: usize, mut cada: impl FnMut(&Janela, Option<Miniatura>) -> bool) -> Result<()> {
    let mut s = Sessao::abrir()?;
    for j in lista {
        let m = miniatura(&mut s, &j.id, largura_max).map_err(|e| crate::anotar!("miniatura de {}: {e:#}", j.app)).ok();
        if !cada(j, m) {
            break;
        }
    }
    Ok(())
}

fn miniatura(s: &mut Sessao, id: &str, largura_max: usize) -> Result<Miniatura> {
    use wl_shm::Format::*;
    let qh = s.fila.handle();
    (s.e.lendo, s.e.restricoes, s.e.encerrada, s.e.situacao) = (Default::default(), None, false, Situacao::Aguardando);
    let origem = s.origem(id)?;
    let gerente = s.global::<GerenteCaptura>(1)?;
    let sessao = gerente.create_session(&origem, Options::empty(), &qh, ());
    let shm = s.global::<WlShm>(1)?;
    let mut tirar = || -> Result<Miniatura> {
        s.esperar(Instant::now() + Duration::from_millis(500), |e| e.restricoes.is_some() || e.encerrada)?;
        let r = s.e.restricoes.take().ok_or_else(|| anyhow!("sem resposta do compositor"))?;
        let (l, a) = (r.largura as usize, r.altura as usize);
        if l == 0 || a == 0 {
            bail!("janela sem tamanho");
        }
        let formato = [Xrgb8888, Argb8888, Xbgr8888, Abgr8888, Xrgb2101010, Argb2101010, Xbgr2101010, Abgr2101010]
            .into_iter()
            .find(|f| r.comuns.contains(f))
            .ok_or_else(|| anyhow!("formatos desconhecidos: {:?}", r.comuns))?;
        let mem = Memoria::nova(l * a * 4)?;
        let pool = shm.create_pool(mem.fd.as_fd(), (l * a * 4) as i32, &qh, ());
        let buffer = pool.create_buffer(0, l as i32, a as i32, (l * 4) as i32, formato, &qh, ());
        pool.destroy();
        let f = sessao.create_frame(&qh, ());
        f.attach_buffer(&buffer);
        f.damage_buffer(0, 0, l as i32, a as i32);
        f.capture();
        let r = s.esperar(Instant::now() + Duration::from_millis(500), |e| e.situacao != Situacao::Aguardando || e.encerrada);
        f.destroy();
        buffer.destroy();
        r?;
        if s.e.situacao != Situacao::Pronto {
            bail!("a janela não entregou imagem");
        }
        let d = mem.ler();
        Ok(Miniatura::reduzir(l, a, largura_max, |x, y| {
            let i = (y * l + x) * 4;
            let p = u32::from_le_bytes([d[i], d[i + 1], d[i + 2], d[i + 3]]);
            let (alto, meio, baixo) = match formato {
                Xrgb8888 | Argb8888 | Xbgr8888 | Abgr8888 => (p >> 16, p >> 8, p),
                _ => (p >> 22, p >> 12, p >> 2),
            };
            match formato {
                Xrgb8888 | Argb8888 | Xrgb2101010 | Argb2101010 => [alto as u8, meio as u8, baixo as u8],
                _ => [baixo as u8, meio as u8, alto as u8],
            }
        }))
    };
    let r = tirar();
    sessao.destroy();
    origem.destroy();
    gerente.destroy();
    r
}

fn abrir_gpu(dev: u64) -> Result<gbm::Device<File>> {
    let (maior, menor) = (libc::major(dev), libc::minor(dev));
    let pasta = format!("/sys/dev/char/{maior}:{menor}/device/drm");
    let nome = std::fs::read_dir(&pasta)
        .with_context(|| format!("lendo {pasta}"))?
        .flatten()
        .map(|d| d.file_name().to_string_lossy().into_owned())
        .find(|n| n.starts_with("renderD"))
        .ok_or_else(|| anyhow!("GPU sem nó de render"))?;
    let f = File::options().read(true).write(true).open(format!("/dev/dri/{nome}"))?;
    debug_assert!(f.metadata()?.rdev() != 0);
    Ok(gbm::Device::new(f)?)
}

struct Vaga {
    wl: WlBuffer,
    memoria: gst::Memory,
    stride: i32,
    offset: usize,
    _bo: gbm::BufferObject<()>,
}

impl Vaga {
    /// Livre quando só nós seguramos a memória (nem encoder, nem fila).
    fn livre(&self) -> bool {
        let p = self.memoria.as_ptr() as *const gst::ffi::GstMiniObject;
        let refs = unsafe { &*(std::ptr::addr_of!((*p).refcount) as *const std::sync::atomic::AtomicI32) };
        refs.load(Ordering::Acquire) == 1
    }

    fn quadro(&self, l: u32, a: u32) -> gst::Buffer {
        let mut b = gst::Buffer::new();
        let r = b.get_mut().unwrap();
        r.append_memory(self.memoria.clone());
        unsafe {
            let (off, stride) = ([self.offset, 0, 0, 0], [self.stride, 0, 0, 0]);
            gst_video::ffi::gst_buffer_add_video_meta_full(
                r.as_mut_ptr(),
                gst_video::ffi::GST_VIDEO_FRAME_FLAG_NONE,
                gst_video::ffi::GST_VIDEO_FORMAT_DMA_DRM,
                l,
                a,
                1,
                &off,
                &stride,
            );
        }
        b
    }
}

struct Piscina {
    vagas: Vec<Vaga>,
    caps: gst::Caps,
    largura: u32,
    altura: u32,
}

impl Piscina {
    fn criar(s: &Sessao, dmabuf: &ZwpLinuxDmabufV1, r: &Restricoes, fps: u32) -> Result<Self> {
        const XR24: u32 = u32::from_le_bytes(*b"XR24");
        const AR24: u32 = u32::from_le_bytes(*b"AR24");
        let (cod, mods) = [XR24, AR24]
            .iter()
            .find_map(|c| r.formatos.iter().find(|(f, _)| f == c))
            .ok_or_else(|| anyhow!("o compositor não oferece formato de 8 bits para esta janela"))?;
        let formato = gbm::Format::try_from(*cod)?;
        let gpu = abrir_gpu(r.dispositivo)?;
        let mods: Vec<gbm::Modifier> = mods
            .iter()
            .map(|m| gbm::Modifier::from(*m))
            .filter(|m| gpu.format_modifier_plane_count(formato, *m) == Some(1))
            .collect();
        if mods.is_empty() {
            bail!("nenhum layout de memória compatível com a GPU");
        }
        let alocador = gst_allocators::DmaBufAllocator::new();
        let qh = s.fila.handle();
        let mut vagas = vec![];
        let mut modificador = 0u64;
        for _ in 0..BUFFERS {
            let bo = gpu.create_buffer_object_with_modifiers2::<()>(
                r.largura,
                r.altura,
                formato,
                mods.iter().copied(),
                gbm::BufferObjectFlags::RENDERING,
            )?;
            modificador = bo.modifier().into();
            let (stride, offset) = (bo.stride_for_plane(0), bo.offset(0));
            let fd = bo.fd_for_plane(0)?;
            let par = dmabuf.create_params(&qh, ());
            par.add(fd.as_fd(), 0, offset, stride, (modificador >> 32) as u32, modificador as u32);
            let wl = par.create_immed(r.largura as i32, r.altura as i32, *cod, Flags::empty(), &qh, ());
            par.destroy();
            let tam = unsafe { libc::lseek(fd.as_raw_fd(), 0, libc::SEEK_END) };
            let tam = if tam > 0 { tam as usize } else { (stride * r.altura) as usize };
            let memoria = unsafe { alocador.alloc_dmabuf(fd.into_raw_fd(), tam)? };
            vagas.push(Vaga { wl, memoria, stride: stride as i32, offset: offset as usize, _bo: bo });
        }
        let nome = String::from_utf8_lossy(&cod.to_le_bytes()).into_owned();
        let drm = if modificador == 0 { nome } else { format!("{nome}:0x{modificador:016x}") };
        let caps = gst::Caps::builder("video/x-raw")
            .features(["memory:DMABuf"])
            .field("format", "DMA_DRM")
            .field("drm-format", drm)
            .field("width", r.largura as i32)
            .field("height", r.altura as i32)
            .field("framerate", gst::Fraction::new(fps as i32, 1))
            .build();
        Ok(Self { vagas, caps, largura: r.largura, altura: r.altura })
    }
}

impl Drop for Piscina {
    fn drop(&mut self) {
        for v in &self.vagas {
            v.wl.destroy();
        }
    }
}

/// Encoders H.264 em ordem de preferência.
/// Encoder para imagens NV12 que já estão na memória comum.
pub fn codificar_da_memoria(q: Qualidade) -> Result<String> {
    encoder(q, false)
}

/// `gl` diz se os quadros chegam em texturas OpenGL.
fn encoder(q: Qualidade, gl: bool) -> Result<String> {
    let baixar = if gl { "video/x-raw(memory:GLMemory) ! gldownload ! " } else { "" };
    let tem = |n: &str| gst::ElementFactory::find(n).is_some();
    let k = q.kbps;
    Ok(if let Some(nvidia) = super::nvidia() {
        // VBV de ~2,5 quadros: evita rajadas que estouram a fila do roteador.
        let vbv = k * 5 / 2 / q.fps;
        let e = elemento(
            nvidia,
            &[
                ("name", "enc".into()),
                ("preset", "p4".into()),
                ("tune", "ultra-low-latency".into()),
                ("zerolatency", "true".into()),
                // Os dois encoders dão nomes diferentes às mesmas opções.
                ("rc-mode", "cbr".into()),
                ("rate-control", "cbr".into()),
                ("zero-reorder-delay", "true".into()),
                ("b-frames", "0".into()),
                ("bitrate", k.to_string()),
                ("vbv-buffer-size", vbv.to_string()),
                ("gop-size", "-1".into()),
                ("bframes", "0".into()),
                ("spatial-aq", "true".into()),
                ("repeat-sequence-header", "true".into()),
            ],
        )?;
        if gl { format!("video/x-raw(memory:GLMemory),format=NV12 ! {e}") } else { e }
    } else if tem("vah264enc") {
        format!(
            "{baixar}vapostproc ! \
             vah264enc name=enc rate-control=cbr bitrate={k} key-int-max=1024 b-frames=0 ref-frames=1 target-usage=6"
        )
    } else if tem("x264enc") {
        format!(
            "{baixar}x264enc name=enc tune=zerolatency speed-preset=veryfast bitrate={k} key-int-max=1024"
        )
    } else {
        bail!("nenhum encoder H.264 do GStreamer instalado");
    })
}

/// Bin que produz H.264 da janela. `parar` encerra a thread de captura.
pub fn montar_video(j: &Janela, q: Qualidade, mesa: &Arc<Mesa>, parar: Arc<AtomicBool>, ao_fechar: impl FnOnce(String) + Send + 'static) -> Result<gst::Bin> {
    let bin = gst::parse::bin_from_description(
        &format!(
            "appsrc name=fonte is-live=true format=time do-timestamp=true max-buffers=2 leaky-type=downstream ! \
             glupload ! glcolorconvert ! video/x-raw(memory:GLMemory),format=RGBA ! glcolorscale ! \
             capsfilter name=tamanho ! {CAMERA_POR_CIMA} ! glcolorconvert ! {}",
            encoder(q, true)?
        ),
        true,
    )?;
    let fonte = bin.by_name("fonte").unwrap().downcast::<gst_app::AppSrc>().unwrap();
    let tamanho = bin.by_name("tamanho").unwrap();
    desenhar_camera(&bin, mesa);
    let (id, mesa) = (j.id.clone(), mesa.clone());
    std::thread::Builder::new().name("captura".into()).spawn(move || {
        let motivo = match capturar(&id, q, &fonte, &tamanho, &mesa, &parar) {
            Ok(()) if id.starts_with(TELA) => "o monitor foi desligado".to_string(),
            Ok(()) => "a janela foi fechada".to_string(),
            Err(e) => format!("captura interrompida: {e:#}"),
        };
        if !parar.load(Ordering::Relaxed) {
            ao_fechar(motivo);
        }
    })?;
    Ok(bin)
}

/// A câmera do canto liga e desliga com a captura correndo.
pub const CANTO_NA_HORA: bool = true;

/// Desenha a câmera sobre a imagem, ainda na GPU. Sem câmera, os quadros passam
/// intactos.
const CAMERA_POR_CIMA: &str = "overlaycomposition name=camera ! gloverlaycompositor ! video/x-raw(memory:GLMemory),format=RGBA";

fn desenhar_camera(bin: &gst::Bin, mesa: &Arc<Mesa>) {
    let mesa = mesa.clone();
    bin.by_name("camera").unwrap().connect("draw", false, move |v| {
        let camada = || {
            let caps = v[1].get::<gst::Sample>().ok()?.caps_owned()?;
            let s = caps.structure(0)?;
            mesa.canto.camada(s.get::<i32>("width").ok()? as u32, s.get::<i32>("height").ok()? as u32)
        };
        Some(camada().to_value())
    });
}

fn capturar(id: &str, q: Qualidade, fonte: &gst_app::AppSrc, tamanho: &gst::Element, mesa: &Mesa, parar: &AtomicBool) -> Result<()> {
    let mut s = Sessao::abrir()?;
    let qh = s.fila.handle();
    let origem = s.origem(id)?;
    let dmabuf = s.global::<ZwpLinuxDmabufV1>(3)?;
    let gerente = s.global::<GerenteCaptura>(1)?;
    let mut cursor = super::CURSOR.load(Ordering::Relaxed);
    let abrir = |cursor: bool| gerente.create_session(&origem, if cursor { Options::PaintCursors } else { Options::empty() }, &qh, ());
    let mut sessao = abrir(cursor);
    if !s.esperar(Instant::now() + Duration::from_secs(3), |e| e.restricoes.is_some() || e.encerrada)? {
        bail!("o compositor não respondeu ao pedido de captura");
    }

    let intervalo = Duration::from_secs(1) / q.fps;
    let mut piscina: Option<Piscina> = None;
    let mut proximo = Instant::now();
    let mut ultimo: Option<(usize, Instant)> = None;

    while !parar.load(Ordering::Relaxed) && !s.e.encerrada {
        // O cursor é escolhido ao criar a sessão: mudar exige outra.
        if super::CURSOR.load(Ordering::Relaxed) != cursor {
            cursor = !cursor;
            sessao.destroy();
            s.e.restricoes = None;
            sessao = abrir(cursor);
            if !s.esperar(Instant::now() + Duration::from_secs(3), |e| e.restricoes.is_some() || e.encerrada)? {
                bail!("o compositor não respondeu ao pedido de captura");
            }
        }
        // Primeira volta ou janela redimensionada.
        if let Some(r) = s.e.restricoes.take() {
            if r.largura == 0 || r.altura == 0 {
                s.esperar(Instant::now() + REPETIR_APOS, |e| e.restricoes.is_some())?;
                continue;
            }
            let p = Piscina::criar(&s, &dmabuf, &r, q.fps)?;
            let (l, a) = tamanho_de_saida(r.largura, r.altura, q.altura_max);
            tamanho.set_property(
                "caps",
                gst::Caps::builder("video/x-raw")
                    .features(["memory:GLMemory"])
                    .field("width", l as i32)
                    .field("height", a as i32)
                    .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
                    .build(),
            );
            fonte.set_caps(Some(&p.caps));
            piscina = Some(p);
            ultimo = None;
        }
        let Some(p) = &piscina else { continue };

        s.esperar(proximo, |e| e.encerrada)?;
        let retido = ultimo.map(|(i, _)| i);
        let Some(i) = (0..BUFFERS).find(|i| Some(*i) != retido && p.vagas[*i].livre()) else {
            // Encoder atrasado: perder o quadro é melhor que acumular latência.
            proximo = Instant::now() + Duration::from_millis(2);
            continue;
        };

        let f = sessao.create_frame(&qh, ());
        f.attach_buffer(&p.vagas[i].wl);
        f.damage_buffer(0, 0, p.largura as i32, p.altura as i32);
        f.capture();
        s.e.situacao = Situacao::Aguardando;
        loop {
            // Com a câmera no canto, ela não pode andar aos trancos.
            let espera = if mesa.canto.ligado() { REPETIR_APOS / 3 } else { REPETIR_APOS };
            let chegou = s.esperar(Instant::now() + espera, |e| e.situacao != Situacao::Aguardando || e.encerrada)?;
            if chegou || parar.load(Ordering::Relaxed) {
                break;
            }
            if let Some((u, _)) = ultimo {
                let _ = fonte.push_buffer(p.vagas[u].quadro(p.largura, p.altura));
            }
        }
        f.destroy();
        let agora = Instant::now();
        match s.e.situacao {
            Situacao::Pronto => {
                if fonte.push_buffer(p.vagas[i].quadro(p.largura, p.altura)).is_err() {
                    break;
                }
                ultimo = Some((i, agora));
                proximo += intervalo;
                if proximo < agora {
                    proximo = agora;
                }
            }
            Situacao::Falhou => {
                // Em geral é um redimensionamento; as novas restrições já vêm.
                s.esperar(agora + Duration::from_millis(50), |e| e.restricoes.is_some())?;
            }
            _ => {}
        }
        s.e.situacao = Situacao::Ocioso;
    }
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    /// O trecho de verdade, na GPU: sem câmera a imagem passa intacta; com ela, o
    /// verde aparece só no canto escolhido.
    #[test]
    fn janela_nossa_se_acha_pelo_titulo_e_pelo_processo() {
        let c = |pid: u32, t: &str, e: &str| serde_json::json!({"pid": pid, "title": t, "address": e});
        let v = [c(7, "cyberspace.", "0xa1"), c(9, "Bia: Jogo - cyberspace.", "0xb2"), c(9, "cyberspace.", "0xc3")];
        assert_eq!(achar_janela(&v, 9, "cyberspace."), Some(0xc3));
        assert_eq!(achar_janela(&v, 9, "Bia: Jogo - cyberspace."), Some(0xb2));
        assert_eq!(achar_janela(&v, 7, "Bia: Jogo - cyberspace."), None);
    }

    #[test]
    fn janela_so_tem_lugar_quando_esta_a_vista() {
        use serde_json::json;
        let janela = |area: i32, resto: serde_json::Value| {
            let mut v = json!({"address": "0x1f", "monitor": 1, "workspace": {"id": area}, "at": [2100, 50], "size": [800, 600], "hidden": false});
            v.as_object_mut().unwrap().extend(resto.as_object().unwrap().clone());
            vec![json!({"address": "0x2"}), v]
        };
        let telas = [json!({"id": 0, "name": "HDMI-A-2"}), json!({"id": 1, "name": "DP-2", "x": 2048, "y": 0, "activeWorkspace": {"id": 3}, "specialWorkspace": {"id": -99}})];
        let la = Some(("DP-2".to_string(), [52.0, 50.0, 800.0, 600.0]));
        assert_eq!(no_monitor(0x1f, &janela(3, json!({})), &telas), la);
        assert_eq!(no_monitor(0x1f, &janela(-99, json!({})), &telas), la);
        assert_eq!(no_monitor(0x1f, &janela(4, json!({"pinned": true})), &telas), la);
        assert_eq!(no_monitor(0x1f, &janela(4, json!({})), &telas), None);
        assert_eq!(no_monitor(0x1f, &janela(3, json!({"hidden": true})), &telas), None);
        assert_eq!(no_monitor(0x3, &janela(3, json!({})), &telas), None);
    }

    #[test]
    fn camera_aparece_no_canto_na_gpu() {
        gst::init().unwrap();
        let mesa = Arc::new(Mesa::default());
        crate::canto::testes::verde(&mesa.canto, 640, 360);
        let p = gst::parse::launch(
            &format!("gltestsrc is-live=true pattern=red ! video/x-raw(memory:GLMemory),format=RGBA,width=640,height=360,framerate=30/1 ! {CAMERA_POR_CIMA} ! \
             gldownload ! appsink name=saida sync=false"),
        )
        .unwrap()
        .downcast::<gst::Pipeline>()
        .unwrap();
        desenhar_camera(p.upcast_ref(), &mesa);
        let saida = p.by_name("saida").unwrap().downcast::<gst_app::AppSink>().unwrap();
        p.set_state(gst::State::Playing).unwrap();
        let ponto = |x: usize, y: usize| {
            let s = (0..4).map(|_| saida.try_pull_sample(gst::ClockTime::from_seconds(10)).expect("sem imagem; há OpenGL aqui?")).last().unwrap();
            let m = s.buffer().unwrap().map_readable().unwrap();
            let i = (y * 640 + x) * 4;
            [m[i], m[i + 1], m[i + 2]]
        };
        let verde = |c: [u8; 3]| c[1] > 200 && c[0] < 60 && c[2] < 60;
        let vermelho = |c: [u8; 3]| c[0] > 200 && c[1] < 60;
        // Embaixo à direita, onde ela começa.
        assert!(verde(ponto(570, 310)), "{:?}", [(570, 310), (60, 40), (320, 180), (514, 300)].map(|(x, y)| ponto(x, y)));
        assert!(vermelho(ponto(570, 40)) && vermelho(ponto(60, 310)) && vermelho(ponto(638, 358)));
        mesa.canto.mudar_lugar(crate::canto::Lugar { lado: crate::canto::Lado::CimaEsquerda, ..Default::default() });
        assert!(verde(ponto(60, 40)) && vermelho(ponto(570, 310)));
        mesa.canto.desligar();
        assert!(vermelho(ponto(60, 40)));
        p.set_state(gst::State::Null).unwrap();
    }
}
