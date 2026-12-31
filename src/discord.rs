//! Atividade no Discord ("rich presence"), pelo canal local que o próprio
//! Discord abre neste computador. Só funciona com o Discord de desktop aberto.
//!
//! O botão publica o link da sala no perfil da pessoa, então tudo aqui só liga
//! quando ela pede.

use crate::sala::Painel;
use anyhow::{bail, Result};
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// Aplicativo da cyberhex. no portal do Discord. É público, não é uma senha.
const APLICATIVO: &str = "1587186228200079362";
const IMAGEM: &str = "https://cyberhex-chx.github.io/cyberstand/mago.png";

pub fn aplicativo() -> Option<String> {
    let id = std::env::var("CYBERSTAND_DISCORD").unwrap_or_else(|_| APLICATIVO.into());
    (!id.is_empty()).then_some(id)
}

/// O que a pessoa aceitou mostrar.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Escolha {
    pub mostrar: bool,
    /// Link com `{sala}` no lugar do código, se o botão de entrar está ligado.
    pub link: Option<String>,
}

/// O Discord exige de 2 a 128 caracteres.
fn texto(t: &str) -> String {
    let t: String = t.chars().take(128).collect();
    if t.chars().count() < 2 { format!("{t} ") } else { t }
}

fn atividade(p: &Painel, e: &Escolha, desde: u64) -> Value {
    let vendo: Vec<&str> = p.transmissoes.iter().filter(|t| t.vendo).map(|t| t.quem.as_str()).collect();
    let titulo = match (&p.no_ar, vendo.as_slice()) {
        (Some(j), _) => format!("Transmitindo {}", j.nome()),
        (None, [um]) => format!("Assistindo {um}"),
        (None, [_, ..]) => format!("Assistindo {} transmissões", vendo.len()),
        (None, []) if p.sala.is_none() => "Escolhendo uma sala".into(),
        (None, []) => "Com a sala aberta".into(),
    };
    let gente = p.pessoas.len() + 1;
    let mut a = json!({
        // 3 aparece como "Assistindo", 0 como "Jogando".
        "type": if p.no_ar.is_none() && !vendo.is_empty() { 3 } else { 0 },
        "details": texto(&titulo),
        "timestamps": {"start": desde},
        "assets": {"large_image": IMAGEM, "large_text": "cyberspace."},
    });
    let mut botoes = vec![];
    if let Some(sala) = &p.sala {
        a["state"] = json!(if gente == 1 { "Esperando os amigos".into() } else { format!("{gente} pessoas na sala") });
        // Quem pôs senha não quer visita de estranhos; e na sala de um amigo,
        // publicar o link é decisão dele.
        let link = e.link.as_ref().filter(|_| sala.minha && !sala.com_senha).map(|l| l.replace("{sala}", &sala.segredo));
        if let Some(l) = link.filter(|l| l.starts_with("https://") && l.len() <= 512) {
            botoes.push(json!({"label": "Entrar na sala", "url": l}));
        }
    }
    // Sem sala no endereço, a página oferece o app para o sistema de quem a abre.
    // O Discord aceita no máximo dois botões.
    botoes.push(json!({"label": "Baixar o cyberspace.", "url": crate::config::PAGINA}));
    a["buttons"] = json!(botoes);
    a
}

trait Canal: Read + Write + Send {}
impl<T: Read + Write + Send> Canal for T {}

#[cfg(unix)]
fn abrir() -> Option<Box<dyn Canal>> {
    let base = ["XDG_RUNTIME_DIR", "TMPDIR"].iter().find_map(std::env::var_os).unwrap_or_else(|| "/tmp".into());
    // Discord comum, Flatpak e Snap.
    for sub in ["", "app/com.discordapp.Discord", "app/dev.vencord.Vesktop", "snap.discord"] {
        for n in 0..10 {
            let p = std::path::Path::new(&base).join(sub).join(format!("discord-ipc-{n}"));
            if let Ok(s) = std::os::unix::net::UnixStream::connect(p) {
                let t = Some(Duration::from_secs(5));
                s.set_read_timeout(t).ok()?;
                s.set_write_timeout(t).ok()?;
                return Some(Box::new(s));
            }
        }
    }
    None
}

