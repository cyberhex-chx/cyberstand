use crate::{
    identidade::e_pessoa,
    pessoas::{Conhecida, QuemVe, Regras, Volume},
    ui::arranjo::{Livre, Modo},
};
use anyhow::Result;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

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
    /// Identifica esta instalação; a sala só vê um resumo, diferente em cada uma.
    pub copia: String,
    /// Como a pessoa aparece na sala.
    pub nome: String,
    /// O avatar em base64 (veja `retrato`); vazio mostra a inicial do nome.
    pub avatar: String,
    /// Do nome e da borda do avatar.
    pub cor: Option<crate::retrato::Cor>,
    /// Cor do app; sem ela, o roxo de sempre.
    pub tema: Option<crate::retrato::Cor>,
    /// Numa sala com cor própria, o app a usa.
    pub tema_da_sala: bool,
    /// Onde `web/index.html` está publicado. Vazio usa `PAGINA`; `local` usa a
    /// cópia servida pelo próprio app, que só abre neste computador.
    pub pagina: String,
    pub altura_max: u32,
    pub fps: u32,
    pub kbps: u32,
    /// Codificar também uma versão leve, para quem tem a conexão lenta. Pesa mais no
    /// computador, então fica desligado até a pessoa pedir.
    pub leve: bool,
    pub max_espectadores: usize,
    /// `host:porta`
    pub stun: String,
    /// Opcional, `turn://usuario:senha@host:porta`, para redes que bloqueiam P2P.
    pub turn: String,
    pub brokers: Vec<Broker>,
    /// Baixar e instalar sozinho as versões novas.
    pub atualizar: bool,
    /// Mostrar o ponteiro do mouse na transmissão.
    pub cursor: bool,
    /// Mostrar a latência de cada transmissão que assistimos.
    pub latencia: bool,
    /// Levar todas as transmissões que ouvimos a um volume parecido.
    pub nivelar: bool,
    /// Como as transmissões que assistimos dividem a tela.
    pub modo: Modo,
    pub livre: Livre,
    /// Largura da lateral, que se arrasta pela borda.
    pub lateral: f32,
    /// Sons do que acontece na sala.
    pub sons: bool,
    /// Em porcentagem do volume normal deles.
    pub sons_volume: u32,
    /// Deixar quem assiste rabiscar por cima da nossa tela. Desligado até a pessoa pedir.
    pub rabiscos: bool,
    /// Em quantos segundos os rabiscos somem.
    pub rabiscos_somem: u32,
    /// A caneta com que rabiscamos na tela dos outros.
    pub caneta: crate::retrato::Cor,
    pub caneta_tamanho: u32,
    /// Mostrar no canto o jogo aberto, para transmiti-lo com um clique.
    pub sugerir_jogo: bool,
    /// Navegadores vão só com o som da aba escolhida.
    pub som_da_aba: bool,
    /// Microfone preferido; vazio é o padrão do sistema. Só abre quando a pessoa liga.
    pub microfone: String,
    pub microfone_volume: u32,
    pub canto: crate::canto::Lugar,
    /// Guardar na memória os últimos segundos da transmissão, para salvar um clipe.
    pub clipes: bool,
    /// Atalhos com o jogo na frente. Desligados até a pessoa pedir.
    pub atalhos: bool,
    pub teclas: crate::atalhos::Teclas,
    /// Mostrar a atividade no Discord. Desligado até a pessoa pedir.
    pub discord: bool,
    /// Com o link da sala num botão, visível para quem vê o perfil dela.
    pub discord_entrar: bool,
    /// Amigos e bloqueados.
    pub pessoas: Vec<Conhecida>,
    pub quem_ve: QuemVe,
    /// De cada transmissão de cada pessoa.
    pub volumes: Vec<Volume>,
    /// As salas que a pessoa criou e as em que já entrou, na ordem da lista.
    pub salas: Vec<Guardada>,
    /// Até a 1.2 só as últimas seis de amigos ficavam guardadas.
    #[serde(skip_serializing)]
    pub recentes: Vec<Guardada>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Guardada {
    pub segredo: String,
    /// Vazia se a sala não tem.
    pub senha: String,
    /// O que quem criou a sala escolheu; pode ser vazio.
    pub nome: String,
    /// Criada aqui.
    pub minha: bool,
    /// Distingue as nossas sem nome.
    pub numero: u32,
    /// Como o amigo mandou: diz também os brokers dele.
    pub link: String,
    /// Quem costuma estar lá.
    pub nomes: Vec<String>,
    /// Segundos desde 1970.
    pub quando: u64,
    /// A foto da sala em base64, como a de cada pessoa.
    pub avatar: Arc<str>,
    pub cor: Option<crate::retrato::Cor>,
    /// Quando quem criou a sala mudou a foto ou a cor; zero se nunca. A mais nova vale.
    pub cara: u64,
    /// Quem criou a sala: a primeira identidade que se disse dona, ou a que veio no link.
    /// Outra que se diga dona depois não é ouvida.
    pub dono: String,
    pub regras: Regras,
}

