//! Os rabiscos de quem assiste, por cima da imagem de quem transmite.
//!
//! Quem desenha manda os pontos a quem transmite, que confere e repassa à sala:
//! é dele a tela, e dele a decisão de permitir. Cada um guarda e apaga os seus na
//! hora, sem esperar a volta. Os pontos vão em milésimos da imagem, então caem no
//! mesmo lugar em qualquer tamanho.

use crate::retrato::Cor;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// O lado da imagem, na conta dos pontos.
pub const CHEIO: f32 = 10_000.0;
/// Segundos até sumir, entre os quais se escolhe.
pub const PRAZOS: [u32; 5] = [3, 5, 10, 20, 30];
/// O tamanho da caneta se escolhe em pixels de uma tela de 1080 linhas.
pub const TAMANHOS: std::ops::RangeInclusive<u32> = 2..=40;
const SUMINDO: Duration = Duration::from_millis(600);
const POR_PESSOA: usize = 40;
const TODOS: usize = 160;
const PONTOS_POR_RISCO: usize = 3000;
const PONTOS_POR_VEZ: usize = 256;

pub type Ponto = [u16; 2];

/// Quem somos nós, nos riscos que guardamos.
pub const EU: &str = "";

#[derive(Clone, Debug)]
pub struct Risco {
    pub quem: String,
    pub n: u32,
    pub cor: Cor,
    /// Da altura da imagem, de 0 a `CHEIO`.
    pub grossura: u16,
    /// Pela posição no risco: os servidores entregam fora de ordem, e um pedaço
    /// que se perca vira uma linha reta.
    partes: BTreeMap<u32, Vec<Ponto>>,
    pub visto: Instant,
}

impl Risco {
    pub fn pontos(&self) -> impl Iterator<Item = Ponto> + '_ {
        self.partes.values().flatten().copied()
    }

    /// Se passa a menos de `raio` do ponto, com `proporcao` de largura por altura.
    pub fn perto(&self, p: [f32; 2], raio: f32, proporcao: f32) -> bool {
        let em = |q: Ponto| [q[0] as f32 * proporcao, q[1] as f32];
        let p = [p[0] * proporcao, p[1]];
        let v: Vec<_> = self.pontos().map(em).collect();
        let alcance = raio + self.grossura as f32 / 2.0;
        v.first().is_some_and(|a| distancia(p, *a, *a) < alcance) || v.windows(2).any(|s| distancia(p, s[0], s[1]) < alcance)
    }
}

/// Do ponto ao segmento.
fn distancia(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (d, q) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
    let n = d[0] * d[0] + d[1] * d[1];
    let t = if n > 0.0 { ((q[0] * d[0] + q[1] * d[1]) / n).clamp(0.0, 1.0) } else { 0.0 };
    (q[0] - d[0] * t).hypot(q[1] - d[1] * t)
}

/// Um pedaço de risco, como vai para a sala. Em `p` já vai o destinatário.
pub fn mensagem(n: u32, comeco: u32, cor: Cor, grossura: u16, pontos: &[Ponto]) -> Value {
    let [r, g, b] = cor;
    json!({"t": "risco", "r": n, "k": comeco, "c": format!("{r:02x}{g:02x}{b:02x}"), "g": grossura, "x": pontos.concat()})
}

#[derive(Clone, Debug)]
pub struct Quadro {
    pub riscos: Vec<Risco>,
    pub dura: Duration,
    /// Cresce a cada mudança.
    pub versao: u64,
}

pub type Lousa = Arc<Mutex<Quadro>>;

impl Default for Quadro {
    fn default() -> Self {
        Self { riscos: vec![], dura: Duration::from_secs(5), versao: 0 }
    }
}

