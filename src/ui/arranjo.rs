//! Como as transmissões dividem a tela. No arranjo livre a tela é uma árvore de
//! cortes: cada corte tem dois lados, e cada ponta é uma transmissão.

use crate::palco;
use eframe::egui::{pos2, vec2, Rect};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug, Serialize, Deserialize)]
pub enum Modo {
    /// Todas do mesmo tamanho.
    #[default]
    Grade,
    /// Uma grande e as outras numa faixa.
    Destaque,
    /// A pessoa arrasta e redimensiona.
    Livre,
}

pub const VAO: f32 = 6.0;
/// Quem saiu guarda o lugar para quando voltar, até este tanto de gente.
const LUGARES: usize = 16;

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum No {
    /// O id muda quando a pessoa reabre o app; o nome acha o lugar dela.
    Folha { id: String, nome: String },
    Corte { lado_a_lado: bool, fracao: f32, a: Box<No>, b: Box<No> },
}

/// Uma divisória que se pode arrastar.
pub struct Divisoria {
    /// Lado tomado em cada corte até chegar nesta: falso é o primeiro.
    pub caminho: Vec<bool>,
    pub onde: Rect,
    /// Área que ela reparte.
    pub area: Rect,
    pub lado_a_lado: bool,
}

type Lugares = Vec<(String, Rect)>;

impl No {
    fn folha(id: &str, nome: &str) -> Self {
        Self::Folha { id: id.into(), nome: nome.into() }
    }

    fn folhas<'a>(&'a mut self, v: &mut Vec<(&'a mut String, &'a mut String)>) {
        match self {
            Self::Folha { id, nome } => v.push((id, nome)),
            Self::Corte { a, b, .. } => {
                a.folhas(v);
                b.folhas(v);
            }
        }
    }

    fn tem(&self, f: &dyn Fn(&str) -> bool) -> bool {
        match self {
            Self::Folha { id, .. } => f(id),
            Self::Corte { a, b, .. } => a.tem(f) || b.tem(f),
        }
    }

    /// Só quem está presente ocupa espaço.
    fn dividir(&self, area: Rect, presente: &dyn Fn(&str) -> bool, caminho: &mut Vec<bool>, l: &mut Lugares, d: &mut Vec<Divisoria>) {
        match self {
            Self::Folha { id, .. } => {
                if presente(id) {
                    l.push((id.clone(), area));
                }
            }
            Self::Corte { lado_a_lado, fracao, a, b } => {
                let mut descer = |no: &No, area, lado, l: &mut Lugares, d: &mut Vec<Divisoria>| {
                    caminho.push(lado);
                    no.dividir(area, presente, caminho, l, d);
                    caminho.pop();
                };
                match (a.tem(presente), b.tem(presente)) {
                    (true, true) => {
                        let (ra, onde, rb) = cortar(area, *lado_a_lado, *fracao);
                        descer(a, ra, false, l, d);
                        descer(b, rb, true, l, d);
                        d.push(Divisoria { caminho: caminho.clone(), onde, area, lado_a_lado: *lado_a_lado });
                    }
                    (true, false) => descer(a, area, false, l, d),
                    (false, true) => descer(b, area, true, l, d),
                    _ => {}
                }
            }
        }
    }

    fn repartir(&mut self, alvo: &str, novo: &No, lado: bool) -> bool {
        match self {
            Self::Folha { id, .. } if id == alvo => {
                *self = Self::Corte { lado_a_lado: lado, fracao: 0.5, a: Box::new(self.clone()), b: Box::new(novo.clone()) };
                true
            }
            Self::Folha { .. } => false,
            Self::Corte { a, b, .. } => a.repartir(alvo, novo, lado) || b.repartir(alvo, novo, lado),
        }
    }

    /// Tira uma ponta; o vizinho herda o espaço. `None` se não sobrou nada.
    fn sem(self, alvo: &str) -> Option<Self> {
        match self {
            Self::Folha { ref id, .. } if id == alvo => None,
            Self::Folha { .. } => Some(self),
            Self::Corte { lado_a_lado, fracao, a, b } => match (a.sem(alvo), b.sem(alvo)) {
                (Some(a), Some(b)) => Some(Self::Corte { lado_a_lado, fracao, a: Box::new(a), b: Box::new(b) }),
                (a, b) => a.or(b),
            },
        }
    }
}

