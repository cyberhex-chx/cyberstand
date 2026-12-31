//! Que jogo está aberto, para sugerir transmiti-lo. A lista de jogos e os ícones são
//! os que o próprio Discord usa: dela vêm o programa e o número na Steam de cada um.
//!
//! A lista vem inteira e a busca é feita aqui, então o que está aberto não sai deste
//! computador. Só o ícone do jogo achado é pedido, uma vez.

use crate::{
    aba,
    plataforma::{self, e_discord, Janela},
    sala::Painel,
};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    io::{BufReader, Cursor},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

const LISTA: &str = "https://discord.com/api/v9/applications/detectable";
const ICONES: &str = "https://cdn.discordapp.com/app-icons";
const VALIDADE: Duration = Duration::from_secs(7 * 24 * 3600);
const ENTRE_FALHAS: Duration = Duration::from_secs(30 * 60);
const ESPERA: Duration = Duration::from_secs(4);
/// Dos ícones, em pixels.
pub const LADO: u32 = 128;

pub static LIGADO: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Debug, PartialEq)]
pub struct Aberto {
    pub id: String,
    pub nome: String,
    pub janela: Janela,
    /// RGBA, `LADO`×`LADO`; vazio enquanto não chega ou se não há.
    pub icone: Arc<[u8]>,
}

/// Um jogo da lista, só com o que usamos.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Jogo {
    id: String,
    nome: String,
    imagem: String,
    programas: Vec<String>,
    steam: Vec<String>,
}

#[derive(Default)]
struct Catalogo {
    jogos: Vec<Jogo>,
    /// Pelo nome do arquivo: o jogo e qual programa dele.
    programas: HashMap<String, Vec<(usize, usize)>>,
    steam: HashMap<String, usize>,
}

/// Como vem do Discord.
#[derive(Deserialize)]
struct Bruto {
    id: String,
    name: String,
    icon_hash: Option<String>,
    cover_image_hash: Option<String>,
    #[serde(default)]
    executables: Vec<Programa>,
    #[serde(default)]
    third_party_skus: Vec<Loja>,
}

#[derive(Deserialize)]
struct Programa {
    name: String,
    #[serde(default)]
    is_launcher: bool,
}

#[derive(Deserialize)]
struct Loja {
    distributor: Option<String>,
    id: Option<String>,
}

impl From<Bruto> for Jogo {
    fn from(b: Bruto) -> Self {
        Self {
            id: b.id,
            nome: b.name,
            imagem: b.icon_hash.or(b.cover_image_hash).unwrap_or_default(),
            programas: b.executables.into_iter().filter(|p| !p.is_launcher).map(|p| p.name.to_lowercase()).collect(),
            steam: b.third_party_skus.into_iter().filter(|l| l.distributor.as_deref() == Some("steam")).filter_map(|l| l.id).collect(),
        }
    }
}