#[cfg(windows)]
fn abrir() -> Option<Box<dyn Canal>> {
    (0..10).find_map(|n| {
        let f = std::fs::OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\discord-ipc-{n}")).ok()?;
        Some(Box::new(f) as Box<dyn Canal>)
    })
}

fn escrever(c: &mut dyn Canal, op: u32, v: &Value) -> Result<()> {
    let t = v.to_string();
    let mut b = op.to_le_bytes().to_vec();
    b.extend((t.len() as u32).to_le_bytes());
    b.extend(t.as_bytes());
    // De uma vez só: no Windows cada escrita vira uma mensagem.
    c.write_all(&b)?;
    Ok(c.flush()?)
}

/// Lê a resposta, atendendo os "ping" no caminho.
fn ler(c: &mut dyn Canal) -> Result<Value> {
    loop {
        let mut cab = [0; 8];
        c.read_exact(&mut cab)?;
        let (op, n) = (u32::from_le_bytes(cab[..4].try_into()?), u32::from_le_bytes(cab[4..].try_into()?));
        if n > 1 << 20 {
            bail!("resposta grande demais");
        }
        let mut corpo = vec![0; n as usize];
        c.read_exact(&mut corpo)?;
        let v: Value = serde_json::from_slice(&corpo)?;
        match op {
            1 if v["evt"] == "ERROR" => bail!("{}", v["data"]["message"]),
            1 => return Ok(v),
            2 => bail!("o Discord fechou o canal: {}", v["message"]),
            3 => escrever(c, 4, &v)?,
            _ => {}
        }
    }
}

fn conectar(id: &str) -> Result<Option<Box<dyn Canal>>> {
    let Some(mut c) = abrir() else { return Ok(None) };
    escrever(&mut *c, 0, &json!({"v": 1, "client_id": id}))?;
    ler(&mut *c)?;
    Ok(Some(c))
}

fn mostrar(c: &mut dyn Canal, a: &Value) -> Result<()> {
    let nonce = format!("{:016x}", rand::random::<u64>());
    escrever(c, 1, &json!({"cmd": "SET_ACTIVITY", "nonce": nonce, "args": {"pid": std::process::id(), "activity": a}}))?;
    ler(c).map(|_| ())
}

