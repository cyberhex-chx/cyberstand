//! Atualização pelo release do GitHub: verifica, baixa com calma e instala
//! quando o app fecha, para nunca interromper uma transmissão.

use anyhow::{anyhow, bail, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

/// Onde procurar, nesta ordem. O primeiro ainda não existe: quando o projeto mudar de
/// endereço, quem já tiver a 2.0 vai junto. Nada fora desta lista é aceito.
const REPOSITORIOS: [&str; 2] = ["cyberhex-chx/cyberspace", "cyberhex-chx/cyberstand"];
pub const VERSAO: &str = env!("CARGO_PKG_VERSION");
/// Metade pública da chave que assina os releases. A outra não fica no GitHub:
/// quem tomar a conta ou o repositório não consegue mandar um programa a ninguém.
const CHAVE: &str = "Woy12MFeEGIetEpwmi4LHs/sdt1vFB38tMdEi1hnShI=";
const CODIGO: &str = "https://github.com/cyberhex-chx/cyberstand/";
const INTERVALO: Duration = Duration::from_secs(6 * 3600);
const TAMANHO_MAX: u64 = 400 << 20;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Estado {
    #[default]
    EmDia,
    Procurando,
    Baixando(String),
    /// Baixada e conferida; entra quando o app fechar.
    Pronta(String),
    /// Este jeito de instalar não se atualiza sozinho.
    Manual(String),
    Falhou(String),
}

/// De onde este programa está rodando.
#[derive(Clone, Debug, PartialEq)]
enum Instalacao {
    AppImage(PathBuf),
    Windows,
    /// A Microsoft Store instala e atualiza; não baixamos nada.
    Loja,
    /// Compilado à mão ou extraído de um zip.
    Outra,
}

impl Instalacao {
    fn atual() -> Self {
        #[cfg(windows)]
        if empacotado() {
            return Self::Loja;
        }
        if cfg!(windows) {
            let pasta = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.to_path_buf()));
            return if pasta.is_some_and(|p| p.join("unins000.exe").exists()) { Self::Windows } else { Self::Outra };
        }
        // O AppImage define as duas; conferir evita herdar a de outro programa.
        let var = |n| std::env::var_os(n).map(PathBuf::from);
        match (var("APPIMAGE"), var("APPDIR"), std::env::current_exe()) {
            (Some(a), Some(d), Ok(e)) if a.is_file() && d.canonicalize().is_ok_and(|d| e.starts_with(d)) => Self::AppImage(a),
            _ => Self::Outra,
        }
    }
}

/// Dentro de um MSIX o Windows dá ao programa o nome do pacote.
#[cfg(windows)]
fn empacotado() -> bool {
    use windows::Win32::{Foundation::APPMODEL_ERROR_NO_PACKAGE, Storage::Packaging::Appx::GetCurrentPackageFullName};
    let mut n = 0;
    unsafe { GetCurrentPackageFullName(&mut n, None) != APPMODEL_ERROR_NO_PACKAGE }
}

pub fn pela_loja() -> bool {
    Instalacao::atual() == Instalacao::Loja
}

/// Como esta cópia foi instalada, para o registro.
pub fn instalacao() -> &'static str {
    match Instalacao::atual() {
        Instalacao::AppImage(_) => "AppImage",
        Instalacao::Windows => "instalador do Windows",
        Instalacao::Loja => "Microsoft Store",
        Instalacao::Outra => "cópia avulsa",
    }
}