impl Quadro {
    /// Guarda um pedaço vindo da sala, se fizer sentido.
    pub fn receber(&mut self, quem: &str, v: &Value) -> bool {
        let ate = |k: &str, max: u64| v[k].as_u64().filter(|x| *x <= max);
        let numeros = v["x"].as_array().filter(|p| p.len() % 2 == 0 && (2..=PONTOS_POR_VEZ * 2).contains(&p.len()));
        let (Some(n), Some(k), Some(g), Some(p), Some(cor)) = (ate("r", u32::MAX as u64), ate("k", PONTOS_POR_RISCO as u64), ate("g", 1000), numeros, v["c"].as_str().and_then(crate::retrato::ler_cor)) else { return false };
        let pontos: Vec<Ponto> = p.chunks(2).filter_map(|p| Some([p[0].as_u64().filter(|x| *x <= CHEIO as u64)? as u16, p[1].as_u64().filter(|x| *x <= CHEIO as u64)? as u16])).collect();
        pontos.len() * 2 == p.len() && self.riscar(quem, n as u32, k as u32, cor, (g as u16).max(5), pontos)
    }

    pub fn riscar(&mut self, quem: &str, n: u32, k: u32, cor: Cor, grossura: u16, pontos: Vec<Ponto>) -> bool {
        let i = self.riscos.iter().position(|r| r.quem == quem && r.n == n).unwrap_or_else(|| {
            let dele = self.riscos.iter().filter(|r| r.quem == quem).count();
            if dele >= POR_PESSOA || self.riscos.len() >= TODOS {
                // O mais antigo dá o lugar, de preferência o da mesma pessoa.
                let velho = self.riscos.iter().position(|r| dele == 0 || r.quem == quem).unwrap();
                self.riscos.remove(velho);
            }
            self.riscos.push(Risco { quem: quem.into(), n, cor, grossura, partes: BTreeMap::new(), visto: Instant::now() });
            self.riscos.len() - 1
        });
        let r = &mut self.riscos[i];
        if r.pontos().count() + pontos.len() > PONTOS_POR_RISCO {
            return false;
        }
        r.partes.insert(k, pontos);
        r.visto = Instant::now();
        self.versao += 1;
        true
    }

    /// Só os de `quem`: os da lista, ou todos se ela não veio.
    pub fn apagar(&mut self, quem: &str, v: &Value) {
        let quais = v["r"].as_array();
        self.manter(|r| r.quem != quem || quais.is_some_and(|q| !q.iter().any(|n| n.as_u64() == Some(r.n as u64))));
    }

    pub fn limpar(&mut self) {
        self.manter(|_| false);
    }

    fn manter(&mut self, f: impl FnMut(&Risco) -> bool) {
        let antes = self.riscos.len();
        self.riscos.retain(f);
        if self.riscos.len() != antes {
            self.versao += 1;
        }
    }

    /// Esquece os que já sumiram.
    pub fn caducar(&mut self) {
        let dura = self.dura;
        self.manter(|r| r.visto.elapsed() < dura);
    }

    /// Quanto do risco ainda se vê: some aos poucos no fim do prazo.
    pub fn forca(&self, r: &Risco) -> f32 {
        (self.dura.saturating_sub(r.visto.elapsed()).as_secs_f32() / SUMINDO.as_secs_f32()).min(1.0)
    }

    pub fn sumindo(&self) -> bool {
        self.riscos.iter().any(|r| self.forca(r) < 1.0)
    }
}

/// Um pedaço de tela em BGRA, com a cor já multiplicada pela transparência.
pub struct Tela<'a> {
    pub dados: &'a mut [u8],
    /// Onde ela começa, em pixels do que se transmite.
    pub origem: [i32; 2],
    pub largura: usize,
    pub altura: usize,
}

/// Esquerda, topo, largura e altura da imagem transmitida, em pixels.
pub type Lugar = [f32; 4];

