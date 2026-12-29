//! O som de uma aba só. O sistema enxerga o navegador inteiro como um programa;
//! quem sabe separar as abas é ele mesmo. Abrimos nele uma janelinha nossa
//! (`aba.html`), onde a pessoa escolhe a aba, e o som chega por uma porta que só
//! existe neste computador, com um código que só essa janelinha conhece.

use crate::plataforma::{Janela, OPUS, SOM};
use anyhow::{anyhow, Result};
use gst::prelude::*;
use std::{
    io::Read,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

/// Se janelas de navegador vão só com o som da aba escolhida.
pub static LIGADO: AtomicBool = AtomicBool::new(false);

/// Tempo sem notícias da janelinha até considerar que ela fechou.
const SUMIU: Duration = Duration::from_secs(4);

#[derive(Default)]
struct Estado {
    porta: u16,
    codigo: String,
    /// Janela transmitida. Trocar só a qualidade não obriga a escolher de novo.
    janela: String,
    destino: Option<gst_app::AppSrc>,
    /// Desde quando não há transmissão querendo o som.
    vago: Option<Instant>,
    visto: Option<Instant>,
    aberta: Option<Instant>,
    enviando: bool,
}

static ESTADO: Mutex<Option<Estado>> = Mutex::new(None);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Situacao {
    /// A transmissão atual não usa isto.
    Desligada,
    /// A janelinha não abriu ou foi fechada.
    SemJanela,
    Esperando,
    Enviando,
}

/// `Some(true)` num navegador que separa as abas; `Some(false)` nos que não.
pub fn navegador(j: &Janela) -> Option<bool> {
    if j.tela().is_some() || j.e_camera() {
        return None;
    }
    let app = j.app.to_lowercase();
    let e = |lista: &[&str]| app.split(|c: char| !c.is_alphanumeric()).any(|p| lista.contains(&p));
    if e(&["firefox", "zen", "librewolf", "waterfox", "floorp"]) {
        return Some(false);
    }
    e(&["chrome", "chromium", "edge", "msedge", "brave", "vivaldi", "opera", "thorium", "helium"]).then_some(true)
}

pub fn vale_para(j: &Janela) -> bool {
    LIGADO.load(Ordering::Relaxed) && navegador(j) == Some(true)
}

pub fn situacao() -> Situacao {
    match &*ESTADO.lock().unwrap() {
        Some(e) if e.destino.is_some() => {
            // O navegador pode demorar um pouco para abrir.
            let viva = e.visto.is_some_and(|v| v.elapsed() < SUMIU) || (e.visto.is_none() && e.aberta.is_some_and(|a| a.elapsed() < SUMIU * 3));
            match (viva, e.enviando) {
                (false, _) => Situacao::SemJanela,
                (true, false) => Situacao::Esperando,
                (true, true) => Situacao::Enviando,
            }
        }
        _ => Situacao::Desligada,
    }
}

fn responder(mut r: tiny_http::Request) {
    let html = || tiny_http::Header::from_bytes("Content-Type", "text/html; charset=utf-8").unwrap();
    let url = r.url().trim_start_matches('/').to_string();
    let (codigo, rota) = url.split_once('/').unwrap_or((&url, ""));
    let certo = ESTADO.lock().unwrap().as_ref().is_some_and(|e| !codigo.is_empty() && e.codigo == codigo);
    // O cabeçalho próprio impede que outra página da internet fale conosco.
    let nosso = r.headers().iter().any(|h| h.field.equiv("X-Cyberstand") && h.value.as_str() == codigo);
    let status = match (certo, r.method(), rota) {
        (true, tiny_http::Method::Get, "") => {
            let _ = r.respond(tiny_http::Response::from_string(include_str!("aba.html")).with_header(html()));
            return;
        }
        (true, tiny_http::Method::Post, _) if nosso => {
            let mut som = vec![];
            if rota == "som" {
                let _ = r.as_reader().take(4 << 20).read_to_end(&mut som);
            }
            let mut e = ESTADO.lock().unwrap();
            match e.as_mut().filter(|e| e.codigo == codigo && !e.vago.is_some_and(|v| v.elapsed() > Duration::from_secs(5))) {
                None => 410,
                Some(e) => {
                    e.visto = (rota != "fechou").then(Instant::now).or(Some(Instant::now() - SUMIU));
                    e.enviando = matches!(rota, "som" | "enviando");
                    if let Some(d) = e.destino.as_ref().filter(|_| !som.is_empty() && som.len() % 8 == 0) {
                        let _ = d.push_buffer(gst::Buffer::from_slice(som));
                    }
                    204
                }
            }
        }
        // Uma janelinha de antes, que ficou aberta.
        (false, tiny_http::Method::Post, _) => 410,
        _ => 404,
    };
    let _ = r.respond(tiny_http::Response::empty(status));
}

fn servir() -> Result<u16> {
    let s = tiny_http::Server::http("127.0.0.1:0").map_err(|e| anyhow!("som da aba: {e}"))?;
    let porta = s.server_addr().to_ip().map(|a| a.port()).unwrap_or(0);
    std::thread::Builder::new().name("aba".into()).spawn(move || s.incoming_requests().for_each(responder))?;
    Ok(porta)
}

fn endereco(e: &Estado) -> String {
    format!("http://127.0.0.1:{}/{}/", e.porta, e.codigo)
}

/// Abre a janelinha no mesmo navegador da janela transmitida.
fn abrir(pid: u32, url: &str) -> Result<()> {
    let programa = crate::plataforma::programa(pid).ok_or_else(|| anyhow!("não achei o programa do navegador"))?;
    let mut c = std::process::Command::new(programa);
    c.arg(format!("--app={url}")).arg("--window-size=460,420");
    #[cfg(target_os = "linux")]
    {
        // Quem usa outra pasta de perfil só tem as abas nela.
        let linha = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
        c.args(linha.split(|b| *b == 0).map(String::from_utf8_lossy).filter(|a| a.starts_with("--user-data-dir=")).map(|a| a.into_owned()));
        // As bibliotecas do nosso pacote não são as dele.
        for v in ["LD_LIBRARY_PATH", "LD_PRELOAD", "GST_PLUGIN_PATH_1_0", "GST_PLUGIN_SYSTEM_PATH_1_0"] {
            c.env_remove(v);
        }
    }
    let mut filho = c.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn()?;
    std::thread::spawn(move || filho.wait());
    Ok(())
}

/// Mostra a janelinha de novo, com outro código.
pub fn reabrir(j: &Janela) {
    let url = {
        let mut e = ESTADO.lock().unwrap();
        let Some(e) = e.as_mut() else { return };
        e.codigo = crate::config::novo_codigo_interno();
        (e.visto, e.aberta, e.enviando) = (None, Some(Instant::now()), false);
        endereco(e)
    };
    // O teste abre a página por conta própria.
    let r = if j.id == crate::plataforma::TESTE {
        println!("aba: {url}");
        Ok(())
    } else {
        abrir(j.pid, &url)
    };
    if let Err(e) = r {
        crate::anotar!("som da aba: {e:#}");
        ESTADO.lock().unwrap().as_mut().unwrap().aberta = None;
    }
}

pub fn montar_audio(j: &Janela, parar: Arc<AtomicBool>) -> Result<Option<gst::Bin>> {
    let bin = gst::parse::bin_from_description(&format!("{SOM} ! {OPUS}"), true)?;
    let fonte = bin.by_name("som").unwrap().downcast::<gst_app::AppSrc>().unwrap();
    let continua = {
        let mut g = ESTADO.lock().unwrap();
        if g.is_none() {
            *g = Some(Estado { porta: servir()?, ..Default::default() });
        }
        let e = g.as_mut().unwrap();
        let mesma = e.janela == j.id && e.visto.is_some_and(|v| v.elapsed() < SUMIU);
        (e.janela, e.destino, e.vago) = (j.id.clone(), Some(fonte.clone()), None);
        mesma
    };
    if !continua {
        reabrir(j);
    }
    std::thread::spawn(move || {
        while !parar.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(100));
        }
        if let Some(e) = ESTADO.lock().unwrap().as_mut().filter(|e| e.destino.as_ref() == Some(&fonte)) {
            (e.destino, e.vago) = (None, Some(Instant::now()));
        }
    });
    Ok(Some(bin))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn reconhece_navegadores() {
        let n = |app: &str| navegador(&Janela { app: app.into(), ..Default::default() });
        for a in ["Google Chrome", "Microsoft Edge", "vivaldi-stable", "brave-browser", "chromium", "Opera"] {
            assert_eq!(n(a), Some(true), "{a}");
        }
        for a in ["firefox", "org.mozilla.firefox", "zen", "Firefox"] {
            assert_eq!(n(a), Some(false), "{a}");
        }
        for a in ["Discord", "ELDEN RING", "Frozen Throne", "Operator", "Knowledge"] {
            assert_eq!(n(a), None, "{a}");
        }
        assert_eq!(navegador(&Janela::de_tela("1", "Chrome".into(), 10, 10)), None);
    }

    #[test]
    fn so_a_janelinha_certa_entrega_som() {
        gst::init().unwrap();
        let parar = Arc::new(AtomicBool::new(false));
        let bin = montar_audio(&Janela::de_teste(), parar.clone()).unwrap().unwrap();
        let p = gst::Pipeline::new();
        let saida = gst_app::AppSink::builder().sync(false).build();
        p.add_many([bin.upcast_ref::<gst::Element>(), saida.upcast_ref()]).unwrap();
        bin.link(&saida).unwrap();
        p.set_state(gst::State::Playing).unwrap();
        let (url, codigo) = {
            let e = ESTADO.lock().unwrap();
            let e = e.as_ref().unwrap();
            (endereco(e), e.codigo.clone())
        };
        let c: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
        assert!(c.get(&url).call().unwrap().body_mut().read_to_string().unwrap().contains("Escolher a aba"));
        assert_eq!(c.get(url.replace(&codigo, "errado")).call().unwrap().status(), 404);
        assert_eq!(situacao(), Situacao::Esperando);
        let som = vec![0u8; 960 * 8];
        assert_eq!(c.post(format!("{url}som")).send(&som[..]).unwrap().status(), 404, "sem o cabeçalho");
        assert_eq!(situacao(), Situacao::Esperando);
        for _ in 0..5 {
            assert_eq!(c.post(format!("{url}som")).header("X-Cyberstand", &codigo).send(&som[..]).unwrap().status(), 204);
        }
        assert_eq!(situacao(), Situacao::Enviando);
        assert!(saida.try_pull_sample(gst::ClockTime::from_seconds(3)).is_some());
        c.post(format!("{url}fechou")).header("X-Cyberstand", &codigo).send_empty().unwrap();
        assert_eq!(situacao(), Situacao::SemJanela);
        parar.store(true, Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(situacao(), Situacao::Desligada);
        let _ = p.set_state(gst::State::Null);
    }
}