/// O arquivo AppImage de onde estamos rodando, se for o caso.
#[cfg(target_os = "linux")]
pub fn appimage() -> Option<PathBuf> {
    match Instalacao::atual() {
        Instalacao::AppImage(a) => Some(a),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Pacote {
    nome: String,
    versao: String,
    url: String,
    sha256: String,
    /// Onde está a assinatura.
    assinatura: String,
}

fn numeros(v: &str) -> Option<[u64; 3]> {
    let mut p = v.trim().trim_start_matches('v').split('.').map(|n| n.parse().ok());
    let r = [p.next()??, p.next()??, p.next()??];
    p.next().is_none().then_some(r)
}

/// O pacote deste sistema, se o release for mais novo que `atual`.
fn escolher(release: &Value, atual: &str, windows: bool) -> Result<Option<Pacote>> {
    let tag = release["tag_name"].as_str().context("release sem versão")?;
    let nova = numeros(tag).ok_or_else(|| anyhow!("versão estranha no release: {tag}"))?;
    if release["draft"] == true || release["prerelease"] == true || Some(nova) <= numeros(atual) {
        return Ok(None);
    }
    // Cada release leva o mesmo arquivo com os dois nomes; as 1.x só conhecem o antigo.
    let resto = if windows { "windows-x64.exe" } else { "linux-x86_64.AppImage" };
    let achar = |nome: &str| release["assets"].as_array().into_iter().flatten().find(|a| a["name"] == nome);
    let (nome, a) = ["cyberspace", "cyberstand"].iter().map(|n| format!("{n}-{resto}")).find_map(|n| achar(&n).map(|a| (n, a))).ok_or_else(|| anyhow!("o release {tag} não tem o arquivo deste sistema"))?;
    let sha256 = a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).filter(|d| d.len() == 64).context("release sem o hash do arquivo")?;
    let onde = |a: &Value| -> Result<String> {
        let url = a["browser_download_url"].as_str().context("release sem o endereço do arquivo")?;
        if origem_de_teste().is_none() && !REPOSITORIOS.iter().any(|r| url.starts_with(&format!("https://github.com/{r}/releases/download/"))) {
            bail!("endereço de download inesperado: {url}");
        }
        Ok(url.into())
    };
    let s = achar(&format!("{nome}.assinatura")).with_context(|| format!("o release {tag} não está assinado"))?;
    Ok(Some(Pacote { nome, versao: tag.trim_start_matches('v').into(), url: onde(a)?, sha256: sha256.to_lowercase(), assinatura: onde(s)? }))
}

/// A assinatura cobre também o nome e a versão: um arquivo antigo, com falhas já
/// corrigidas, não passa por novo.
fn conferir(p: &Pacote, assinatura: &str, chave: &str) -> Result<()> {
    use aws_lc_rs::signature::{UnparsedPublicKey, ED25519};
    let texto = format!("cyberstand 1\n{}\n{}\n{}\n", p.nome, p.versao, p.sha256);
    let (chave, assinatura) = (STANDARD.decode(chave)?, STANDARD.decode(assinatura.trim())?);
    UnparsedPublicKey::new(&ED25519, chave).verify(texto.as_bytes(), &assinatura).map_err(|_| anyhow!("a assinatura do release não confere"))
}

/// Os testes apontam para um servidor local.
fn origem_de_teste() -> Option<String> {
    std::env::var("CYBERSTAND_ATUALIZACAO").ok()
}

pub fn pagina_do_release() -> String {
    format!("{}releases/latest", CODIGO)
}

fn cliente() -> ureq::Agent {
    ureq::Agent::config_builder()
        .user_agent("cyberspace")
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_global(Some(Duration::from_secs(30 * 60)))
        .build()
        .into()
}

/// Do primeiro endereço que existir. Só "não existe" passa ao seguinte: qualquer outro
/// erro é uma falha, e não motivo para ficar com um endereço que já foi abandonado.
fn ultimo_release(c: &ureq::Agent, origens: &[String]) -> Result<String> {
    for o in origens {
        match c.get(o).header("Accept", "application/vnd.github+json").call() {
            Err(ureq::Error::StatusCode(404)) => {}
            r => return Ok(r?.body_mut().read_to_string()?),
        }
    }
    bail!("nenhum release publicado")
}

fn procurar(c: &ureq::Agent) -> Result<Option<Pacote>> {
    let origens = origem_de_teste().map_or_else(|| REPOSITORIOS.iter().map(|r| format!("https://api.github.com/repos/{r}/releases/latest")).collect(), |o| vec![o]);
    let t = ultimo_release(c, &origens)?;
    let Some(p) = escolher(&serde_json::from_str(&t)?, VERSAO, cfg!(windows))? else { return Ok(None) };
    let assinatura = c.get(&p.assinatura).call()?.body_mut().with_config().limit(1024).read_to_string()?;
    let de_teste = origem_de_teste().and_then(|_| std::env::var("CYBERSTAND_CHAVE").ok());
    conferir(&p, &assinatura, de_teste.as_deref().unwrap_or(CHAVE))?;
    Ok(Some(p))
}

fn hash(p: &Path) -> Result<String> {
    let mut f = std::fs::File::open(p)?;
    let mut h = Sha256::new();
    std::io::copy(&mut f, &mut h)?;
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Baixa para `destino`, que só passa a existir se o conteúdo conferir.
fn baixar(c: &ureq::Agent, p: &Pacote, destino: &Path) -> Result<()> {
    if hash(destino).is_ok_and(|h| h == p.sha256) {
        return Ok(());
    }
    let mut nome = destino.file_name().context("destino sem nome")?.to_os_string();
    nome.push(".parcial");
    let parcial = destino.with_file_name(nome);
    let r = (|| -> Result<()> {
        let mut f = std::fs::File::create(&parcial)?;
        let mut corpo = c.get(&p.url).call()?.into_body().into_with_config().limit(TAMANHO_MAX).reader();
        let mut bloco = vec![0; 1 << 16];
        loop {
            let n = corpo.read(&mut bloco)?;
            if n == 0 {
                break;
            }
            f.write_all(&bloco[..n])?;
        }
        f.sync_all()?;
        drop(f);
        if hash(&parcial)? != p.sha256 {
            bail!("o arquivo baixado não confere com o do release");
        }
        std::fs::rename(&parcial, destino)?;
        Ok(())
    })();
    if r.is_err() {
        let _ = std::fs::remove_file(&parcial);
    }
    r
}

fn pasta_do_instalador() -> PathBuf {
    crate::config::pasta_de_cache().join("atualizacao")
}

/// O AppImage novo fica ao lado do atual: a troca precisa ser no mesmo disco.
fn novo_ao_lado(atual: &Path) -> PathBuf {
    let nome = atual.file_name().unwrap_or_default().to_string_lossy();
    atual.with_file_name(format!(".{nome}.novo"))
}

#[cfg(unix)]
fn trocar_appimage(atual: &Path, novo: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let modo = std::fs::metadata(atual)?.permissions().mode() | 0o100;
    std::fs::set_permissions(novo, std::fs::Permissions::from_mode(modo))?;
    // Quem está aberto continua com o arquivo antigo até fechar.
    std::fs::rename(novo, atual)?;
    Ok(())
}
#[cfg(not(unix))]
fn trocar_appimage(_: &Path, _: &Path) -> Result<()> {
    bail!("AppImage só existe no Linux")
}

pub struct Atualizador {
    pub estado: Arc<Mutex<Estado>>,
    /// Arquivo conferido que falta instalar.
    pronto: Arc<Mutex<Option<PathBuf>>>,
    acordar: std::sync::mpsc::Sender<()>,
}

impl Atualizador {
    /// `ocupado` diz se há transmissão: o download espera ela acabar.
    pub fn novo(sozinho: impl Fn() -> bool + Send + 'static, ocupado: impl Fn() -> bool + Send + 'static, avisar: impl Fn() + Send + 'static) -> Self {
        let (acordar, rx) = std::sync::mpsc::channel();
        let eu = Self { estado: Default::default(), pronto: Default::default(), acordar };
        let (estado, pronto) = (eu.estado.clone(), eu.pronto.clone());
        std::thread::Builder::new()
            .name("atualizar".into())
            .spawn(move || {
                let mut pedido = false;
                loop {
                    if pedido || sozinho() {
                        let mudar = |e: Estado| {
                            *estado.lock().unwrap() = e;
                            avisar();
                        };
                        if let Err(e) = verificar(&mudar, &ocupado, &pronto, pedido) {
                            crate::anotar!("atualização: {e:#}");
                            // Sem internet na verificação automática não é assunto da pessoa.
                            mudar(if pedido { Estado::Falhou(format!("{e:#}")) } else { Estado::EmDia });
                        }
                    }
                    pedido = match rx.recv_timeout(INTERVALO) {
                        Ok(()) => true,
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => false,
                        Err(_) => return,
                    };
                    if pronto.lock().unwrap().is_some() {
                        return;
                    }
                }
            })
            .expect("thread de atualização");
        eu
    }

    pub fn procurar_agora(&self) {
        let _ = self.acordar.send(());
    }

    /// Chamado depois que a janela fechou e a sala foi encerrada.
    pub fn concluir(pronto: Option<PathBuf>, reabrir: bool) -> Result<()> {
        let Some(novo) = pronto else { return Ok(()) };
        match Instalacao::atual() {
            Instalacao::AppImage(atual) => {
                trocar_appimage(&atual, &novo)?;
                if reabrir {
                    std::process::Command::new(&atual).spawn()?;
                }
            }
            Instalacao::Windows => {
                let mut c = std::process::Command::new(&novo);
                c.args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]);
                if reabrir {
                    c.arg("/ABRIR=1");
                }
                c.spawn()?;
            }
            Instalacao::Loja | Instalacao::Outra => {}
        }
        Ok(())
    }

    pub fn pronto(&self) -> Arc<Mutex<Option<PathBuf>>> {
        self.pronto.clone()
    }
}