/// Letras e números, para comparar nomes escritos de jeitos diferentes.
fn enxuto(t: &str) -> String {
    t.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Nome de programa que muitos jogos usam: sozinho não diz qual é.
fn vago(programa: &str) -> bool {
    const VAGOS: [&str; 14] = [
        "game.exe", "launcher.exe", "client.exe", "start.exe", "nw.exe", "java", "java.exe", "javaw.exe", "hl2.exe", "main.exe", "app.exe", "play.exe", "love", "electron.exe",
    ];
    programa.starts_with('>') || VAGOS.contains(&programa)
}

/// A loja ou o iniciador que vem antes do jogo, com o mesmo número da Steam.
fn e_iniciador(titulo: &str) -> bool {
    let t = titulo.to_lowercase();
    ["launcher", "battle.net", "ea app", "ubisoft connect", "epic games", "crash report", "redistributable", "setup"].iter().any(|n| t.contains(n))
}

impl Catalogo {
    fn novo(jogos: Vec<Jogo>) -> Self {
        let mut c = Self { jogos, ..Default::default() };
        for (i, j) in c.jogos.iter().enumerate() {
            for (n, p) in j.programas.iter().enumerate() {
                let arquivo = p.trim_start_matches('>').rsplit('/').next().unwrap_or(p);
                c.programas.entry(arquivo.into()).or_default().push((i, n));
            }
            for s in &j.steam {
                c.steam.insert(s.clone(), i);
            }
        }
        c
    }

    /// O jogo de um processo. Quando o programa não basta, o título da janela decide.
    fn achar<'a>(&'a self, caminhos: &[String], steam: Option<&str>, titulo: &str) -> Option<&'a Jogo> {
        if let Some(i) = steam.and_then(|s| self.steam.get(s)) {
            return Some(&self.jogos[*i]);
        }
        let titulo = enxuto(titulo);
        let no_titulo = |j: &Jogo| {
            let n = enxuto(&j.nome);
            n.chars().count() > 2 && titulo.contains(&n)
        };
        caminhos.iter().find_map(|c| {
            let c = format!("/{}", c.replace('\\', "/").to_lowercase());
            let servem = self.programas.get(c.rsplit('/').next()?)?.iter().map(|(i, n)| (&self.jogos[*i], self.jogos[*i].programas[*n].as_str()));
            let (vagos, firmes): (Vec<_>, Vec<_>) = servem.filter(|(_, p)| c.ends_with(&format!("/{}", p.trim_start_matches('>')))).partition(|(_, p)| vago(p));
            // Quanto mais do caminho a lista diz, mais certo.
            let maior = firmes.iter().map(|(_, p)| p.len()).max().unwrap_or(0);
            let firmes: Vec<&Jogo> = firmes.into_iter().filter(|(_, p)| p.len() == maior).map(|(j, _)| j).collect();
            // "Jogo 2" também contém "Jogo": vale o nome mais comprido dos que estão no título.
            let pelo_titulo = |v: Vec<&'a Jogo>| v.into_iter().filter(|j| no_titulo(j)).max_by_key(|j| j.nome.len());
            if firmes.is_empty() {
                return pelo_titulo(vagos.into_iter().map(|(j, _)| j).collect());
            }
            pelo_titulo(firmes.clone()).or(firmes.into_iter().min_by_key(|j| j.nome.len()))
        })
    }
}

fn pasta() -> PathBuf {
    dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("cyberstand").join("jogos")
}

fn cliente() -> ureq::Agent {
    ureq::Agent::config_builder().user_agent("cyberstand").timeout_connect(Some(Duration::from_secs(20))).timeout_global(Some(Duration::from_secs(300))).build().into()
}

/// Escreve por inteiro ou não escreve.
fn guardar(onde: &Path, bytes: &[u8]) -> Result<()> {
    std::fs::create_dir_all(onde.parent().context("sem pasta")?)?;
    let parcial = onde.with_extension("parcial");
    std::fs::write(&parcial, bytes)?;
    Ok(std::fs::rename(parcial, onde)?)
}

fn guardada(onde: &Path) -> Result<(Vec<Jogo>, bool)> {
    let velha = std::fs::metadata(onde)?.modified()?.elapsed().is_ok_and(|t| t > VALIDADE);
    let l: Vec<Jogo> = serde_json::from_reader(BufReader::new(std::fs::File::open(onde)?))?;
    if l.is_empty() {
        bail!("lista vazia");
    }
    Ok((l, velha))
}

fn baixar(onde: &Path) -> Result<Vec<Jogo>> {
    let mut r = cliente().get(LISTA).call()?;
    let l: Vec<Bruto> = serde_json::from_reader(BufReader::new(r.body_mut().with_config().limit(100 << 20).reader()))?;
    let l: Vec<Jogo> = l.into_iter().map(Jogo::from).filter(|j| !j.programas.is_empty() || !j.steam.is_empty()).collect();
    if l.len() < 1000 {
        bail!("a lista de jogos veio com {} só", l.len());
    }
    guardar(onde, &serde_json::to_vec(&l)?)?;
    crate::anotar!("lista de jogos: {}", l.len());
    Ok(l)
}