/// Onde a imagem do vídeo cai sobre o que está sendo capturado. Se a janela mudou
/// de tamanho, o vídeo tem bordas que ela não tem.
pub fn encaixe(video: (u32, u32), alvo: Lugar) -> Lugar {
    let [x, y, l, a] = alvo;
    if video.0 == 0 || video.1 == 0 || l <= 0.0 || a <= 0.0 {
        return alvo;
    }
    let k = (l / video.0 as f32).max(a / video.1 as f32);
    let (vl, va) = (video.0 as f32 * k, video.1 as f32 * k);
    // Pares por exigência do vídeo; não são bordas.
    if (vl - l) * video.0 as f32 / vl < 3.0 && (va - a) * video.1 as f32 / va < 3.0 {
        return alvo;
    }
    [x + (l - vl) / 2.0, y + (a - va) / 2.0, vl, va]
}

fn no_lugar(r: &Risco, onde: Lugar) -> (Vec<[f32; 2]>, f32) {
    let v = r.pontos().map(|p| [onde[0] + p[0] as f32 / CHEIO * onde[2], onde[1] + p[1] as f32 / CHEIO * onde[3]]).collect();
    (v, (r.grossura as f32 / CHEIO * onde[3] / 2.0).max(1.0))
}

fn em_volta(pontos: &[[f32; 2]], raio: f32) -> [i32; 4] {
    let mut c = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for p in pontos {
        c = [c[0].min(p[0]), c[1].min(p[1]), c[2].max(p[0]), c[3].max(p[1])];
    }
    let m = raio + 1.5;
    [(c[0] - m).floor() as i32, (c[1] - m).floor() as i32, (c[2] + m).ceil() as i32, (c[3] + m).ceil() as i32]
}

pub fn cruzar(a: [i32; 4], b: [i32; 4]) -> Option<[i32; 4]> {
    let r = [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])];
    (r[0] < r[2] && r[1] < r[3]).then_some(r)
}

pub fn juntar(a: Option<[i32; 4]>, b: Option<[i32; 4]>) -> Option<[i32; 4]> {
    match (a, b) {
        (Some(a), Some(b)) => Some([a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]),
        (a, b) => a.or(b),
    }
}

impl Quadro {
    /// A menor caixa com todos os riscos, dentro de `limite`.
    pub fn caixa(&self, onde: Lugar, limite: [i32; 4]) -> Option<[i32; 4]> {
        self.riscos.iter().filter_map(|r| {
            let (v, raio) = no_lugar(r, onde);
            cruzar(em_volta(&v, raio), limite)
        }).fold(None, |a, b| juntar(a, Some(b)))
    }

    /// Desenha por cima do que houver na tela.
    pub fn pintar(&self, tela: &mut Tela, onde: Lugar) {
        let limite = [tela.origem[0], tela.origem[1], tela.origem[0] + tela.largura as i32, tela.origem[1] + tela.altura as i32];
        for r in &self.riscos {
            let (mut v, raio) = no_lugar(r, onde);
            let Some([x0, y0, x1, y1]) = cruzar(em_volta(&v, raio), limite) else { continue };
            // Quanto do risco cobre cada pixel. Um risco que passa duas vezes no
            // mesmo lugar, meio transparente, não pode ficar mais forte ali.
            let l = (x1 - x0) as usize;
            let mut cobre = vec![0u8; l * (y1 - y0) as usize];
            if v.len() == 1 {
                v.push(v[0]);
            }
            for s in v.windows(2) {
                let Some([a, b, c, d]) = cruzar(em_volta(s, raio), [x0, y0, x1, y1]) else { continue };
                for y in b..d {
                    let linha = &mut cobre[(y - y0) as usize * l..][..l];
                    for x in a..c {
                        let k = (raio + 0.5 - distancia([x as f32 + 0.5, y as f32 + 0.5], s[0], s[1])).clamp(0.0, 1.0);
                        let p = &mut linha[(x - x0) as usize];
                        *p = (*p).max((k * 255.0) as u8);
                    }
                }
            }
            let forca = self.forca(r);
            let [vermelho, verde, azul] = r.cor.map(|c| c as f32);
            for y in y0..y1 {
                let linha = &cobre[(y - y0) as usize * l..][..l];
                let destino = ((y - tela.origem[1]) as usize * tela.largura + (x0 - tela.origem[0]) as usize) * 4;
                for (c, p) in linha.iter().zip(tela.dados[destino..].chunks_exact_mut(4)) {
                    if *c > 0 {
                        let a = *c as f32 / 255.0 * forca;
                        for (p, novo) in p.iter_mut().zip([azul, verde, vermelho, 255.0]) {
                            *p = (novo * a + *p as f32 * (1.0 - a)).round() as u8;
                        }
                    }
                }
            }
        }
    }
}

