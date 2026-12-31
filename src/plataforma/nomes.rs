//! O nome pelo qual as pessoas conhecem um programa ou jogo. O do processo pode
//! ser `VALORANT-Win64-Shipping`, e no Proton é só `steam_app_1245620`.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Mutex,
};

/// As janelas são listadas várias vezes por minuto; cada nome só se procura uma.
static SABIDOS: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

fn lembrar(chave: &str, achar: impl FnOnce() -> String) -> String {
    if let Some(n) = SABIDOS.lock().unwrap().get_or_insert_default().get(chave) {
        return n.clone();
    }
    let n = achar();
    SABIDOS.lock().unwrap().get_or_insert_default().insert(chave.into(), n.clone());
    n
}

/// Valor de uma linha `"chave"  "valor"` dos arquivos da Steam.
fn valores(texto: &str, chave: &str) -> Vec<String> {
    let valor = |l: &str| {
        let mut p = l.trim().split('"').skip(1);
        (p.next()? == chave).then(|| p.nth(1).map(|v| v.replace("\\\\", "\\")))?
    };
    texto.lines().filter_map(valor).collect()
}

fn valor(texto: &str, chave: &str) -> Option<String> {
    valores(texto, chave).into_iter().next()
}

/// O que a Steam sabe de um jogo, pela pasta: `<biblioteca>/steamapps/common/<pasta>/…`.
fn manifesto(exe: &Path) -> Option<String> {
    let pasta = exe.ancestors().find(|p| {
        let nome = |p: Option<&Path>, n: &str| p.and_then(Path::file_name).is_some_and(|x| x.eq_ignore_ascii_case(n));
        nome(p.parent(), "common") && nome(p.parent().and_then(Path::parent), "steamapps")
    })?;
    let instalado = pasta.file_name()?.to_str()?;
    std::fs::read_dir(pasta.parent()?.parent()?).ok()?.flatten().find_map(|a| {
        let n = a.file_name();
        let n = n.to_str()?;
        if !n.starts_with("appmanifest_") || !n.ends_with(".acf") {
            return None;
        }
        let t = std::fs::read_to_string(a.path()).ok()?;
        valor(&t, "installdir").filter(|d| d.eq_ignore_ascii_case(instalado))?;
        Some(t)
    })
}

#[cfg_attr(not(windows), allow(dead_code))]
fn da_pasta_da_steam(exe: &Path) -> Option<String> {
    valor(&manifesto(exe)?, "name")
}

/// O número do jogo na Steam.
pub fn numero_na_steam(exe: &Path) -> Option<String> {
    valor(&manifesto(exe)?, "appid")
}

/// Jogo da Steam pelo número, em qualquer biblioteca.
#[cfg_attr(windows, allow(dead_code))]
fn do_numero_da_steam(steam: &Path, numero: &str) -> Option<String> {
    let lista = std::fs::read_to_string(steam.join("steamapps/libraryfolders.vdf")).unwrap_or_default();
    std::iter::once(steam.to_path_buf()).chain(valores(&lista, "path").into_iter().map(PathBuf::from)).find_map(|b| {
        let t = std::fs::read_to_string(b.join(format!("steamapps/appmanifest_{numero}.acf"))).ok()?;
        valor(&t, "name")
    })
}

#[cfg(target_os = "linux")]
pub fn do_app_id(app: &str) -> String {
    let Some(numero) = app.strip_prefix("steam_app_").filter(|n| *n != "0" && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) else {
        return app.into();
    };
    lembrar(app, || {
        let casa = dirs::home_dir().unwrap_or_default();
        [".local/share/Steam", ".steam/steam", ".var/app/com.valvesoftware.Steam/.local/share/Steam"]
            .iter()
            .find_map(|p| do_numero_da_steam(&casa.join(p), numero))
            .and_then(|n| apresentavel(&n))
            .unwrap_or_else(|| app.into())
    })
}

/// Sem marcas registradas; `None` se não identifica programa nenhum.
fn apresentavel(nome: &str) -> Option<String> {
    let n: String = nome.chars().filter(|c| !"™®©\0".contains(*c) && !c.is_control()).collect();
    let n = n.split_whitespace().collect::<Vec<_>>().join(" ");
    // O que motores e empacotadores deixam quando ninguém preenche.
    const VAGOS: [&str; 14] = [
        "electron", "ue4", "ue5", "unreal engine", "unrealengine", "shootergame", "bootstrappackagedgame", "unity", "unity player", "unityplayer", "game",
        "application", "todo: <file description>", "microsoft windows operating system",
    ];
    let vago = VAGOS.contains(&n.to_lowercase().as_str()) || n.starts_with("OpenJDK") || n.starts_with("Java(TM)") || n.to_lowercase().ends_with(".exe");
    (n.chars().any(char::is_alphanumeric) && n.chars().count() <= 60 && !vago).then_some(n)
}

