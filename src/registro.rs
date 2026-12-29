//! Registro do que o app fez, para um amigo mandar quando algo dá errado.
//!
//! Fica só no computador até a pessoa compartilhar. Tudo passa por `limpar`,
//! que tira links de sala, endereços IP e a pasta da pessoa; nomes e títulos de
//! janelas nem chegam aqui.

use crate::config::Config;
use anyhow::{Context, Result};
use std::{
    fmt::Write as _,
    fs::File,
    io::Write as _,
    net::{IpAddr, Ipv6Addr},
    path::{Path, PathBuf},
    sync::Mutex,
};

/// Escreve no registro e no terminal.
#[macro_export]
macro_rules! anotar {
    ($($t:tt)*) => { $crate::registro::escrever(&format!($($t)*)) };
}

const TAMANHO_MAX: usize = 1 << 20;
const COMECO: usize = 100 << 10;

#[derive(Default)]
struct Diario {
    arquivo: Option<(PathBuf, File, usize)>,
    /// Textos que nunca podem sair, e o que vai no lugar.
    secretos: Vec<(String, &'static str)>,
    ultima: String,
    repetidas: usize,
}

static DIARIO: Mutex<Diario> = Mutex::new(Diario { arquivo: None, secretos: vec![], ultima: String::new(), repetidas: 0 });

/// Um erro no meio de uma escrita não pode calar o registro dali em diante.
fn diario() -> std::sync::MutexGuard<'static, Diario> {
    DIARIO.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn hora(formato: &str) -> String {
    gst::glib::DateTime::now_local().and_then(|d| d.format(formato)).map(|s| s.to_string()).unwrap_or_default()
}

fn pasta() -> PathBuf {
    dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("cyberstand").join("registro")
}

pub fn esconder(texto: &str, apelido: &'static str) {
    let texto = texto.trim();
    let mut d = diario();
    if texto.len() >= 3 && !d.secretos.iter().any(|(t, _)| t == texto) {
        d.secretos.push((texto.into(), apelido));
        // Os maiores antes: um pode conter o outro.
        d.secretos.sort_by_key(|(t, _)| std::cmp::Reverse(t.len()));
    }
}

/// Tudo que os ajustes têm de particular.
pub fn esconder_ajustes(c: &Config) {
    esconder(&c.segredo, "<sala>");
    esconder(&c.segredo.replace('-', ""), "<sala>");
    esconder(&c.turn, "<turn>");
    for r in &c.salas {
        esconder(&r.segredo, "<sala>");
        esconder(&r.segredo.replace('-', ""), "<sala>");
        esconder(&r.senha, "<senha>");
    }
}

fn sem_ips(t: &str) -> String {
    let do_ip = |c: char| c.is_ascii_hexdigit() || c == '.' || c == ':';
    let mut s = String::with_capacity(t.len());
    let mut resto = t;
    while !resto.is_empty() {
        let n = resto.find(|c| !do_ip(c)).unwrap_or(resto.len());
        if n == 0 {
            let c = resto.chars().next().unwrap();
            s.push(c);
            resto = &resto[c.len_utf8()..];
            continue;
        }
        let (pedaco, depois) = resto.split_at(n);
        resto = depois;
        let miolo = pedaco.trim_matches(|c| c == '.' || c == ':');
        let ip = |x: &str| x.parse::<IpAddr>().ok();
        // "::" sozinho aparece em nomes de código; só conta com números.
        let achado = ip(miolo)
            .or_else(|| ip(pedaco).filter(|_| !miolo.is_empty()))
            .or_else(|| miolo.rsplit_once(':').and_then(|(a, _)| ip(a)).filter(|i| i.is_ipv4()));
        match achado {
            Some(i) if !i.is_loopback() && !i.is_unspecified() && i != IpAddr::V6(Ipv6Addr::UNSPECIFIED) => s.push_str("<ip>"),
            _ => s.push_str(pedaco),
        }
    }
    s
}

/// Corta o que vem depois de `#` num endereço, onde mora o segredo da sala.
fn sem_links(t: &str) -> String {
    t.split_inclusive(char::is_whitespace)
        .map(|p| match (p.contains("://"), p.find('#').or_else(|| p.find("/sala/"))) {
            (true, Some(i)) => format!("{}#<sala>{}", &p[..i], if p.ends_with(char::is_whitespace) { " " } else { "" }),
            _ => p.to_string(),
        })
        .collect()
}

fn limpar(t: &str, secretos: &[(String, &'static str)]) -> String {
    let mut t = t.replace(['\n', '\r'], " ");
    for (s, apelido) in secretos {
        t = t.replace(s.as_str(), apelido);
    }
    sem_ips(&sem_links(&t))
}

pub fn escrever(t: &str) {
    let mut d = diario();
    let t = limpar(t, &d.secretos);
    eprintln!("{t}");
    d.gravar(t);
}

impl Diario {
    fn gravar(&mut self, t: String) {
        if self.arquivo.is_none() {
            return;
        }
        // Um defeito que se repete a cada quadro não pode apagar o que o causou.
        if t == self.ultima {
            self.repetidas += 1;
            return;
        }
        let mut linhas = String::new();
        if self.repetidas > 0 {
            let _ = writeln!(linhas, "{} (a linha acima se repetiu {} vezes)", hora("%H:%M:%S"), self.repetidas);
        }
        let _ = writeln!(linhas, "{} {t}", hora("%H:%M:%S"));
        (self.ultima, self.repetidas) = (t, 0);
        let Some((caminho, f, n)) = &mut self.arquivo else { return };
        let _ = f.write_all(linhas.as_bytes());
        *n += linhas.len();
        if *n > TAMANHO_MAX {
            if let Ok((novo, tamanho)) = enxugar(caminho) {
                (*f, *n) = (novo, tamanho);
            }
        }
    }
}

/// Guarda o começo, que diz como tudo foi montado, e o fim, onde está o defeito.
fn enxugar(p: &Path) -> Result<(File, usize)> {
    let b = std::fs::read(p)?;
    let t = String::from_utf8_lossy(&b);
    let linhas: Vec<&str> = t.lines().collect();
    let (mut inicio, mut n) = (0, 0);
    while inicio < linhas.len() && n + linhas[inicio].len() < COMECO {
        n += linhas[inicio].len() + 1;
        inicio += 1;
    }
    let (mut fim, mut n) = (linhas.len(), 0);
    while fim > inicio && n + linhas[fim - 1].len() < TAMANHO_MAX / 2 {
        fim -= 1;
        n += linhas[fim].len() + 1;
    }
    let novo = format!("{}\n(… {} linhas removidas …)\n{}\n", linhas[..inicio].join("\n"), fim - inicio, linhas[fim..].join("\n"));
    let mut f = File::create(p)?;
    f.write_all(novo.as_bytes())?;
    Ok((f, novo.len()))
}

/// Começa o registro desta abertura do app; a anterior continua guardada, já
/// que muita gente só vai atrás do problema depois de abrir de novo.
pub fn iniciar(c: &Config) {
    if let Some(casa) = dirs::home_dir() {
        esconder(&casa.to_string_lossy(), "~");
    }
    esconder_ajustes(c);
    if let Err(e) = abrir_em(&pasta()) {
        eprintln!("registro: {e:#}");
    }
    let antes = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        anotar!("ERRO GRAVE em {}: {p}", std::thread::current().name().unwrap_or("?"));
        antes(p);
    }));
    ouvir_gstreamer();
    anotar!("cyberstand {} ({}) aberto em {}", crate::atualizar::VERSAO, crate::atualizar::instalacao(), hora("%d/%m/%Y %H:%M:%S %z"));
    anotar!("sistema: {}", crate::plataforma::sistema());
    anotar!("processador: {} linhas; {}", std::thread::available_parallelism().map_or(0, |n| n.get()), gst::version_string());
    let tem: Vec<&str> = [
        "nvh264enc", "nvcudah264enc", "nvd3d11h264enc", "amfh264enc", "qsvh264enc", "mfh264enc", "vah264enc", "x264enc", "openh264enc",
        "nvh264dec", "d3d11h264dec", "vah264dec", "avdec_h264", "openh264dec",
    ]
    .into_iter()
    .filter(|n| gst::ElementFactory::find(n).is_some())
    .collect();
    anotar!("vídeo disponível: {}", tem.join(" "));
    anotar!(
        "ajustes: {}p {} fps {} kbps, até {} pessoas, turn {}, {} brokers, página {}, atualizar {}, discord {}",
        c.altura_max, c.fps, c.kbps, c.max_espectadores,
        if c.turn.is_empty() { "não" } else { "sim" },
        c.brokers.len(),
        if c.pagina.trim().is_empty() { "oficial" } else { "própria" },
        c.atualizar, c.discord
    );
}