/// Um risco de um lado a outro, para os testes da camada sobre a tela.
#[cfg(test)]
pub fn de_teste(cor: Cor) -> Lousa {
    let mut q = Quadro { dura: Duration::from_secs(60), ..Default::default() };
    q.riscar("ana", 1, 0, cor, 400, vec![[1000, 5000], [9000, 5000]]);
    Arc::new(Mutex::new(q))
}

#[cfg(test)]
mod testes {
    use super::*;

    const VERMELHO: Cor = [255, 0, 0];

    #[test]
    fn pedacos_fora_de_ordem_viram_o_mesmo_risco() {
        let mut q = Quadro::default();
        let partes = [vec![[0, 0], [10, 10]], vec![[20, 20]], vec![[30, 30], [40, 40]]];
        for (k, i) in [(0, 0), (3, 2), (2, 1), (2, 1)] {
            assert!(q.receber("ana", &mensagem(7, k, VERMELHO, 74, &partes[i])));
        }
        assert_eq!(q.riscos.len(), 1);
        assert_eq!(q.riscos[0].pontos().collect::<Vec<_>>(), partes.concat());
        assert_eq!((q.riscos[0].cor, q.riscos[0].grossura), (VERMELHO, 74));
    }

    #[test]
    fn o_que_vem_errado_ou_demais_nao_entra() {
        let mut q = Quadro::default();
        let certa = mensagem(1, 0, VERMELHO, 74, &[[1, 1]]);
        for (campo, valor) in [("x", json!([1])), ("x", json!([])), ("x", json!([1, 10_001])), ("x", json!([1, -1])), ("x", json!(vec![1; 514])), ("g", json!(1001)), ("c", json!("red")), ("k", json!(3001)), ("r", json!("x"))] {
            let mut v = certa.clone();
            v[campo] = valor;
            assert!(!q.receber("ana", &v), "{v}");
        }
        assert!(q.riscos.is_empty());
        for n in 0..100 {
            q.receber("ana", &mensagem(n, 0, VERMELHO, 74, &[[1, 1]]));
            q.receber("bia", &mensagem(0, n, VERMELHO, 74, &vec![[1, 1]; 256]));
        }
        assert_eq!(q.riscos.iter().filter(|r| r.quem == "ana").map(|r| r.n).collect::<Vec<_>>(), (60..100).collect::<Vec<_>>(), "ficam os mais novos");
        assert!(q.riscos.iter().find(|r| r.quem == "bia").unwrap().pontos().count() <= PONTOS_POR_RISCO);
    }

    #[test]
    fn cada_um_apaga_os_seus_e_todos_somem_no_prazo() {
        let mut q = Quadro::default();
        for quem in ["ana", "bia"] {
            for n in 1..=3 {
                q.receber(quem, &mensagem(n, 0, VERMELHO, 74, &[[1, 1]]));
            }
        }
        q.apagar("ana", &json!({"r": [2]}));
        assert_eq!(q.riscos.len(), 5);
        q.apagar("ana", &json!({}));
        assert!(q.riscos.iter().all(|r| r.quem == "bia") && q.riscos.len() == 3);
        q.riscos[0].visto -= Duration::from_millis(4700);
        q.riscos[1].visto -= Duration::from_secs(6);
        q.caducar();
        assert_eq!(q.riscos.len(), 2);
        assert!(q.sumindo() && (0.3..0.6).contains(&q.forca(&q.riscos[0])) && q.forca(&q.riscos[1]) == 1.0);
    }