impl Guardada {
    pub fn titulo(&self) -> String {
        match (self.nome.trim(), self.minha, self.numero) {
            ("", true, 0 | 1) => "Minha sala".into(),
            ("", true, n) => format!("Minha sala {n}"),
            ("", false, _) if self.nomes.is_empty() => "Sala de um amigo".into(),
            ("", false, _) => self.nomes.join(", "),
            (n, ..) => n.into(),
        }
    }

    /// O que basta para voltar a ela.
    pub fn endereco(&self) -> String {
        if self.link.is_empty() { self.segredo.clone() } else { self.link.clone() }
    }
}

/// Uma sala pronta para se entrar nela.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Destino {
    pub segredo: String,
    pub senha: String,
    pub nome: String,
    pub minha: bool,
    pub brokers: Vec<Broker>,
    pub avatar: Arc<str>,
    pub cor: Option<crate::retrato::Cor>,
    pub cara: u64,
    pub dono: String,
    pub regras: Regras,
}

/// Página do espectador publicada pelo GitHub Pages deste repositório.
pub const PAGINA: &str = "https://cyberhex-chx.github.io/cyberstand/";

/// Sem i, l, o e u, que se confundem ao ler ou ditar.
const LETRAS: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";

/// Código de uma sala nova, como `k7m2p-9xq4t`: 50 bits, que `sinal` torna
/// caros de adivinhar.
pub fn novo_segredo() -> String {
    com_traco(&rand::random::<[u8; 10]>().map(|b| LETRAS[b as usize % 32] as char).iter().collect::<String>())
}

fn com_traco(c: &str) -> String {
    format!("{}-{}", &c[..5], &c[5..])
}

/// Senha longa, para o que ninguém digita.
pub fn novo_codigo_interno() -> String {
    URL_SAFE_NO_PAD.encode(rand::random::<[u8; 16]>())
}

/// O código como o guardamos, venha com maiúsculas, espaços ou letras trocadas.
fn codigo_curto(t: &str) -> Option<String> {
    let c: String = t
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| match c.to_ascii_lowercase() {
            'o' => '0',
            'i' | 'l' => '1',
            c => c,
        })
        .collect();
    (c.len() == 10 && c.bytes().all(|b| LETRAS.contains(&b))).then(|| com_traco(&c))
}

/// Até a 0.7 o código tinha 22 caracteres. Continua valendo.
pub fn e_antigo(segredo: &str) -> bool {
    URL_SAFE_NO_PAD.decode(segredo).is_ok_and(|b| b.len() == 16)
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
            copia: novo_codigo_interno(),
            nome: String::new(),
            avatar: String::new(),
            cor: None,
            tema: None,
            tema_da_sala: true,
            pagina: String::new(),
            altura_max: 1080,
            fps: 60,
            kbps: 10_000,
            leve: false,
            max_espectadores: 8,
            stun: "stun.l.google.com:19302".into(),
            turn: String::new(),
            brokers: brokers_padrao(),
            atualizar: true,
            cursor: true,
            latencia: false,
            nivelar: true,
            modo: Modo::default(),
            livre: Livre::default(),
            lateral: crate::ui::LATERAL_MIN,
            sons: true,
            sons_volume: 100,
            rabiscos: false,
            rabiscos_somem: 5,
            caneta: [0xff, 0x3b, 0x4a],
            caneta_tamanho: 8,
            sugerir_jogo: true,
            som_da_aba: false,
            microfone: String::new(),
            microfone_volume: 100,
            canto: Default::default(),
            clipes: true,
            atalhos: false,
            teclas: crate::atalhos::padrao(),
            discord: false,
            discord_entrar: true,
            pessoas: vec![],
            quem_ve: QuemVe::default(),
            volumes: vec![],
            salas: vec![],
            recentes: vec![],
        }
    }
}