/// `VALORANT-Win64-Shipping.exe` → `VALORANT`.
#[cfg_attr(not(windows), allow(dead_code))]
fn sem_sufixos(arquivo: &str) -> String {
    const SUFIXOS: [&str; 16] = [
        ".exe", "-shipping", "-test", "-development", "-win64", "-wingdk", "-win32", "-egs", "_x64", "-x64", "_x86", "-x86", "_win64", "_dx12", "_dx11",
        "_be",
    ];
    let mut n = arquivo;
    while let Some(s) = SUFIXOS.iter().find(|s| n.len() > s.len() && n.is_char_boundary(n.len() - s.len()) && n[n.len() - s.len()..].eq_ignore_ascii_case(s)) {
        n = &n[..n.len() - s.len()];
    }
    n.into()
}

/// `escrito` lê do executável a descrição e o nome do produto.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn do_executavel(exe: &str, escrito: impl FnOnce() -> Vec<String>) -> String {
    lembrar(exe, || {
        let arquivo = exe.rsplit(['\\', '/']).next().unwrap_or(exe);
        da_pasta_da_steam(Path::new(exe))
            .and_then(|n| apresentavel(&n))
            .or_else(|| escrito().iter().find_map(|n| apresentavel(n)))
            .unwrap_or_else(|| sem_sufixos(arquivo))
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn nome_do_jogo_em_vez_do_processo() {
        let nome = |exe: &str, escrito: &[&str]| do_executavel(exe, || escrito.iter().map(|s| s.to_string()).collect());
        assert_eq!(nome(r"C:\a\VALORANT-Win64-Shipping.exe", &[]), "VALORANT");
        assert_eq!(nome(r"C:\b\VALORANT-Win64-Shipping.exe", &["VALORANT"]), "VALORANT");
        assert_eq!(nome(r"C:\c\Jogo-Win64-Shipping.exe", &["ShooterGame", "UE4"]), "Jogo");
        assert_eq!(nome(r"C:\d\eldenring.exe", &["ELDEN RING™"]), "ELDEN RING");
        assert_eq!(nome(r"C:\e\app.exe", &["Electron", "Meu Programa"]), "Meu Programa");
        assert_eq!(nome(r"C:\f\cs2.exe", &["", "  "]), "cs2");
        assert_eq!(nome(r"C:\g\javaw.exe", &["OpenJDK Platform binary"]), "javaw");
        assert_eq!(nome(r"C:\h\açaí_x64.exe", &[]), "açaí");
    }

    #[test]
    fn nome_que_a_steam_conhece() {
        let raiz = std::env::temp_dir().join(format!("cyberstand-steam-{}", std::process::id()));
        let outra = raiz.join("outra");
        let jogo = outra.join("steamapps/common/Counter-Strike Global Offensive/game/bin");
        std::fs::create_dir_all(&jogo).unwrap();
        std::fs::create_dir_all(raiz.join("steamapps")).unwrap();
        let manifesto = "\"AppState\"\n{\n\t\"appid\"\t\t\"730\"\n\t\"name\"\t\t\"Counter-Strike 2\"\n\t\"installdir\"\t\t\"Counter-Strike Global Offensive\"\n}\n";
        std::fs::write(outra.join("steamapps/appmanifest_730.acf"), manifesto).unwrap();
        std::fs::write(raiz.join("steamapps/libraryfolders.vdf"), format!("\t\t\"path\"\t\t\"{}\"\n", outra.display().to_string().replace('\\', "\\\\"))).unwrap();
        assert_eq!(do_executavel(jogo.join("cs2.exe").to_str().unwrap(), || vec!["cs2 interno".into()]), "Counter-Strike 2");
        assert_eq!(numero_na_steam(&jogo.join("cs2.exe")).as_deref(), Some("730"));
        assert_eq!(numero_na_steam(Path::new("/usr/bin/cs2")), None);
        assert_eq!(do_numero_da_steam(&raiz, "730").as_deref(), Some("Counter-Strike 2"));
        assert_eq!(do_numero_da_steam(&raiz, "1"), None);
        std::fs::remove_dir_all(raiz).unwrap();
    }
}