fn abrir_em(pasta: &Path) -> Result<()> {
    std::fs::create_dir_all(pasta)?;
    // Traz os nomes de quem esteve na sala.
    #[cfg(unix)]
    std::fs::set_permissions(pasta, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    let atual = pasta.join("atual.txt");
    let _ = std::fs::rename(&atual, pasta.join("anterior.txt"));
    let f = File::create(&atual).context("criando o registro")?;
    diario().arquivo = Some((atual, f, 0));
    Ok(())
}

/// Os avisos do GStreamer são os que explicam falha de captura, placa e rede.
fn ouvir_gstreamer() {
    if std::env::var_os("GST_DEBUG").is_some() {
        return; // Quem pediu a saída completa quer a do próprio GStreamer.
    }
    gst::log::remove_default_log_function();
    gst::log::set_active(true);
    gst::log::set_threshold_from_string("*:1,webrtc*:2,nice*:2,dtls*:2,nv*:2,cuda*:2,d3d11*:2,amf*:2,qsv*:2,mf*:2,mfsourceobject:1,va*:2,wasapi*:2,pulse*:2,gl*:1", true);
    gst::log::add_log_function(|cat, nivel, arquivo, _, linha, _, m| {
        if let Some(t) = m.get() {
            let t: String = t.chars().take(600).collect();
            anotar!("gst {} {} {}:{linha}: {t}", if nivel == gst::DebugLevel::Error { "erro" } else { "aviso" }, cat.name(), arquivo.as_str());
        }
    });
}

/// Identificador curto, para ligar uma linha à outra sem dizer quem é.
pub fn curto(id: &str) -> String {
    id.chars().take(4).collect()
}

/// O que importa de um candidato de rede, sem o endereço: "udp srflx".
pub fn rota(c: &str) -> String {
    let p: Vec<&str> = c.split_whitespace().collect();
    let tipo = p.iter().position(|x| *x == "typ").and_then(|i| p.get(i + 1)).unwrap_or(&"?");
    let familia = match p.get(4) {
        Some(e) if e.ends_with(".local") => "mdns",
        Some(e) if e.contains(':') => "v6",
        _ => "v4",
    };
    format!("{} {familia} {tipo}", p.get(2).unwrap_or(&"?").to_lowercase())
}

/// O texto que a pessoa compartilha: esta abertura do app e a anterior.
pub fn relatorio() -> String {
    relatorio_de(&pasta())
}

fn relatorio_de(pasta: &Path) -> String {
    let ler = |n: &str| std::fs::read(pasta.join(n)).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let anterior = ler("anterior.txt");
    let mut corte = anterior.len().saturating_sub(300 << 10);
    while !anterior.is_char_boundary(corte) {
        corte += 1;
    }
    // Limpa de novo: um link novo pode ter sido escondido depois de escrito.
    let secretos = diario().secretos.clone();
    let limpo = |t: &str| t.lines().map(|l| limpar(l, &secretos)).collect::<Vec<_>>().join("\r\n");
    format!(
        "Registro do cyberstand. Links de sala, endereços IP e nomes foram retirados.\r\n\r\n===== esta abertura =====\r\n{}\r\n\r\n===== abertura anterior =====\r\n{}\r\n",
        limpo(&ler("atual.txt")),
        limpo(&anterior[corte..])
    )
}

/// Grava o relatório em Downloads e mostra a pasta.
pub fn salvar() -> Result<PathBuf> {
    let pasta = dirs::download_dir().or_else(dirs::home_dir).context("não achei a pasta Downloads")?;
    let p = pasta.join(format!("cyberstand-registro-{}.txt", hora("%Y-%m-%d-%H%M%S")));
    std::fs::write(&p, relatorio())?;
    mostrar(&p);
    Ok(p)
}

/// Abre a pasta do arquivo, com ele marcado onde dá.
pub fn mostrar(p: &Path) {
    let _ = if cfg!(windows) && p.is_file() {
        std::process::Command::new("explorer").arg("/select,").arg(p).spawn()
    } else {
        let pasta = if p.is_dir() { p } else { p.parent().unwrap_or(p) };
        std::process::Command::new(if cfg!(windows) { "explorer" } else { "xdg-open" }).arg(pasta).spawn()
    };
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn tira_enderecos_e_mantem_o_que_ajuda() {
        for (antes, depois) in [
            ("candidate:1 1 UDP 2015363327 192.168.0.12 50321 typ host", "candidate:1 1 UDP 2015363327 <ip> 50321 typ host"),
            ("para 203.0.113.9:3478.", "para <ip>"),
            ("de 2804:14c:65::1f, ok", "de <ip>, ok"),
            ("de [fe80::1%eth0]:80", "de [<ip>%eth0]:80"),
            ("em 127.0.0.1:47800", "em 127.0.0.1:47800"),
            ("12:30:45 driver 32.0.15.6094, gst::Pipeline 1.28.0", "12:30:45 driver 32.0.15.6094, gst::Pipeline 1.28.0"),
        ] {
            assert_eq!(sem_ips(antes), depois);
        }
    }

    #[test]
    fn tira_salas_nomes_e_a_pasta_da_pessoa() {
        let s = vec![("/home/bia".to_string(), "~"), ("AAECAwQFBgcICQoLDA0ODw".to_string(), "<sala>")];
        let t = limpar("abrir /home/bia/x https://y.io/p/?app#ZZZZ&b=ws://z cyberstand://sala/QQQQ fim AAECAwQFBgcICQoLDA0ODw\nx", &s);
        assert_eq!(t, "abrir ~/x https://y.io/p/?app#<sala> cyberstand:/#<sala> fim <sala> x");
    }

    #[test]
    fn rota_nao_leva_o_endereco() {
        assert_eq!(rota("candidate:1 1 UDP 2015363327 192.168.0.12 50321 typ host"), "udp v4 host");
        assert_eq!(rota("candidate:9 1 tcp 1 2804::1 9 typ srflx raddr 10.0.0.1"), "tcp v6 srflx");
        assert_eq!(rota(""), "? v4 ?");
    }

    #[test]
    fn arquivo_cheio_guarda_o_comeco_e_o_fim() {
        let p = std::env::temp_dir().join(format!("cyberstand-reg-{:x}", rand::random::<u64>()));
        let t: String = (0..60_000).map(|i| format!("linha numero {i} com algum texto\n")).collect();
        std::fs::write(&p, &t).unwrap();
        let (_f, n) = enxugar(&p).unwrap();
        let novo = std::fs::read_to_string(&p).unwrap();
        std::fs::remove_file(&p).unwrap();
        assert_eq!(n, novo.len());
        assert!(n < TAMANHO_MAX * 2 / 3 && novo.starts_with("linha numero 0 ") && novo.contains("linha numero 59999 ") && novo.contains("removidas"));
    }

    #[test]
    fn relatorio_junta_as_duas_ultimas_aberturas() {
        let d = std::env::temp_dir().join(format!("cyberstand-reg-{:x}", rand::random::<u64>()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("atual.txt"), "agora 203.0.113.9\n").unwrap();
        std::fs::write(d.join("anterior.txt"), "antes\n").unwrap();
        let r = relatorio_de(&d);
        std::fs::remove_dir_all(&d).unwrap();
        assert!(r.contains("agora <ip>") && r.contains("antes") && !r.contains("203."));
    }
}