/// Se o link diz que a sala tem senha.
pub fn pede_senha(link: &str) -> bool {
    link.trim().trim_end_matches('/').split('&').skip(1).any(|p| p == "senha")
}

fn dono_no_link(link: &str) -> String {
    link.trim().trim_end_matches('/').split('&').skip(1).find_map(|p| p.strip_prefix("d=")).filter(|d| e_pessoa(d)).unwrap_or_default().into()
}

/// Endereço da página quando o projeto se chamava Arquibancada.
const PAGINA_ANTIGA: &str = "https://ignis-iso.github.io/arquibancada";

/// Traz os ajustes dos nomes antigos, para as salas e o resto continuarem iguais.
/// Os de antes ficam onde estão: quem voltar a uma versão antiga os encontra.
fn migrar(pasta: &Path) -> Result<()> {
    let nova = pasta.join("cyberspace/config.json");
    let Some(antiga) = ["cyberstand", "arquibancada"].iter().map(|n| pasta.join(n).join("config.json")).find(|p| p.exists()).filter(|_| !nova.exists()) else {
        return Ok(());
    };
    let mut c = Config::ler(&std::fs::read_to_string(antiga)?)?;
    if c.pagina.trim().trim_end_matches('/') == PAGINA_ANTIGA {
        c.pagina.clear();
    }
    c.salvar_em(&nova)
}

pub fn caminho() -> PathBuf {
    std::env::var_os("CYBERSTAND_CONFIG").map(PathBuf::from).unwrap_or_else(|| {
        dirs::config_dir().unwrap_or_default().join("cyberspace/config.json")
    })
}

/// A chave que diz quem somos, ao lado dos ajustes e com o nome deles.
pub fn arquivo_da_identidade() -> PathBuf {
    caminho().with_extension("identidade")
}

/// Para o que se pode refazer: registro, lista de jogos, atualização baixada.
pub fn pasta_de_cache() -> PathBuf {
    dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("cyberspace")
}

/// Grava o que é só da pessoa, como o código da sala: outros usuários do
/// computador não leem. No Windows, a pasta do perfil já garante isso.
pub fn guardar(p: &Path, conteudo: &[u8]) -> Result<()> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut f = o.open(p)?;
    // Um arquivo que já existia mantém a permissão antiga.
    #[cfg(unix)]
    f.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    std::io::Write::write_all(&mut f, conteudo)?;
    Ok(())
}

impl Config {
    pub fn carregar() -> Result<Self> {
        if std::env::var_os("CYBERSTAND_CONFIG").is_none() {
            migrar(&dirs::config_dir().unwrap_or_default()).map_err(|e| anyhow::anyhow!("ajustes do nome antigo: {e}"))?;
        }
        let p = caminho();
        let c = match std::fs::read_to_string(&p) {
            Ok(t) => Self::ler(&t).map_err(|e| anyhow::anyhow!("{} inválido: {e}", p.display()))?,
            Err(_) => Self::default(),
        };
        c.salvar()?;
        Ok(c)
    }

    fn ler(t: &str) -> Result<Self> {
        let v: serde_json::Value = serde_json::from_str(t)?;
        let antigo = v.get("salas").is_none();
        let mut c: Self = serde_json::from_value(v)?;
        if antigo {
            // Até a 1.2 cada um tinha uma sala só, e as dos amigos à parte.
            c.salas = vec![Guardada { segredo: c.segredo.clone(), minha: true, numero: 1, ..Default::default() }];
            c.salas.append(&mut c.recentes);
        }
        Ok(c)
    }

    pub fn sala(&self, segredo: &str) -> Option<&Guardada> {
        self.salas.iter().find(|s| s.segredo == segredo)
    }