fn cortar(r: Rect, lado_a_lado: bool, fracao: f32) -> (Rect, Rect, Rect) {
    let f = if fracao.is_finite() { fracao.clamp(0.1, 0.9) } else { 0.5 };
    if lado_a_lado {
        let x = r.left() + (r.width() - VAO).max(0.0) * f;
        (r.with_max_x(x), Rect::from_min_max(pos2(x, r.top()), pos2(x + VAO, r.bottom())), r.with_min_x(x + VAO))
    } else {
        let y = r.top() + (r.height() - VAO).max(0.0) * f;
        (r.with_max_y(y), Rect::from_min_max(pos2(r.left(), y), pos2(r.right(), y + VAO)), r.with_min_y(y + VAO))
    }
}

/// O arranjo que a pessoa montou.
#[derive(Clone, PartialEq, Default, Debug, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Livre(Option<No>);

impl Livre {
    /// Dá lugar a cada transmissão aberta: o de antes, se ela tinha um.
    pub fn acomodar(&mut self, vendo: &[(&str, &str)], area: Rect) {
        let aberta = |id: &str| vendo.iter().any(|v| v.0 == id);
        for (id, nome) in vendo {
            if self.0.as_ref().is_some_and(|n| n.tem(&|x| x == *id)) {
                continue;
            }
            let mut folhas = vec![];
            if let Some(n) = &mut self.0 {
                n.folhas(&mut folhas);
            }
            if let Some((i, _)) = folhas.into_iter().find(|(i, n)| n == nome && !aberta(i)) {
                *i = id.to_string();
                continue;
            }
            // O maior espaço cede a metade, cortado no sentido mais comprido.
            let maior = self.dividir(vendo, area).0.into_iter().max_by(|a, b| a.1.area().total_cmp(&b.1.area()));
            let novo = No::folha(id, nome);
            self.0 = Some(match (self.0.take(), maior) {
                (None, _) => novo,
                (Some(mut n), Some((alvo, r))) => {
                    n.repartir(&alvo, &novo, r.width() * 9.0 >= r.height() * 16.0);
                    n
                }
                (Some(n), None) => No::Corte { lado_a_lado: true, fracao: 0.5, a: Box::new(n), b: Box::new(novo) },
            });
        }
        let mut folhas = vec![];
        if let Some(n) = &mut self.0 {
            n.folhas(&mut folhas);
        }
        let sobra = folhas.len().saturating_sub(LUGARES);
        let sair: Vec<String> = folhas.into_iter().filter(|(i, _)| !aberta(i)).take(sobra).map(|(i, _)| i.clone()).collect();
        for id in sair {
            self.0 = self.0.take().and_then(|n| n.sem(&id));
        }
    }

    pub fn dividir(&self, vendo: &[(&str, &str)], area: Rect) -> (Lugares, Vec<Divisoria>) {
        let (mut l, mut d) = (vec![], vec![]);
        if let Some(n) = &self.0 {
            n.dividir(area, &|id| vendo.iter().any(|v| v.0 == id), &mut vec![], &mut l, &mut d);
        }
        (l, d)
    }

    pub fn trocar(&mut self, x: &str, y: &str) {
        let mut folhas = vec![];
        if let Some(n) = &mut self.0 {
            n.folhas(&mut folhas);
        }
        let i = folhas.iter().position(|f| f.0 == x);
        let k = folhas.iter().position(|f| f.0 == y);
        if let (Some(i), Some(k)) = (i, k) {
            if i != k {
                let (antes, depois) = folhas.split_at_mut(i.max(k));
                std::mem::swap(antes[i.min(k)].0, depois[0].0);
                std::mem::swap(antes[i.min(k)].1, depois[0].1);
            }
        }
    }

    pub fn ajustar(&mut self, caminho: &[bool], nova: f32) {
        let mut no = self.0.as_mut();
        for lado in caminho {
            no = match no {
                Some(No::Corte { a, b, .. }) => Some(if *lado { b } else { a }),
                _ => return,
            };
        }
        if let Some(No::Corte { fracao, .. }) = no {
            *fracao = nova.clamp(0.1, 0.9);
        }
    }
}