/// Um quadrado do meio da imagem: sem ícone, o que há é a capa.
fn abrir_icone(png: &[u8]) -> Result<Arc<[u8]>> {
    let mut l = image::ImageReader::new(Cursor::new(png)).with_guessed_format()?;
    let mut limites = image::Limits::default();
    (limites.max_image_width, limites.max_image_height, limites.max_alloc) = (Some(1024), Some(1024), Some(16 << 20));
    l.limits(limites);
    Ok(l.decode()?.resize_to_fill(LADO, LADO, image::imageops::FilterType::Triangle).into_rgba8().into_raw().into())
}

fn icone(pasta: &Path, j: &Jogo) -> Result<Arc<[u8]>> {
    let serve = |t: &str| !t.is_empty() && t.len() <= 40 && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    if !serve(&j.id) || !serve(&j.imagem) {
        bail!("jogo sem ícone");
    }
    let onde = pasta.join(format!("{}-{}.png", j.id, j.imagem));
    if let Some(i) = std::fs::read(&onde).ok().and_then(|b| abrir_icone(&b).ok()) {
        return Ok(i);
    }
    let png = cliente().get(format!("{ICONES}/{}/{}.png?size={LADO}", j.id, j.imagem)).call()?.body_mut().with_config().limit(2 << 20).read_to_vec()?;
    let i = abrir_icone(&png)?;
    guardar(&onde, &png)?;
    Ok(i)
}

/// O que já se sabe de cada janela, para não reler os processos a cada volta.
type Sabidas = HashMap<(String, u32, String), Option<Jogo>>;

/// O jogo aberto. Entre vários, continua o que já se sugeria.
fn procurar(c: &Catalogo, janelas: &[Janela], sabidas: &mut Sabidas, atual: Option<&Aberto>, processo: impl Fn(u32) -> (Vec<String>, Option<String>)) -> Option<(Jogo, Janela)> {
    let chave = |j: &Janela| (j.id.clone(), j.pid, j.titulo.clone());
    sabidas.retain(|k, _| janelas.iter().any(|j| chave(j) == *k));
    let mut achados: Vec<(Jogo, &Janela)> = vec![];
    for j in janelas.iter().filter(|j| j.pid != 0 && j.tela().is_none() && !j.e_camera()) {
        // Um navegador aberto por um jogo herda dele o número da Steam.
        if aba::navegador(j).is_some() || e_discord(&j.app) || e_iniciador(&j.titulo) {
            continue;
        }
        let jogo = sabidas.entry(chave(j)).or_insert_with(|| {
            let (caminhos, steam) = processo(j.pid);
            c.achar(&caminhos, steam.as_deref(), &j.titulo).cloned()
        });
        achados.extend(jogo.clone().map(|g| (g, j)));
    }
    let e_o_atual = |g: &Jogo| atual.is_some_and(|a| a.id == g.id);
    let no_titulo = |g: &Jogo, j: &Janela| enxuto(&j.titulo).contains(&enxuto(&g.nome));
    achados.into_iter().rev().max_by_key(|(g, j)| (e_o_atual(g), no_titulo(g, j), atual.is_some_and(|a| a.janela.id == j.id))).map(|(g, j)| (g, j.clone()))
}