    /// Cria uma sala nossa e devolve o código dela.
    pub fn criar_sala(&mut self, nome: &str, senha: &str) -> String {
        let segredo = novo_segredo();
        let numero = self.salas.iter().filter(|s| s.minha).map(|s| s.numero).max().unwrap_or(0) + 1;
        self.salas.insert(0, Guardada { segredo: segredo.clone(), nome: nome.trim().into(), senha: senha.trim().into(), minha: true, numero, ..Default::default() });
        segredo
    }

    pub fn esquecer(&mut self, segredo: &str) {
        self.salas.retain(|s| s.segredo != segredo);
        if self.segredo == segredo {
            self.segredo = novo_segredo();
        }
    }

    pub fn trocar_codigo(&mut self, velho: &str, novo: &str) {
        for s in self.salas.iter_mut().filter(|s| s.segredo == velho) {
            (s.segredo, s.link) = (novo.into(), s.link.replace(velho, novo));
        }
        if self.segredo == velho {
            self.segredo = novo.into();
        }
    }

    /// O código ou link com o que já sabemos da sala. `senha` vale mais que a guardada.
    pub fn destino(&self, link: &str, senha: Option<&str>) -> Result<Destino> {
        let (segredo, brokers) = self.ler_link(link)?;
        let g = self.sala(&segredo).cloned().unwrap_or_default();
        // A da linha de comando é nossa mesmo fora da lista.
        let minha = g.minha || segredo == self.segredo;
        let brokers = if minha { self.brokers.clone() } else { brokers };
        Ok(Destino { segredo, senha: senha.map_or(g.senha, |s| s.trim().into()), nome: g.nome, minha, brokers, avatar: g.avatar, cor: g.cor, cara: g.cara, dono: if g.dono.is_empty() { dono_no_link(link) } else { g.dono }, regras: g.regras })
    }

    pub fn salvar(&self) -> Result<()> {
        self.salvar_em(&caminho())
    }

