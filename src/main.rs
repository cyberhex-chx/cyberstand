#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod config;
mod espectador;
mod plataforma;
mod sala;
mod sinal;
mod ui;

use anyhow::{anyhow, Result};
use config::Config;
use plataforma::Qualidade;
use sala::{Evento, Sala};

/// Serve a página do espectador só para este computador, para conferir a
/// própria transmissão antes de publicar a página.
fn servir_pagina() -> Result<u16> {
    let s = tiny_http::Server::http("127.0.0.1:47800")
        .or_else(|_| tiny_http::Server::http("127.0.0.1:0"))
        .map_err(|e| anyhow!("página local: {e}"))?;
    let porta = s.server_addr().to_ip().map(|a| a.port()).unwrap_or(0);
    std::thread::spawn(move || {
        for r in s.incoming_requests() {
            let h = tiny_http::Header::from_bytes("Content-Type", "text/html; charset=utf-8").unwrap();
            let _ = r.respond(tiny_http::Response::from_string(include_str!("../web/index.html")).with_header(h));
        }
    });
    Ok(porta)
}

/// No pacote do Windows, os plugins do GStreamer ficam ao lado do programa.
#[cfg(windows)]
fn usar_plugins_do_pacote() {
    let Some(p) = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("plugins"))) else { return };
    if p.is_dir() {
        let registro = dirs::cache_dir().unwrap_or_default().join("cyberstand");
        let _ = std::fs::create_dir_all(&registro);
        // Seguro: nenhuma outra thread existe ainda.
        unsafe {
            std::env::set_var("GST_PLUGIN_SYSTEM_PATH_1_0", &p);
            std::env::set_var("GST_PLUGIN_PATH_1_0", "");
            std::env::set_var("GST_REGISTRY_1_0", registro.join("plugins.bin"));
            std::env::set_var("GST_REGISTRY_FORK", "no");
        }
    }
}

fn main() -> Result<()> {
    let r = executar();
    #[cfg(windows)]
    if let (Err(e), None) = (&r, std::env::args().nth(1)) {
        plataforma::mostrar_erro(&format!("Não foi possível abrir: {e:#}"));
    }
    r
}

fn executar() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(target_os = "linux")]
    if std::env::var_os("GST_GL_PLATFORM").is_none() {
        // DMABuf só é importado por EGL, e não precisamos de janela para isso.
        // Seguro: nenhuma outra thread existe ainda.
        unsafe {
            std::env::set_var("GST_GL_PLATFORM", "egl");
            std::env::set_var("GST_GL_WINDOW", "surfaceless");
        }
    }
    #[cfg(windows)]
    usar_plugins_do_pacote();
    gst::init()?;

    match args.first().map(String::as_str) {
        Some("--listar") => {
            for j in plataforma::listar()? {
                println!("{}\tpid {}\t{}\t{}", j.id, j.pid, j.app, j.titulo);
            }
            Ok(())
        }
        // Sem interface: transmite a janela cujo app, título ou id contém o texto.
        Some("--transmitir") => {
            let alvo = args.get(1).ok_or_else(|| anyhow!("uso: --transmitir <app ou título>"))?.to_lowercase();
            let cfg = Config::carregar()?;
            let porta = servir_pagina()?;
            // O teste não captura nada, então roda até sem sessão gráfica.
            let opcoes = if alvo == plataforma::TESTE { vec![plataforma::Janela::de_teste()] } else { plataforma::listar()? };
            let j = opcoes
                .into_iter()
                .find(|j| j.id.to_lowercase() == alvo || j.app.to_lowercase().contains(&alvo) || j.titulo.to_lowercase().contains(&alvo))
                .ok_or_else(|| anyhow!("nenhuma janela com \"{alvo}\""))?;
            println!("{}", cfg.link(porta));
            let q = Qualidade { altura_max: cfg.altura_max, fps: cfg.fps, kbps: cfg.kbps };
            let sala = Sala::abrir(cfg)?;
            sala.tx.send(Evento::Transmitir(j, q))?;
            loop {
                std::thread::sleep(std::time::Duration::from_secs(1));
                let p = sala.painel.lock().unwrap().clone();
                println!("{:.0} fps, {} kbps, sinal {}, áudio {}, {:?}", p.fps, p.kbps, p.sinal_ok, p.com_audio, p.pessoas);
                if let Some(a) = p.aviso {
                    return Err(anyhow!(a));
                }
            }
        }
        Some(a) => Err(anyhow!("opção desconhecida: {a} (use --listar ou --transmitir)")),
        None => ui::abrir(Config::carregar()?, servir_pagina()?),
    }
}