/// Mantém a atividade em dia até o app fechar; o Discord a apaga sozinho
/// quando o canal cai.
pub fn iniciar(escolha: Arc<Mutex<Escolha>>, painel: Arc<Mutex<Painel>>) {
    let Some(id) = aplicativo() else { return };
    let desde = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    let _ = std::thread::Builder::new().name("discord".into()).spawn(move || {
        let mut canal: Option<Box<dyn Canal>> = None;
        let mut mostrada = Value::Null;
        let mut tentar = Instant::now();
        loop {
            std::thread::sleep(Duration::from_secs(4)); // O Discord aceita 5 mudanças a cada 20 s.
            let e = escolha.lock().unwrap().clone();
            if !e.mostrar {
                canal = None;
                continue;
            }
            if canal.is_none() && Instant::now() >= tentar {
                tentar = Instant::now() + Duration::from_secs(20);
                mostrada = Value::Null;
                canal = conectar(&id).unwrap_or_else(|e| {
                    crate::anotar!("discord: {e:#}");
                    None
                });
            }
            let Some(c) = &mut canal else { continue };
            let nova = atividade(&painel.lock().unwrap(), &e, desde);
            if nova != mostrada {
                if let Err(e) = mostrar(&mut **c, &nova) {
                    crate::anotar!("discord: {e:#}");
                    canal = None;
                } else {
                    mostrada = nova;
                }
            }
        }
    });
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::{
        plataforma::Janela,
        sala::{Onde, Pessoa, Transmissao},
    };

    fn minha() -> Option<Onde> {
        Some(Onde { segredo: "abc".into(), minha: true, ..Default::default() })
    }

    fn com_link() -> Escolha {
        Escolha { mostrar: true, link: Some("https://x/#{sala}".into()) }
    }

    #[test]
    fn descreve_o_que_esta_acontecendo() {
        let mut p = Painel { pessoas: vec![Pessoa::default(), Pessoa::default()], sala: minha(), ..Default::default() };
        let a = atividade(&p, &com_link(), 1);
        assert_eq!((&a["details"], &a["state"]), (&json!("Com a sala aberta"), &json!("3 pessoas na sala")));
        assert_eq!(a["buttons"][0]["url"], "https://x/#abc");
        p.transmissoes = vec![Transmissao { quem: "Bia".into(), vendo: true, ..Default::default() }];
        let a = atividade(&p, &com_link(), 1);
        assert_eq!((&a["details"], &a["type"]), (&json!("Assistindo Bia"), &json!(3)));
        p.no_ar = Some(Janela { app: "firefox".into(), titulo: "conversa particular".into(), ..Default::default() });
        let a = atividade(&p, &com_link(), 1);
        assert_eq!(a["details"], "Transmitindo firefox");
        assert!(!a.to_string().contains("particular"));
    }

    #[test]
    fn entrar_so_na_propria_sala_sem_senha_e_baixar_sempre() {
        let nomes = |p: &Painel, e: &Escolha| {
            let a = atividade(p, e, 1);
            let b = a["buttons"].as_array().unwrap().clone();
            assert_eq!(b.last().unwrap()["url"], crate::config::PAGINA);
            assert!(b.iter().all(|b| b["label"].as_str().unwrap().len() <= 32), "limite do Discord");
            (b.len(), a.to_string().contains("abc"))
        };
        let p = Painel { sala: minha(), ..Default::default() };
        assert_eq!(nomes(&p, &com_link()), (2, true));
        assert_eq!(nomes(&p, &Escolha { mostrar: true, link: None }), (1, false));
        assert_eq!(nomes(&p, &Escolha { mostrar: true, link: Some("http://localhost:1/#{sala}".into()) }), (1, false));
        for onde in [Onde { com_senha: true, ..minha().unwrap() }, Onde { minha: false, ..minha().unwrap() }] {
            assert_eq!(nomes(&Painel { sala: Some(onde), ..Default::default() }, &com_link()), (1, false));
        }
        assert_eq!(nomes(&Painel::default(), &com_link()), (1, false));
        let a = atividade(&Painel::default(), &com_link(), 1);
        assert!(a.get("state").is_none());
        assert_eq!(a["details"], "Escolhendo uma sala");
    }

    #[cfg(unix)]
    #[test]
    fn conversa_com_o_discord_e_responde_ping() {
        let (mut nos, mut ele) = std::os::unix::net::UnixStream::pair().unwrap();
        let t = std::thread::spawn(move || {
            escrever(&mut ele, 3, &json!({"n": 7})).unwrap();
            escrever(&mut ele, 1, &json!({"cmd": "SET_ACTIVITY"})).unwrap();
            let mut visto = vec![];
            for _ in 0..2 {
                let mut cab = [0; 8];
                ele.read_exact(&mut cab).unwrap();
                let mut c = vec![0; u32::from_le_bytes(cab[4..].try_into().unwrap()) as usize];
                ele.read_exact(&mut c).unwrap();
                visto.push((cab[0], serde_json::from_slice::<Value>(&c).unwrap()));
            }
            escrever(&mut ele, 1, &json!({"evt": "ERROR", "data": {"message": "ruim"}})).unwrap();
            visto
        });
        mostrar(&mut nos, &json!({"details": "oi"})).unwrap();
        let visto = t.join().unwrap();
        assert_eq!((visto[0].0, &visto[0].1["args"]["activity"]["details"]), (1, &json!("oi")));
        assert_eq!((visto[1].0, &visto[1].1["n"]), (4, &json!(7)));
        assert!(ler(&mut nos).unwrap_err().to_string().contains("ruim"));
    }
}
