//! Links `cyberstand://sala/<segredo>`: o navegador entrega ao app instalado, e
//! uma segunda cópia repassa o link à que já está aberta em vez de duplicá-la.

use crate::config::Config;
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::{path::PathBuf, time::Duration};

pub const ESQUEMA: &str = "cyberstand://sala/";

/// Endereço para o botão do Discord: a página tenta o app antes do navegador.
pub fn que_prefere_o_app(link: &str) -> String {
    match link.split_once('#') {
        Some((pagina, resto)) if !pagina.contains('?') => format!("{pagina}?app#{resto}"),
        _ => link.into(),
    }
}

fn arquivo() -> PathBuf {
    crate::config::caminho().with_file_name("aberto.json")
}

/// Anota onde esta cópia escuta. O código impede que uma página da internet
/// fale com o app pela porta local.
pub fn anotar(porta: u16, codigo: &str) -> Result<()> {
    let p = arquivo();
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    std::io::Write::write_all(&mut o.open(p)?, json!({"porta": porta, "codigo": codigo}).to_string().as_bytes())?;
    Ok(())
}

/// Entrega o link à cópia aberta. Falso se não há nenhuma.
pub fn repassar(link: &str) -> bool {
    let tentar = || -> Result<()> {
        let v: Value = serde_json::from_str(&std::fs::read_to_string(arquivo())?)?;
        let (porta, codigo) = (v["porta"].as_u64().context("porta")?, v["codigo"].as_str().context("código")?);
        let c: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(3))).build().into();
        c.post(format!("http://127.0.0.1:{porta}/entrar")).header("X-Cyberstand", codigo).send(link)?;
        Ok(())
    };
    tentar().is_ok()
}

/// O instalador do Windows registra o esquema. O AppImage não é instalado,
/// então ele mesmo se apresenta ao sistema, e de novo se mudar de lugar.
#[cfg(target_os = "linux")]
pub fn registrar() -> Result<()> {
    let Some(app) = crate::atualizar::appimage() else { return Ok(()) };
    let pasta = dirs::data_dir().context("pasta de dados")?.join("applications");
    let p = pasta.join("cyberstand-link.desktop");
    let texto = entrada(&app.to_string_lossy());
    if std::fs::read_to_string(&p).is_ok_and(|t| t == texto) {
        return Ok(());
    }
    std::fs::create_dir_all(&pasta)?;
    std::fs::write(&p, texto)?;
    let _ = std::process::Command::new("xdg-mime").args(["default", "cyberstand-link.desktop", "x-scheme-handler/cyberstand"]).status();
    let _ = std::process::Command::new("update-desktop-database").arg(&pasta).status();
    Ok(())
}
#[cfg(not(target_os = "linux"))]
pub fn registrar() -> Result<()> {
    Ok(())
}

#[cfg(target_os = "linux")]
fn entrada(app: &str) -> String {
    let app: String = app.chars().flat_map(|c| if "\"`$\\".contains(c) { vec!['\\', '\\', c] } else if c == '%' { vec!['%', '%'] } else { vec![c] }).collect();
    format!("[Desktop Entry]\nType=Application\nName=cyberstand.\nExec=\"{app}\" %u\nNoDisplay=true\nMimeType=x-scheme-handler/cyberstand;\n")
}

/// O argumento veio do navegador ou da pessoa: só passa se for mesmo uma sala.
pub fn e_convite(cfg: &Config, a: &str) -> bool {
    (a.starts_with(ESQUEMA) || a.contains('#')) && cfg.ler_link(a).is_ok()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn le_o_endereco_do_app_e_recusa_o_resto() {
        let c = Config { segredo: "AAECAwQFBgcICQoLDA0ODw".into(), ..Default::default() };
        assert_eq!(c.ler_link("cyberstand://sala/AAECAwQFBgcICQoLDA0ODw").unwrap().0, c.segredo);
        assert_eq!(c.ler_link("cyberstand://sala/AAECAwQFBgcICQoLDA0ODw/").unwrap().0, c.segredo);
        assert!(e_convite(&c, "cyberstand://sala/AAECAwQFBgcICQoLDA0ODw"));
        for ruim in ["cyberstand://sala/", "cyberstand://outra/AAECAwQFBgcICQoLDA0ODw", "cyberstand://sala/../../x", "--transmitir", "cyberstand://sala/--listar"] {
            assert!(!e_convite(&c, ruim), "{ruim}");
        }
    }

    #[test]
    fn link_do_discord_continua_valendo_no_navegador_e_no_app() {
        let c = Config::default();
        let l = que_prefere_o_app(&c.link(1));
        assert_eq!(l, format!("{}?app#{}", crate::config::PAGINA, c.segredo));
        assert_eq!(c.ler_link(&l).unwrap().0, c.segredo);
        assert_eq!(que_prefere_o_app("https://x/?a#b"), "https://x/?a#b");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn caminho_estranho_nao_quebra_a_entrada() {
        assert!(entrada("/a b/100%$x.AppImage").contains("Exec=\"/a b/100%%\\\\$x.AppImage\" %u\n"));
    }
}