/// Procura enquanto a sugestão servir: numa sala e sem transmitir.
pub fn vigiar(aberto: Arc<Mutex<Option<Aberto>>>, painel: Arc<Mutex<Painel>>, avisar: impl Fn() + Send + 'static) {
    let _ = std::thread::Builder::new().name("jogos".into()).spawn(move || {
        let lista = pasta().join("lista.json");
        let mut catalogo: Option<Catalogo> = None;
        let mut baixar_em = Instant::now();
        let mut sabidas = Sabidas::new();
        let mut icones: HashMap<String, Arc<[u8]>> = HashMap::new();
        loop {
            std::thread::sleep(ESPERA);
            if !LIGADO.load(Ordering::Relaxed) {
                *aberto.lock().unwrap() = None;
                catalogo = None;
                sabidas.clear();
                continue;
            }
            let serve = { let p = painel.lock().unwrap(); p.sala.is_some() && p.no_ar.is_none() && p.esperando.is_none() };
            if !serve {
                continue;
            }
            if catalogo.is_none() {
                if let Ok((l, velha)) = guardada(&lista) {
                    catalogo = Some(Catalogo::novo(l));
                    if !velha {
                        baixar_em = Instant::now() + VALIDADE;
                    }
                }
            }
            if Instant::now() >= baixar_em {
                match baixar(&lista) {
                    Ok(l) => {
                        catalogo = Some(Catalogo::novo(l));
                        sabidas.clear();
                        baixar_em = Instant::now() + VALIDADE;
                    }
                    Err(e) => {
                        crate::anotar!("lista de jogos: {e:#}");
                        baixar_em = Instant::now() + ENTRE_FALHAS;
                    }
                }
            }
            let (Some(c), Ok(janelas)) = (&catalogo, plataforma::listar()) else { continue };
            let antes = aberto.lock().unwrap().clone();
            let achado = procurar(c, &janelas, &mut sabidas, antes.as_ref(), plataforma::processo_do_jogo);
            let mostrar = |a: Option<Aberto>| {
                let mut atual = aberto.lock().unwrap();
                if *atual != a {
                    *atual = a;
                    drop(atual);
                    avisar();
                }
            };
            let Some((g, janela)) = achado else {
                mostrar(None);
                continue;
            };
            let com = |icone| Some(Aberto { id: g.id.clone(), nome: g.nome.clone(), janela: janela.clone(), icone });
            if !icones.contains_key(&g.id) {
                // O nome não espera a rede.
                mostrar(com(Default::default()));
                icones.insert(g.id.clone(), icone(&pasta(), &g).unwrap_or_default());
            }
            mostrar(com(icones[&g.id].clone()));
        }
    });
}

#[cfg(test)]
mod testes {
    use super::*;