/// A primeira área é a grande. A faixa vai ao lado ou embaixo, onde a imagem
/// grande perde menos.
pub fn destaque(area: Rect, n: usize) -> Vec<Rect> {
    if n < 2 {
        return palco::grade(area, n, VAO);
    }
    let imagem = |r: Rect| r.width().min(r.height() * 16.0 / 9.0);
    let ao_lado = cortar(area, true, 0.8);
    let embaixo = cortar(area, false, 0.8);
    let lado = imagem(ao_lado.0) > imagem(embaixo.0);
    let (grande, _, faixa) = if lado { ao_lado } else { embaixo };
    // As pequenas não crescem além do formato de vídeo e ficam no centro.
    let (resto, vaos) = ((n - 1) as f32, (n - 2) as f32 * VAO);
    let cel = if lado {
        vec2(faixa.width(), ((faixa.height() - vaos) / resto).min(faixa.width() * 9.0 / 16.0))
    } else {
        vec2(((faixa.width() - vaos) / resto).min(faixa.height() * 16.0 / 9.0), faixa.height())
    };
    let passo = if lado { vec2(0.0, cel.y + VAO) } else { vec2(cel.x + VAO, 0.0) };
    let sobra = faixa.size() - cel - passo * (n - 2) as f32;
    let inicio = faixa.min + sobra.max(vec2(0.0, 0.0)) / 2.0;
    std::iter::once(grande).chain((0..n - 1).map(|i| Rect::from_min_size(inicio + passo * i as f32, cel))).collect()
}

#[cfg(test)]
mod testes {
    use super::*;

    fn area() -> Rect {
        Rect::from_min_size(pos2(10.0, 20.0), vec2(1280.0, 720.0))
    }
    fn livre(v: &[(&str, &str)]) -> Livre {
        let mut l = Livre::default();
        l.acomodar(v, area());
        l
    }
    fn onde(l: &Livre, v: &[(&str, &str)], id: &str) -> Rect {
        l.dividir(v, area()).0.into_iter().find(|x| x.0 == id).unwrap().1
    }
    const TRES: [(&str, &str); 3] = [("a", "Ana"), ("b", "Bia"), ("c", "Caio")];

    fn conferir(r: &[Rect], n: usize) {
        assert_eq!(r.len(), n);
        for (i, x) in r.iter().enumerate() {
            assert!(area().expand(0.1).contains_rect(*x) && x.width() > 20.0 && x.height() > 20.0, "{x:?}");
            assert!(r[..i].iter().all(|y| !y.shrink(0.1).intersects(x.shrink(0.1))), "{n}: sobrepostas");
        }
    }

    #[test]
    fn ninguem_se_sobrepoe_nem_sai_da_tela() {
        let ids: Vec<String> = (0..9).map(|i| i.to_string()).collect();
        for n in 1..=9 {
            conferir(&destaque(area(), n), n);
            let v: Vec<(&str, &str)> = ids[..n].iter().map(|i| (i.as_str(), i.as_str())).collect();
            let l = livre(&v);
            let (lugares, cortes) = l.dividir(&v, area());
            conferir(&lugares.iter().map(|x| x.1).collect::<Vec<_>>(), n);
            assert_eq!(cortes.len(), n - 1);
        }
        let d = destaque(area(), 3);
        assert!(d[0].area() > d[1].area() * 6.0 && d[1].size() == d[2].size());
    }

    #[test]
    fn trocar_e_redimensionar_ficam_guardados() {
        let mut l = livre(&TRES);
        let (a, c) = (onde(&l, &TRES, "a"), onde(&l, &TRES, "c"));
        l.trocar("a", "c");
        l.trocar("a", "a");
        l.trocar("a", "ninguém");
        assert_eq!((onde(&l, &TRES, "a"), onde(&l, &TRES, "c")), (c, a));
        for d in l.dividir(&TRES, area()).1 {
            l.ajustar(&d.caminho, 7.0);
        }
        l.ajustar(&[true, true, true, true], 0.5);
        conferir(&l.dividir(&TRES, area()).0.iter().map(|x| x.1).collect::<Vec<_>>(), 3);
        let volta: Livre = serde_json::from_str(&serde_json::to_string(&l).unwrap()).unwrap();
        assert_eq!(volta, l);
    }

    #[test]
    fn quem_volta_encontra_o_lugar_e_quem_sai_nao_deixa_buraco() {
        let mut l = livre(&TRES);
        let antes = onde(&l, &TRES, "b");
        let dois = [TRES[0], TRES[2]];
        l.acomodar(&dois, area());
        let soma: f32 = l.dividir(&dois, area()).0.iter().map(|x| x.1.area()).sum();
        assert!(soma > area().area() * 0.98, "o espaço dela foi para os outros");
        let nova = [TRES[0], ("b2", "Bia"), TRES[2]];
        l.acomodar(&nova, area());
        assert_eq!(onde(&l, &nova, "b2"), antes);
        // Muita gente passando não faz a lista crescer para sempre.
        for i in 0..60 {
            let id = format!("v{i}");
            l.acomodar(&[(&id, &id)], area());
        }
        let mut n = l.0.unwrap();
        let mut f = vec![];
        n.folhas(&mut f);
        assert_eq!(f.len(), LUGARES);
    }
}
