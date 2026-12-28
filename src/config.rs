use anyhow::Result;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Broker {
    /// Endereço usado pelo app: `mqtts://host:porta` ou `mqtt://host:porta`.
    pub app: String,
    /// Endereço do mesmo broker usado pela página: `wss://…`.
    pub web: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Quem tem o segredo entra na sala. Vai no `#` do link, que o navegador
    /// nunca envia ao servidor da página.
    pub segredo: String,
    /// Onde `web/index.html` está publicado. Vazio usa `PAGINA`; `local` usa a
    /// cópia servida pelo próprio app, que só abre neste computador.
    pub pagina: String,
    pub altura_max: u32,
    pub fps: u32,
    pub kbps: u32,
    pub max_espectadores: usize,
    /// `host:porta`
    pub stun: String,
    /// Opcional, `turn://usuario:senha@host:porta`, para redes que bloqueiam P2P.
    pub turn: String,
    pub brokers: Vec<Broker>,
}

/// Página do espectador publicada pelo GitHub Pages deste repositório.
pub const PAGINA: &str = "https://ignis-iso.github.io/arquibancada/";

pub fn novo_segredo() -> String {
    URL_SAFE_NO_PAD.encode(rand::random::<[u8; 16]>())
}

pub fn brokers_padrao() -> Vec<Broker> {
    let b = |app: &str, web: &str| Broker { app: app.into(), web: web.into() };
    vec![
        b("mqtts://broker.emqx.io:8883", "wss://broker.emqx.io:8084/mqtt"),
        b("mqtts://broker.hivemq.com:8883", "wss://broker.hivemq.com:8884/mqtt"),
    ]
}

impl Default for Config {
    fn default() -> Self {
        Self {
            segredo: novo_segredo(),
            pagina: String::new(),
            altura_max: 1080,
            fps: 60,
            kbps: 10_000,
            max_espectadores: 8,
            stun: "stun.l.google.com:19302".into(),
            turn: String::new(),
            brokers: brokers_padrao(),
        }
    }
}

fn caminho() -> PathBuf {
    std::env::var_os("ARQUIBANCADA_CONFIG").map(PathBuf::from).unwrap_or_else(|| {
        dirs::config_dir().unwrap_or_default().join("arquibancada/config.json")
    })
}

impl Config {
    pub fn carregar() -> Result<Self> {
        let p = caminho();
        let c = match std::fs::read_to_string(&p) {
            Ok(t) => serde_json::from_str(&t).map_err(|e| anyhow::anyhow!("{} inválido: {e}", p.display()))?,
            Err(_) => Self::default(),
        };
        c.salvar()?;
        Ok(c)
    }

    pub fn salvar(&self) -> Result<()> {
        let p = caminho();
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::write(p, serde_json::to_string_pretty(self)?)?;
        Ok(())
    }

    pub fn link(&self, porta_local: u16) -> String {
        let base = match self.pagina.trim() {
            "" => PAGINA.to_string(),
            "local" => format!("http://localhost:{porta_local}/"),
            p => p.to_string(),
        };
        let mut l = format!("{base}#{}", self.segredo);
        if self.brokers != brokers_padrao() {
            for b in &self.brokers {
                l += &format!("&b={}", b.web);
            }
        }
        l
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn link_padrao_abre_fora_da_rede() {
        let mut c = Config { segredo: "abc".into(), ..Default::default() };
        assert_eq!(c.link(1), format!("{PAGINA}#abc"));
        c.pagina = "local".into();
        assert_eq!(c.link(1), "http://localhost:1/#abc");
    }
}
