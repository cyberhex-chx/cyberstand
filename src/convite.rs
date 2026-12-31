//! Links `cyberstand://sala/<segredo>` e, desde a 2.0, `cyberspace://…`: o navegador entrega ao app instalado, e
//! uma segunda cópia repassa o link à que já está aberta em vez de duplicá-la.

use crate::config::Config;
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::{path::PathBuf, time::Duration};

/// A página chama pelo primeiro, que as versões 1.x também conhecem.
pub const ESQUEMAS: [&str; 2] = ["cyberstand://sala/", "cyberspace://sala/"];

/// O que vem depois do esquema, se for um dos nossos.
pub fn sem_esquema(link: &str) -> Option<&str> {
    ESQUEMAS.iter().find_map(|e| link.strip_prefix(e))
}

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
    crate::config::guardar(&arquivo(), json!({"porta": porta, "codigo": codigo}).to_string().as_bytes())
}

/// Entrega o link à cópia aberta. Falso se não há nenhuma.
pub fn repassar(link: &str) -> bool {
    falar("entrar", link)
}

/// Pede uma ação à cópia aberta.
pub fn pedir(a: crate::atalhos::Acao) -> bool {
    falar("atalho", a.palavra())
}

fn falar(rota: &str, texto: &str) -> bool {
    let tentar = || -> Result<()> {
        let v: Value = serde_json::from_str(&std::fs::read_to_string(arquivo())?)?;
        let (porta, codigo) = (v["porta"].as_u64().context("porta")?, v["codigo"].as_str().context("código")?);
        let c: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(3))).build().into();
        c.post(format!("http://127.0.0.1:{porta}/{rota}")).header("X-Cyberstand", codigo).send(texto)?;
        Ok(())
    };
    tentar().is_ok()
}

/// O instalador do Windows cria atalho, ícone e esquema. O AppImage não é
/// instalado, então ele mesmo se apresenta ao sistema, e de novo se mudar de
/// lugar. No Wayland, é deste atalho que sai o ícone da janela.
#[cfg(target_os = "linux")]
pub fn registrar() -> Result<()> {
    let Some(app) = crate::atualizar::appimage() else { return Ok(()) };
    let dados = dirs::data_dir().context("pasta de dados")?;
    let Some(nome) = apresentar(&dados, &app.to_string_lossy())? else { return Ok(()) };
    let _ = std::process::Command::new("xdg-mime").args(["default", nome, "x-scheme-handler/cyberstand", "x-scheme-handler/cyberspace"]).status();
    let _ = std::process::Command::new("update-desktop-database").arg(dados.join("applications")).status();
    Ok(())
}

/// Grava o atalho e o ícone. Devolve o nome do atalho se algo mudou.
#[cfg(target_os = "linux")]
fn apresentar(dados: &std::path::Path, app: &str) -> Result<Option<&'static str>> {
    let pasta = dados.join("applications");
    let (principal, so_links) = ("cyberstand.desktop", "cyberstand-link.desktop");
    // Um atalho feito pela pessoa fica como está; aí só cuidamos dos links.
    let alheio = std::fs::read_to_string(pasta.join(principal)).is_ok_and(|t| !t.contains(MARCA));
    let nome = if alheio { so_links } else { principal };
    let icone = dados.join("icons/hicolor/256x256/apps/cyberstand.png");
    let texto = entrada(app, &icone.to_string_lossy(), alheio);
    if icone.exists() && std::fs::read_to_string(pasta.join(nome)).is_ok_and(|t| t == texto) {
        return Ok(None);
    }
    std::fs::create_dir_all(icone.parent().context("pasta de ícones")?)?;
    std::fs::write(&icone, include_bytes!("../linux/cyberstand.png"))?;
    std::fs::create_dir_all(&pasta)?;
    std::fs::write(pasta.join(nome), texto)?;
    if !alheio {
        let _ = std::fs::remove_file(pasta.join(so_links)); // Da 0.4.0.
    }
    Ok(Some(nome))
}

#[cfg(not(target_os = "linux"))]
pub fn registrar() -> Result<()> {
    Ok(())
}

#[cfg(target_os = "linux")]
const MARCA: &str = "X-Cyberstand-AppImage=true";

#[cfg(target_os = "linux")]
fn entrada(app: &str, icone: &str, oculta: bool) -> String {
    let app: String = app.chars().flat_map(|c| if "\"`$\\".contains(c) { vec!['\\', '\\', c] } else if c == '%' { vec!['%', '%'] } else { vec![c] }).collect();
    let base = include_str!("../linux/cyberstand.desktop").replace("Exec=cyberstand %u", &format!("Exec=\"{app}\" %u"));
    // Caminho completo: quem já estava aberto não enxerga ícone novo pelo nome.
    let base = base.replace("Icon=cyberstand", &format!("Icon={}", icone.replace('\\', "\\\\")));
    format!("{}\n{MARCA}\n{}", base.trim_end(), if oculta { "NoDisplay=true\n" } else { "" })
}

/// O argumento veio do navegador ou da pessoa: só passa se for mesmo uma sala.
pub fn e_convite(cfg: &Config, a: &str) -> bool {
    (sem_esquema(a).is_some() || a.contains('#')) && cfg.ler_link(a).is_ok()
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
        assert!(e_convite(&c, "cyberspace://sala/k7m2p-9xq4t/"));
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
        assert!(entrada("/a b/100%$x.AppImage", "/i.png", false).contains("Exec=\"/a b/100%%\\\\$x.AppImage\" %u\n"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn appimage_ganha_atalho_e_icone_sem_mexer_no_da_pessoa() {
        let d = std::env::temp_dir().join(format!("cyberstand-{:x}", rand::random::<u64>()));
        let a = d.join("applications");
        std::fs::create_dir_all(&a).unwrap();
        std::fs::write(a.join("cyberstand-link.desktop"), "velho").unwrap();
        assert_eq!(apresentar(&d, "/x.AppImage").unwrap(), Some("cyberstand.desktop"));
        assert!(d.join("icons/hicolor/256x256/apps/cyberstand.png").exists() && !a.join("cyberstand-link.desktop").exists());
        let icone = format!("\nIcon={}/icons/hicolor/256x256/apps/cyberstand.png\n", d.display());
        assert!(std::fs::read_to_string(a.join("cyberstand.desktop")).unwrap().contains(&icone));
        assert_eq!(apresentar(&d, "/x.AppImage").unwrap(), None);
        assert_eq!(apresentar(&d, "/y.AppImage").unwrap(), Some("cyberstand.desktop"), "mudou de lugar");
        std::fs::write(a.join("cyberstand.desktop"), "da pessoa").unwrap();
        assert_eq!(apresentar(&d, "/y.AppImage").unwrap(), Some("cyberstand-link.desktop"));
        assert_eq!(std::fs::read_to_string(a.join("cyberstand.desktop")).unwrap(), "da pessoa");
        std::fs::remove_dir_all(d).unwrap();
    }
}