    #[test]
    fn a_borracha_pega_o_risco_inteiro_e_so_o_que_toca() {
        let mut q = Quadro::default();
        q.receber("ana", &mensagem(1, 0, VERMELHO, 100, &[[1000, 5000], [9000, 5000]]));
        let r = &q.riscos[0];
        assert!(r.perto([5000.0, 5100.0], 100.0, 1.78));
        assert!(!r.perto([5000.0, 5400.0], 100.0, 1.78));
        assert!(!r.perto([9500.0, 5000.0], 100.0, 1.78));
    }

    #[test]
    fn pinta_no_lugar_certo_e_sem_acumular() {
        let q = de_teste(VERMELHO);
        let q = q.lock().unwrap();
        let onde = [100.0, 50.0, 200.0, 100.0];
        let c = q.caixa(onde, [0, 0, 1000, 1000]).unwrap();
        assert!(c[0] >= 115 && c[2] <= 285 && c[1] >= 95 && c[3] <= 105, "{c:?}");
        let (l, a) = (400usize, 200usize);
        let mut dados = vec![0; l * a * 4];
        q.pintar(&mut Tela { dados: &mut dados, origem: [0, 0], largura: l, altura: a }, onde);
        let em = |d: &[u8], x: usize, y: usize| <[u8; 4]>::try_from(&d[(y * l + x) * 4..][..4]).unwrap();
        assert_eq!(em(&dados, 200, 100), [0, 0, 255, 255]);
        assert_eq!(em(&dados, 200, 110), [0; 4]);
        assert_eq!(em(&dados, 110, 100), [0; 4]);
        // Numa tela que é só a caixa, o mesmo desenho.
        let (cl, ca) = ((c[2] - c[0]) as usize, (c[3] - c[1]) as usize);
        let mut so = vec![0; cl * ca * 4];
        q.pintar(&mut Tela { dados: &mut so, origem: [c[0], c[1]], largura: cl, altura: ca }, onde);
        for y in 0..ca {
            for x in 0..cl {
                assert_eq!(so[(y * cl + x) * 4..][..4], em(&dados, x + c[0] as usize, y + c[1] as usize));
            }
        }
        // Meio transparente, indo e voltando pelo mesmo caminho.
        let mut q = q.clone();
        q.riscar("ana", 1, 2, VERMELHO, 400, vec![[1000, 5000]]);
        q.riscos[0].visto -= q.dura - Duration::from_millis(300);
        dados.fill(0);
        q.pintar(&mut Tela { dados: &mut dados, origem: [0, 0], largura: l, altura: a }, onde);
        let p = em(&dados, 200, 100);
        assert!(p[2] == p[3] && (90..=135).contains(&p[3]), "{p:?}");
    }

    #[test]
    fn janela_que_mudou_de_tamanho_desconta_as_bordas_do_video() {
        assert_eq!(encaixe((1920, 1080), [10.0, 20.0, 1280.0, 720.0]), [10.0, 20.0, 1280.0, 720.0]);
        assert_eq!(encaixe((1366, 768), [0.0, 0.0, 1367.0, 769.0]), [0.0, 0.0, 1367.0, 769.0]);
        // Vídeo largo de uma janela que ficou quadrada: sobra dos lados.
        assert_eq!(encaixe((200, 100), [0.0, 0.0, 100.0, 100.0]), [-50.0, 0.0, 200.0, 100.0]);
        assert_eq!(encaixe((0, 0), [0.0, 0.0, 100.0, 100.0]), [0.0, 0.0, 100.0, 100.0]);
    }
}