fn verificar(mudar: &impl Fn(Estado), ocupado: &impl Fn() -> bool, pronto: &Mutex<Option<PathBuf>>, pedido: bool) -> Result<()> {
    if pela_loja() {
        mudar(Estado::EmDia);
        return Ok(());
    }
    if pedido {
        mudar(Estado::Procurando);
    }
    let c = cliente();
    let Some(p) = procurar(&c)? else {
        // Sobra da atualização que acabou de entrar.
        let _ = std::fs::remove_dir_all(pasta_do_instalador());
        // A 1.x baixou a 2.0 para a pasta do nome dela.
        let _ = std::fs::remove_dir_all(dirs::cache_dir().unwrap_or_default().join("cyberstand/atualizacao"));
        mudar(Estado::EmDia);
        return Ok(());
    };
    let destino = match Instalacao::atual() {
        Instalacao::Loja | Instalacao::Outra => {
            mudar(Estado::Manual(p.versao));
            return Ok(());
        }
        Instalacao::AppImage(a) => novo_ao_lado(&a),
        Instalacao::Windows => {
            std::fs::create_dir_all(pasta_do_instalador())?;
            pasta_do_instalador().join(format!("cyberspace-{}.exe", p.versao))
        }
    };
    while !pedido && ocupado() {
        std::thread::sleep(Duration::from_secs(5));
    }
    crate::anotar!("atualização: baixando a {}", p.versao);
    mudar(Estado::Baixando(p.versao.clone()));
    if let Err(e) = baixar(&c, &p, &destino) {
        // Pasta só de leitura, por exemplo: a pessoa ainda pode baixar à mão.
        crate::anotar!("atualização: {e:#}");
        mudar(Estado::Manual(p.versao));
        return Ok(());
    }
    *pronto.lock().unwrap() = Some(destino);
    mudar(Estado::Pronta(p.versao));
    Ok(())
}