    fn catalogo() -> Catalogo {
        let bruta = r#"[
            {"id":"1","name":"ELDEN RING","icon_hash":"aa","cover_image_hash":"bb","executables":[{"is_launcher":false,"name":"game/eldenring.exe","os":"win32"}],"third_party_skus":[{"distributor":"steam","id":"1245620"}]},
            {"id":"2","name":"Minecraft","icon_hash":null,"cover_image_hash":"cc","executables":[{"arguments":"x","is_launcher":false,"name":">java","os":"darwin"},{"is_launcher":false,"name":">javaw.exe","os":"win32"}],"third_party_skus":[]},
            {"id":"3","name":"League of Legends","icon_hash":"dd","cover_image_hash":null,"executables":[{"is_launcher":false,"name":"league of legends.exe","os":"win32"},{"is_launcher":true,"name":"leagueclientux.exe","os":"win32"}],"third_party_skus":[]},
            {"id":"4","name":"Mark of the Ninja","icon_hash":"ee","cover_image_hash":null,"executables":[{"name":"mark_of_the_ninja/bin/game.exe"}]},
            {"id":"5","name":"Tibia","icon_hash":"ff","cover_image_hash":null,"executables":[{"name":"client.exe"}]},
            {"id":"6","name":"Dark Souls II","icon_hash":"11","cover_image_hash":null,"executables":[{"name":"darksoulsii.exe"}]},
            {"id":"7","name":"DARK SOULS II: Scholar of the First Sin","icon_hash":"22","cover_image_hash":null,"executables":[{"name":"darksoulsii.exe"}]}
        ]"#;
        Catalogo::novo(serde_json::from_str::<Vec<Bruto>>(bruta).unwrap().into_iter().map(Jogo::from).collect())
    }

    #[test]
    fn acha_o_jogo_pelo_programa_pela_steam_ou_pelo_titulo() {
        let c = catalogo();
        let achar = |exe: &str, steam: Option<&str>, titulo: &str| c.achar(&[exe.into()], steam, titulo).map(|j| j.id.clone()).unwrap_or_default();
        assert_eq!(achar(r"Z:\mnt\ELDEN RING\Game\eldenring.exe", None, ""), "1");
        assert_eq!(achar("/usr/bin/gamescope", Some("1245620"), "qualquer"), "1");
        assert_eq!(achar(r"C:\outro\eldenring.exe", None, "ELDEN RING"), "", "o caminho faz parte");
        assert_eq!(achar(r"C:\jre\bin\javaw.exe", None, "Minecraft* 1.21.4"), "2");
        assert_eq!(achar("/usr/lib/jvm/bin/java", None, "Minecraft 1.21"), "2");
        assert_eq!(achar(r"C:\jre\bin\javaw.exe", None, "Planilha"), "", "Java qualquer não é jogo");
        assert_eq!(achar(r"C:\Riot\League of Legends.exe", None, "x"), "3");
        assert_eq!(achar(r"C:\Riot\LeagueClientUx.exe", None, "League of Legends"), "", "o iniciador não é o jogo");
        assert_eq!(achar(r"D:\Steam\mark_of_the_ninja\bin\game.exe", None, ""), "4");
        assert_eq!(achar(r"D:\banco\client.exe", None, "Meu banco"), "", "programa de nome vago");
        assert_eq!(achar(r"D:\Tibia\client.exe", None, "Tibia - Fulano"), "5");
        assert_eq!(achar(r"D:\a\DarkSoulsII.exe", None, "DARK SOULS II"), "6");
        assert_eq!(achar(r"D:\a\DarkSoulsII.exe", None, "Dark Souls II: Scholar of the First Sin"), "7");
        assert_eq!((c.jogos[1].imagem.as_str(), c.jogos[0].imagem.as_str()), ("cc", "aa"), "sem ícone, a capa");
    }

    #[test]
    fn sugere_a_janela_do_jogo_e_nao_troca_a_toa() {
        let c = catalogo();
        let j = |id: &str, titulo: &str, app: &str, pid| Janela { id: id.into(), titulo: titulo.into(), app: app.into(), pid };
        let processo = |pid: u32| match pid {
            1 => (vec![r"C:\ER\Game\eldenring.exe".into()], None),
            2 => (vec![r"C:\Riot\League of Legends.exe".into()], None),
            // Abertos pela Steam junto do jogo.
            _ => (vec![], Some("1245620".into())),
        };
        let mut s = Sabidas::new();
        let telas = [Janela::de_tela("1", "ELDEN RING".into(), 1, 1), j("n", "Guia de ELDEN RING", "firefox", 9), j("d", "x", "discord", 9), j("l", "Battle.net", "steam_app_1", 9)];
        assert!(procurar(&c, &telas, &mut s, None, processo).is_none());
        let jogando = [&telas[..], &[j("b", "janela escondida", "x", 9), j("a", "ELDEN RING™", "x", 1), j("lol", "League of Legends (TM) Client", "x", 2)]].concat();
        let (g, onde) = procurar(&c, &jogando, &mut s, None, processo).unwrap();
        assert_eq!((g.id.as_str(), onde.id.as_str()), ("1", "a"));
        let atual = |id: &str, janela: &str| Aberto { id: id.into(), nome: String::new(), janela: j(janela, "", "", 1), icone: Default::default() };
        assert_eq!(procurar(&c, &jogando, &mut s, Some(&atual("3", "lol")), processo).unwrap().0.id, "3", "o que já se sugeria continua");
        // Não relê o processo de uma janela que já conhece.
        assert!(procurar(&c, &jogando, &mut s, None, |_| panic!("releu")).is_some());
        assert!(procurar(&c, &[], &mut s, Some(&atual("3", "lol")), processo).is_none() && s.is_empty());
    }

    #[test]
    fn icone_vira_quadrado_e_lixo_nao_passa() {
        let mut b = Cursor::new(vec![]);
        image::RgbImage::from_pixel(60, 90, image::Rgb([200, 10, 10])).write_to(&mut b, image::ImageFormat::Png).unwrap();
        let i = abrir_icone(b.get_ref()).unwrap();
        assert_eq!((i.len(), &i[..4]), ((LADO * LADO * 4) as usize, &[200, 10, 10, 255][..]));
        assert!(abrir_icone(b"lixo").is_err());
        let j = Jogo { id: "../1".into(), imagem: "aa".into(), ..Default::default() };
        assert!(icone(Path::new("/nao/existe"), &j).is_err());
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn processo_do_proton_diz_o_jogo() {
        use std::os::unix::process::CommandExt;
        let abrir = |steam: &str| std::process::Command::new("sleep").arg0(r"Z:\jogos\ELDEN RING\Game\eldenring.exe").arg("20").env("SteamAppId", steam).spawn().unwrap();
        for (steam, numero) in [("1245620", Some("1245620")), ("0", None)] {
            let mut p = abrir(steam);
            // Logo que nasce, o processo ainda não tem linha de comando.
            let t = Instant::now();
            let tem = |n: &str, t: &str| String::from_utf8_lossy(&std::fs::read(format!("/proc/{}/{n}", p.id())).unwrap()).contains(t);
            while !tem("cmdline", "eldenring") || !tem("environ", "SteamAppId=") {
                assert!(t.elapsed() < Duration::from_secs(5));
                std::thread::sleep(Duration::from_millis(5));
            }
            let (caminhos, n) = plataforma::processo_do_jogo(p.id());
            let _ = p.kill();
            let _ = p.wait();
            assert_eq!(n.as_deref(), numero);
            assert_eq!(catalogo().achar(&caminhos, None, "").map(|j| j.id.as_str()), Some("1"), "{caminhos:?}");
        }
    }

    /// Fala com o Discord de verdade: cargo test lista_do_discord -- --ignored --nocapture
    #[test]
    #[ignore = "usa a rede"]
    fn lista_do_discord() {
        let p = std::env::temp_dir().join(format!("cyberstand-jogos-{}", std::process::id()));
        let t = Instant::now();
        let c = Catalogo::novo(baixar(&p.join("lista.json")).unwrap());
        println!("{} jogos em {:?}", c.jogos.len(), t.elapsed());
        let t = Instant::now();
        assert_eq!(guardada(&p.join("lista.json")).unwrap().0.len(), c.jogos.len());
        println!("relida em {:?}, {} bytes", t.elapsed(), std::fs::metadata(p.join("lista.json")).unwrap().len());
        for (exe, steam, titulo, nome) in [
            (r"C:\Riot Games\VALORANT\live\ShooterGame\Binaries\Win64\VALORANT-Win64-Shipping.exe", None, "VALORANT  ", "VALORANT"),
            (r"C:\x\Overwatch.exe", None, "Overwatch", "Overwatch"),
            ("", Some("730"), "", "Counter-Strike 2"),
            (r"C:\jre\javaw.exe", None, "Minecraft 1.21.4", "Minecraft"),
        ] {
            let j = c.achar(&[exe.into()], steam, titulo).unwrap();
            assert_eq!(j.nome, nome);
            assert_eq!(icone(&p, j).unwrap().len(), (LADO * LADO * 4) as usize);
        }
        std::fs::remove_dir_all(p).unwrap();
    }
}