    fn salvar_em(&self, p: &Path) -> Result<()> {
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d)?;
        }
        guardar(p, serde_json::to_string_pretty(self)?.as_bytes())
    }

    /// Lê o código ou o link que um amigo mandou: o segredo da sala e os brokers dela.
    pub fn ler_link(&self, link: &str) -> Result<(String, Vec<Broker>)> {
        let link = link.trim();
        let resto = match crate::convite::sem_esquema(link) {
            Some(r) => r.trim_end_matches('/'),
            None => link.rsplit_once('#').map_or(link, |(_, r)| r),
        };
        let mut partes = resto.split('&');
        let texto = partes.next().unwrap_or_default();
        let Some(segredo) = codigo_curto(texto).or_else(|| e_antigo(texto).then(|| texto.to_string())) else {
            anyhow::bail!("este código ou link não é de uma sala do cyberspace.");
        };
        let webs: Vec<&str> = partes.filter_map(|p| p.strip_prefix("b=")).collect();
        if webs.is_empty() {
            return Ok((segredo, brokers_padrao()));
        }
        // O link só traz o endereço da página; o do app vem dos nossos ajustes.
        let conhecidos: Vec<Broker> = self.brokers.iter().chain(&brokers_padrao()).filter(|b| webs.contains(&b.web.as_str())).cloned().collect();
        if conhecidos.is_empty() {
            anyhow::bail!("esta sala usa um servidor próprio; peça o endereço dele e adicione em \"brokers\" nos ajustes");
        }
        Ok((segredo, conhecidos))
    }

    pub fn link(&self, porta_local: u16) -> String {
        self.link_de(porta_local, &self.segredo)
    }

    /// Não leva a senha, só avisa que ela existe.
    pub fn link_de(&self, porta_local: u16, segredo: &str) -> String {
        let base = match self.pagina.trim() {
            "" => PAGINA.to_string(),
            "local" => format!("http://localhost:{porta_local}/"),
            p => p.to_string(),
        };
        let mut l = format!("{base}#{segredo}");
        // A sala de um amigo continua nos servidores dele.
        let amigo = self.sala(segredo).filter(|s| !s.minha).and_then(|s| self.ler_link(&s.endereco()).ok());
        let brokers = amigo.map_or_else(|| self.brokers.clone(), |(_, b)| b);
        if brokers != brokers_padrao() {
            for b in &brokers {
                l += &format!("&b={}", b.web);
            }
        }
        if self.sala(segredo).is_some_and(|s| !s.senha.is_empty()) {
            l += "&senha";
        }
        // Quem chega a uma sala fechada precisa saber de quem são as regras.
        if let Some(s) = self.sala(segredo).filter(|s| s.regras.fechada && !s.dono.is_empty()) {
            l += &format!("&d={}", s.dono);
        }
        l
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn codigo_curto_se_le_de_qualquer_jeito_e_o_antigo_continua() {
        let c = Config::default();
        assert_eq!((c.segredo.len(), novo_segredo() == c.segredo), (11, false));
        let le = |t: &str| c.ler_link(t).ok().map(|x| x.0);
        assert_eq!(le(&c.segredo), Some(c.segredo.clone()));
        assert_eq!(le(&c.link(1)), Some(c.segredo.clone()));
        for t in ["k7m2p-9x01t", " K7M2P 9XOLT\n", "k7m2p9xoit", "cyberstand://sala/k7m2p-9x01t/", "https://x/?app#k7m2p-9x01t"] {
            assert_eq!(le(t).as_deref(), Some("k7m2p-9x01t"), "{t}");
        }
        assert_eq!(le("AAECAwQFBgcICQoLDA0ODw").as_deref(), Some("AAECAwQFBgcICQoLDA0ODw"));
        for t in ["", "k7m2p-9x01", "k7m2p-9x01tt", "k7m2p-9x01u", "k7m2p-9x01é", "https://exemplo.com"] {
            assert_eq!(le(t), None, "{t}");
        }
    }

    #[test]
    fn link_padrao_abre_fora_da_rede() {
        let mut c = Config { segredo: "abc".into(), ..Default::default() };
        assert_eq!(c.link(1), format!("{PAGINA}#abc"));
        c.pagina = "local".into();
        assert_eq!(c.link(1), "http://localhost:1/#abc");
    }

    #[test]
    fn le_o_link_que_ele_mesmo_gera() {
        let c = Config::default();
        assert_eq!(c.ler_link(&format!("  {}\n", c.link(1))).unwrap(), (c.segredo.clone(), brokers_padrao()));
        assert_eq!(c.ler_link(&c.segredo).unwrap().0, c.segredo);
        let mut p = c.clone();
        p.brokers = vec![Broker { app: "mqtt://a:1".into(), web: "ws://a:2".into() }];
        assert_eq!(p.ler_link(&p.link(1)).unwrap().1, p.brokers);
        assert!(c.ler_link(&p.link(1)).is_err(), "broker desconhecido");
        assert!(c.ler_link("https://exemplo.com/").is_err());
        assert!(c.ler_link("").is_err());
    }

    #[test]
    fn migracao_mantem_a_sala_e_nao_sobrescreve() {
        let pasta = std::env::temp_dir().join(format!("cyberstand-teste-{:016x}", rand::random::<u64>()));
        let ler = || serde_json::from_str::<Config>(&std::fs::read_to_string(pasta.join("cyberspace/config.json")).unwrap()).unwrap();
        let antiga = pasta.join("arquibancada/config.json");
        let mut c = Config { segredo: "abc".into(), pagina: format!("{PAGINA_ANTIGA}/"), kbps: 5000, ..Default::default() };
        c.salvar_em(&antiga).unwrap();
        migrar(&pasta).unwrap();
        assert_eq!((ler().segredo.as_str(), ler().pagina.as_str(), ler().kbps), ("abc", "", 5000));
        c.segredo = "outro".into();
        c.salvar_em(&antiga).unwrap();
        migrar(&pasta).unwrap();
        assert_eq!(ler().segredo, "abc");
        // Da 1.x, que vale mais que a do primeiro nome e fica intacta.
        std::fs::remove_dir_all(pasta.join("cyberspace")).unwrap();
        let da_1 = pasta.join("cyberstand/config.json");
        Config { segredo: "da 1.5".into(), ..Default::default() }.salvar_em(&da_1).unwrap();
        let antes = std::fs::read(&da_1).unwrap();
        migrar(&pasta).unwrap();
        assert_eq!((ler().segredo.as_str(), std::fs::read(&da_1).unwrap()), ("da 1.5", antes));
        std::fs::remove_dir_all(&pasta).unwrap();
    }

    #[test]
    fn migracao_mantem_pagina_propria() {
        let pasta = std::env::temp_dir().join(format!("cyberstand-teste-{:016x}", rand::random::<u64>()));
        let c = Config { pagina: "https://exemplo.com/".into(), ..Default::default() };
        c.salvar_em(&pasta.join("arquibancada/config.json")).unwrap();
        migrar(&pasta).unwrap();
        let t = std::fs::read_to_string(pasta.join("cyberspace/config.json")).unwrap();
        assert!(t.contains("https://exemplo.com/"));
        std::fs::remove_dir_all(&pasta).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn ajustes_so_a_propria_pessoa_le() {
        use std::os::unix::fs::PermissionsExt;
        let p = std::env::temp_dir().join(format!("cyberstand-ajustes-{:016x}", rand::random::<u64>()));
        std::fs::write(&p, "de antes, aberto a todos").unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o644)).unwrap();
        Config::default().salvar_em(&p).unwrap();
        assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
        serde_json::from_str::<Config>(&std::fs::read_to_string(&p).unwrap()).unwrap();
        std::fs::remove_file(&p).unwrap();
    }

    #[test]
    fn salas_de_antes_continuam_na_lista() {
        let c = Config::ler(r#"{"segredo":"k7m2p-9xq4t","recentes":[{"segredo":"b","link":"x#b","nomes":["Bia"],"quando":7}]}"#).unwrap();
        assert_eq!(c.salas.iter().map(|s| (s.titulo(), s.minha)).collect::<Vec<_>>(), [("Minha sala".to_string(), true), ("Bia".to_string(), false)]);
        let de_novo = Config::ler(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!((de_novo.salas, de_novo.recentes.len()), (c.salas, 0));
        assert!(Config::ler(&serde_json::to_string(&Config::default()).unwrap()).unwrap().salas.is_empty(), "quem chega agora escolhe a sala");
    }

    #[test]
    fn link_de_sala_fechada_diz_quem_a_criou() {
        let mut c = Config::default();
        let s = c.criar_sala("", "");
        let ana = "0123456789abcdef0123456789abcdef";
        let g = c.salas.iter_mut().find(|g| g.segredo == s).unwrap();
        (g.dono, g.regras.fechada) = (ana.into(), true);
        let l = c.link_de(1, &s);
        assert!(l.ends_with(&format!("#{s}&d={ana}")));
        let outro = Config::default();
        assert_eq!((outro.destino(&l, None).unwrap().dono, outro.destino(&format!("cyberspace://sala/{s}&d={ana}/"), None).unwrap().dono), (ana.into(), ana.into()));
        assert_eq!(outro.destino(&format!("{s}&d=<b>"), None).unwrap().dono, "");
        // O código muda também no link guardado de um amigo.
        let mut c = Config { salas: vec![Guardada { segredo: s.clone(), link: l, ..Default::default() }], ..Default::default() };
        c.trocar_codigo(&s, "k7m2p-9xq4t");
        assert!(c.salas[0].endereco().contains("#k7m2p-9xq4t&d="));
    }

    #[test]
    fn link_avisa_da_senha_mas_nao_a_leva() {
        let mut c = Config::default();
        let (livre, fechada) = (c.criar_sala("", ""), c.criar_sala(" Jogatina ", "abacate"));
        assert!(!pede_senha(&c.link_de(1, &livre)));
        let l = c.link_de(1, &fechada);
        assert!(pede_senha(&l) && !l.contains("abacate") && pede_senha(&format!("cyberstand://sala/{fechada}&senha/")));
        let d = c.destino(&l, None).unwrap();
        assert_eq!((d.segredo.as_str(), d.senha.as_str(), d.nome.as_str(), d.minha), (fechada.as_str(), "abacate", "Jogatina", true));
        assert_eq!(c.destino(&l, Some("outra")).unwrap().senha, "outra");
        assert_eq!(c.salas.iter().map(Guardada::titulo).collect::<Vec<_>>(), ["Jogatina", "Minha sala"]);
        let outro = Config::default().destino(&l, None).unwrap();
        assert!(outro.senha.is_empty() && !outro.minha);
    }
}