/// `--atualizar`: faz tudo de uma vez, no terminal.
pub fn agora() -> Result<()> {
    let pronto = Mutex::new(None);
    verificar(&|e| println!("{e:?}"), &|| false, &pronto, true)?;
    Atualizador::concluir(pronto.into_inner().unwrap(), false)
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::json;

    fn release(tag: &str) -> Value {
        let a = |n: &str| json!({"name": n, "digest": format!("sha256:{}", "a".repeat(64)),
            "browser_download_url": format!("https://github.com/{}/releases/download/{tag}/{n}", REPOSITORIOS[1])});
        json!({"tag_name": tag, "draft": false, "prerelease": false, "assets": [a("cyberstand-linux-x86_64.AppImage"), a("cyberstand-windows-x64.exe"), a("cyberstand-linux-x86_64.AppImage.assinatura"), a("cyberstand-windows-x64.exe.assinatura")]})
    }

    #[test]
    fn so_aceita_versao_mais_nova() {
        let v = |tag, atual| escolher(&release(tag), atual, false).unwrap().map(|p| p.versao);
        assert_eq!(v("v0.10.0", "0.9.9"), Some("0.10.0".into()));
        assert_eq!(v("v0.4.0", "0.4.0"), None);
        assert_eq!(v("v0.3.9", "0.4.0"), None);
        assert!(escolher(&release("ultima"), "0.4.0", false).is_err());
        let mut previa = release("v9.0.0");
        previa["prerelease"] = json!(true);
        assert_eq!(escolher(&previa, "0.4.0", false).unwrap(), None);
    }

    #[test]
    fn escolhe_o_arquivo_do_sistema_e_exige_hash_e_origem() {
        assert!(escolher(&release("v9.0.0"), "0.4.0", true).unwrap().unwrap().url.ends_with(".exe"));
        assert!(escolher(&release("v9.0.0"), "0.4.0", false).unwrap().unwrap().url.ends_with(".AppImage"));
        let mut r = release("v9.0.0");
        r["assets"][0]["digest"] = Value::Null;
        assert!(escolher(&r, "0.4.0", false).is_err());
        let mut r = release("v9.0.0");
        r["assets"][0]["browser_download_url"] = json!("https://exemplo.com/x");
        assert!(escolher(&r, "0.4.0", false).is_err());
        let mut r = release("v9.0.0");
        r["assets"][2]["browser_download_url"] = json!("https://exemplo.com/x");
        assert!(escolher(&r, "0.4.0", false).is_err());
        r["assets"].as_array_mut().unwrap().remove(2);
        assert!(escolher(&r, "0.4.0", false).unwrap_err().to_string().contains("não está assinado"));
    }

    #[test]
    fn prefere_o_nome_novo_e_se_vira_com_o_antigo() {
        let mut r = release("v9.0.0");
        assert_eq!(escolher(&r, "2.0.0", true).unwrap().unwrap().nome, "cyberstand-windows-x64.exe");
        let todos = r["assets"].as_array_mut().unwrap();
        // Do endereço novo, quando ele existir.
        let novos: Vec<Value> = todos.iter().map(|a| serde_json::from_str(&a.to_string().replace("cyberstand", "cyberspace")).unwrap()).collect();
        todos.extend(novos);
        let p = escolher(&r, "2.0.0", true).unwrap().unwrap();
        assert_eq!((p.nome.as_str(), p.url.as_str()), ("cyberspace-windows-x64.exe", "https://github.com/cyberhex-chx/cyberspace/releases/download/v9.0.0/cyberspace-windows-x64.exe"));
        assert!(p.assinatura.ends_with("/cyberspace-windows-x64.exe.assinatura"));
        // Sem a assinatura do nome novo, a do antigo não serve para ele.
        r["assets"].as_array_mut().unwrap().retain(|a| a["name"] != "cyberspace-windows-x64.exe.assinatura");
        assert!(escolher(&r, "2.0.0", true).is_err());
    }

    #[test]
    fn so_um_endereco_que_nao_existe_passa_ao_seguinte() {
        let responder = |codigo: u16, corpo: &'static str| {
            let s = tiny_http::Server::http("127.0.0.1:0").unwrap();
            let url = format!("http://{}/", s.server_addr());
            std::thread::spawn(move || s.incoming_requests().for_each(|r| drop(r.respond(tiny_http::Response::from_string(corpo).with_status_code(codigo)))));
            url
        };
        let (nada, fora, bom) = (responder(404, ""), responder(503, ""), responder(200, "este"));
        assert_eq!(ultimo_release(&cliente(), &[nada.clone(), bom.clone()]).unwrap(), "este");
        assert!(ultimo_release(&cliente(), &[fora, bom]).is_err());
        assert!(ultimo_release(&cliente(), &[nada]).is_err());
    }

    #[test]
    fn so_a_nossa_chave_assina_e_so_para_aquela_versao() {
        use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
        let (nossa, outra) = (Ed25519KeyPair::generate().unwrap(), Ed25519KeyPair::generate().unwrap());
        let publica = STANDARD.encode(nossa.public_key().as_ref());
        let p = escolher(&release("v9.0.0"), "0.4.0", false).unwrap().unwrap();
        let texto = format!("cyberstand 1\ncyberstand-linux-x86_64.AppImage\n9.0.0\n{}\n", "a".repeat(64));
        let certa = STANDARD.encode(nossa.sign(texto.as_bytes()).as_ref());
        conferir(&p, &format!("{certa}\n"), &publica).unwrap();
        assert!(conferir(&p, &STANDARD.encode(outra.sign(texto.as_bytes()).as_ref()), &publica).is_err());
        assert!(conferir(&Pacote { versao: "9.0.1".into(), ..p.clone() }, &certa, &publica).is_err());
        assert!(conferir(&Pacote { sha256: "b".repeat(64), ..p.clone() }, &certa, &publica).is_err());
        assert!(conferir(&p, "", &publica).is_err());
        assert_eq!(STANDARD.decode(CHAVE).unwrap().len(), 32);
    }

    fn servir(corpo: &'static [u8]) -> String {
        let s = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let url = format!("http://{}/x", s.server_addr());
        std::thread::spawn(move || {
            for r in s.incoming_requests() {
                let _ = r.respond(tiny_http::Response::from_data(corpo));
            }
        });
        url
    }

    #[test]
    fn download_adulterado_nunca_chega_ao_destino() {
        let pasta = std::env::temp_dir().join(format!("cyberstand-atualiza-{:016x}", rand::random::<u64>()));
        std::fs::create_dir_all(&pasta).unwrap();
        let destino = pasta.join("novo");
        let certo: String = Sha256::digest(b"programa").iter().map(|b| format!("{b:02x}")).collect();
        let mut p = Pacote { nome: "x".into(), versao: "9.0.0".into(), url: servir(b"programa"), sha256: "b".repeat(64), assinatura: String::new() };
        assert!(baixar(&cliente(), &p, &destino).is_err());
        assert_eq!(std::fs::read_dir(&pasta).unwrap().count(), 0);
        p.sha256 = certo;
        baixar(&cliente(), &p, &destino).unwrap();
        assert_eq!(std::fs::read(&destino).unwrap(), b"programa");
        // Já baixado e conferido: não depende mais da rede.
        p.url = "http://127.0.0.1:1/x".into();
        baixar(&cliente(), &p, &destino).unwrap();
        std::fs::remove_dir_all(&pasta).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn troca_o_appimage_no_lugar_e_mantem_executavel() {
        use std::os::unix::fs::PermissionsExt;
        let pasta = std::env::temp_dir().join(format!("cyberstand-troca-{:016x}", rand::random::<u64>()));
        std::fs::create_dir_all(&pasta).unwrap();
        let atual = pasta.join("meu app.AppImage");
        std::fs::write(&atual, "velho").unwrap();
        std::fs::set_permissions(&atual, std::fs::Permissions::from_mode(0o755)).unwrap();
        let novo = novo_ao_lado(&atual);
        std::fs::write(&novo, "novo").unwrap();
        trocar_appimage(&atual, &novo).unwrap();
        assert_eq!(std::fs::read_to_string(&atual).unwrap(), "novo");
        assert_eq!(std::fs::metadata(&atual).unwrap().permissions().mode() & 0o777, 0o755);
        assert!(!novo.exists());
        std::fs::remove_dir_all(&pasta).unwrap();
    }
}
