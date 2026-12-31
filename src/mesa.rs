//! A mesa de quem transmite: o que vai no som, com volume e medidor por fonte, a
//! pausa e a câmera no canto. Cada fonte de som enche a própria fila e um só
//! relógio as soma, então mudar qualquer coisa não interrompe a transmissão.

use crate::{
    aba,
    canto::Canto,
    plataforma::{self, Janela},
};
use gst::prelude::*;
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

/// Amostras estéreo por bloco: 10 ms, o mesmo do Opus.
pub const BLOCO: usize = 480;
type Amostra = [f32; 2];

/// Uma fonte de som. O texto é o identificador do aparelho no sistema; vazio é
/// o padrão, que acompanha a escolha feita nos ajustes do computador.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Fonte {
    /// A janela, tela ou aba transmitida.
    Escolhida,
    Programa(u32),
    Aparelho(String),
    Microfone(String),
}

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum Modo {
    /// Só o que está sendo transmitido.
    #[default]
    Escolhida,
    /// O transmitido e outros programas, marcados um a um.
    Programas,
    /// Tudo que sai por um aparelho.
    Aparelho,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Programa {
    pub pid: u32,
    pub nome: String,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Aparelho {
    pub id: String,
    pub nome: String,
}

/// O que há para escolher neste momento.
#[derive(Clone, Default, Debug)]
pub struct Oferta {
    pub programas: Vec<Programa>,
    pub saidas: Vec<Aparelho>,
    pub microfones: Vec<Aparelho>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Escolhas {
    pub modo: Modo,
    /// No modo de programas, se o que é transmitido também entra.
    pub com_escolhida: bool,
    pub programas: Vec<Programa>,
    pub saida: String,
    pub microfone: String,
    /// Nunca começa ligado, e volta a desligar quando a transmissão para.
    pub mic_ligado: bool,
    pub mic_mudo: bool,
}

impl Default for Escolhas {
    fn default() -> Self {
        Self { modo: Modo::Escolhida, com_escolhida: true, programas: vec![], saida: String::new(), microfone: String::new(), mic_ligado: false, mic_mudo: false }
    }
}

impl Escolhas {
    fn fontes(&self, j: &Janela) -> Vec<Fonte> {
        let mut v = vec![];
        match self.modo {
            Modo::Aparelho => v.push(Fonte::Aparelho(self.saida.clone())),
            modo => {
                if tem_som_proprio(j) && (modo == Modo::Escolhida || (self.com_escolhida && j.tela().is_none())) {
                    v.push(Fonte::Escolhida);
                }
                if modo == Modo::Programas {
                    v.extend(self.programas.iter().map(|p| Fonte::Programa(p.pid)));
                }
            }
        }
        if self.mic_ligado {
            v.push(Fonte::Microfone(self.microfone.clone()));
        }
        v
    }
}

/// Uma câmera não tem som próprio, e nem toda janela diz de que programa é.
fn tem_som_proprio(j: &Janela) -> bool {
    j.id == plataforma::TESTE || (!j.e_camera() && (j.tela().is_some() || j.pid != 0))
}

#[derive(Default)]
struct Fila {
    som: VecDeque<Amostra>,
    /// Falso enquanto junta som suficiente para não falhar.
    tocando: bool,
    maior_bloco: usize,
    menor_sobra: usize,
    voltas: u32,
    correcao: isize,
    ganho: f32,
    /// O que saiu por último, para o som se apagar em vez de ser cortado.
    ultima: Amostra,
    /// Energia recente de cada lado, para reconhecer microfone num lado só.
    energia: Amostra,
}

/// Fila de uma fonte. Quem captura empurra; o misturador retira.
pub struct Canal {
    fonte: Fonte,
    /// Janela de onde vem o som, para saber se ainda serve depois de trocar.
    janela: String,
    fila: Mutex<Fila>,
    volume: AtomicU32,
    nivel: AtomicU32,
    parar: AtomicBool,
    problema: Mutex<Option<String>>,
}

impl Canal {
    fn novo(fonte: Fonte, janela: &str, volume: f32) -> Arc<Self> {
        Arc::new(Self {
            fonte,
            janela: janela.into(),
            fila: Mutex::new(Fila { menor_sobra: usize::MAX, ..Default::default() }),
            volume: AtomicU32::new(volume.to_bits()),
            nivel: AtomicU32::new(0),
            parar: AtomicBool::new(false),
            problema: Mutex::new(None),
        })
    }

    #[cfg(test)]
    pub fn de_teste() -> Arc<Self> {
        Self::novo(Fonte::Escolhida, plataforma::TESTE, 1.0)
    }

    #[cfg(test)]
    pub fn parar(&self) {
        self.parar.store(true, Ordering::Relaxed);
    }

    pub fn parou(&self) -> bool {
        self.parar.load(Ordering::Relaxed)
    }

    /// `None` quando a captura voltou a funcionar.
    pub fn problema(&self, p: Option<String>) {
        let mut atual = self.problema.lock().unwrap();
        if *atual != p {
            if let Some(p) = &p {
                crate::anotar!("som de {:?}: {p}", self.fonte);
            }
            *atual = p;
        }
    }

    /// Som em F32LE estéreo a 48 kHz.
    pub fn empurrar(&self, bytes: &[u8]) {
        let f = |b: &[u8]| {
            let v = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
            if v.is_finite() { v } else { 0.0 }
        };
        let mut q = self.fila.lock().unwrap();
        q.maior_bloco = q.maior_bloco.max((bytes.len() / 8).min(BLOCO * 20));
        if matches!(self.fonte, Fonte::Microfone(_)) {
            // Voz no meio, mesmo numa interface em que ela só entra num lado.
            let mut soma = [0f32; 2];
            for b in bytes.chunks_exact(8) {
                (soma[0], soma[1]) = (soma[0] + f(b).powi(2), soma[1] + f(&b[4..]).powi(2));
            }
            (0..2).for_each(|i| q.energia[i] = q.energia[i] * 0.95 + soma[i]);
            let [e, d] = q.energia;
            let peso = if d < e * 1e-3 { [1.0, 0.0] } else if e < d * 1e-3 { [0.0, 1.0] } else { [0.5, 0.5] };
            q.som.extend(bytes.chunks_exact(8).map(|b| [f(b) * peso[0] + f(&b[4..]) * peso[1]; 2]));
        } else {
            q.som.extend(bytes.chunks_exact(8).map(|b| [f(b), f(&b[4..])]));
        }
        // Só acontece se ninguém estiver retirando.
        let sobra = q.som.len().saturating_sub(48_000 / 2);
        q.som.drain(..sobra);
    }

    /// Soma um bloco em `saida`. O relógio da placa de som nunca é igual ao
    /// nosso: em vez de deixar a fila crescer ou secar, o bloco usa uma amostra
    /// a mais ou a menos, o que não se ouve.
    fn somar(&self, saida: &mut [Amostra; BLOCO]) {
        let alvo = f32::from_bits(self.volume.load(Ordering::Relaxed));
        let mut q = self.fila.lock().unwrap();
        if !q.tocando {
            q.tocando = q.som.len() >= q.maior_bloco + BLOCO / 2 && !q.som.is_empty();
            if !q.tocando {
                apagar(&mut q.ultima, saida);
                self.medir(0.0);
                return;
            }
            q.ganho = 0.0;
        }
        let usar = (BLOCO as isize + q.correcao) as usize;
        let tem = q.som.len().min(usar);
        let secou = tem < usar;
        let de = q.ganho;
        let mut pico = 0f32;
        for (i, s) in saida.iter_mut().enumerate() {
            let pos = i as f32 * usar as f32 / BLOCO as f32;
            let n = pos as usize;
            if n >= tem {
                break;
            }
            let (a, b, t) = (q.som[n], q.som[(n + 1).min(q.som.len() - 1)], pos.fract());
            // Sem degraus: o volume anda ao longo do bloco.
            let g = de + (alvo - de) * i as f32 / BLOCO as f32;
            for l in 0..2 {
                let v = (a[l] + (b[l] - a[l]) * t) * g;
                pico = pico.max(v.abs());
                s[l] += v;
                q.ultima[l] = v;
            }
        }
        q.som.drain(..tem);
        q.ganho = alvo;
        self.medir(pico);
        if secou {
            let resto = (tem * BLOCO).div_ceil(usar);
            apagar(&mut q.ultima, &mut saida[resto..]);
            (q.tocando, q.correcao, q.voltas, q.menor_sobra) = (false, 0, 0, usize::MAX);
            return;
        }
        q.menor_sobra = q.menor_sobra.min(q.som.len());
        q.voltas += 1;
        if q.voltas == 100 {
            q.correcao = match q.menor_sobra {
                s if s > BLOCO => 1,
                s if s < BLOCO / 5 => -1,
                _ => 0,
            };
            // Um atraso grande, como o de um travamento, não se corrige aos poucos.
            if q.menor_sobra > BLOCO * 6 {
                let fora = q.menor_sobra - BLOCO / 2;
                q.som.drain(..fora);
                q.ganho = 0.0;
            }
            (q.voltas, q.menor_sobra) = (0, usize::MAX);
        }
    }

    /// O medidor sobe na hora e desce devagar, para dar tempo de ler.
    fn medir(&self, pico: f32) {
        let antes = f32::from_bits(self.nivel.load(Ordering::Relaxed));
        self.nivel.store(pico.max(antes * 0.96).to_bits(), Ordering::Relaxed);
    }
}

/// Leva a zero o que estava tocando, em 5 ms.
fn apagar(ultima: &mut Amostra, saida: &mut [Amostra]) {
    for s in saida {
        for l in 0..2 {
            ultima[l] *= 0.97;
            s[l] += ultima[l];
        }
    }
}

#[derive(Default)]
struct Estado {
    escolhas: Escolhas,
    volumes: HashMap<Fonte, f32>,
    no_ar: Option<Janela>,
    canais: Vec<Arc<Canal>>,
}

/// Como uma fonte está, para a tela.
#[derive(Clone, Default, Debug)]
pub struct Leitura {
    pub nivel: f32,
    pub problema: Option<String>,
}

#[derive(Default)]
pub struct Mesa {
    estado: Mutex<Estado>,
    pausada: AtomicBool,
    pub canto: Canto,
}

impl Mesa {
    pub fn escolhas(&self) -> Escolhas {
        self.estado.lock().unwrap().escolhas.clone()
    }

    /// Muda as escolhas; vale na hora se estivermos no ar.
    pub fn mudar(&self, f: impl FnOnce(&mut Escolhas)) {
        let mut e = self.estado.lock().unwrap();
        f(&mut e.escolhas);
        acertar(&mut e);
    }

    pub fn volume(&self, f: &Fonte) -> f32 {
        self.estado.lock().unwrap().volumes.get(f).copied().unwrap_or(1.0)
    }

    pub fn mudar_volume(&self, f: &Fonte, v: f32) {
        let mut e = self.estado.lock().unwrap();
        e.volumes.insert(f.clone(), v.clamp(0.0, 2.0));
        acertar(&mut e);
    }

    pub fn ler(&self, f: &Fonte) -> Option<Leitura> {
        let e = self.estado.lock().unwrap();
        let c = e.canais.iter().find(|c| c.fonte == *f)?;
        let problema = c.problema.lock().unwrap().clone();
        Some(Leitura { nivel: f32::from_bits(c.nivel.load(Ordering::Relaxed)), problema })
    }

    pub fn tem_som(&self) -> bool {
        !self.estado.lock().unwrap().canais.is_empty()
    }

    /// `None` com o microfone desligado; senão, se ele está mudo.
    pub fn microfone(&self) -> Option<bool> {
        let e = self.estado.lock().unwrap();
        (e.escolhas.mic_ligado && e.no_ar.is_some()).then_some(e.escolhas.mic_mudo)
    }

    pub fn pausada(&self) -> bool {
        self.pausada.load(Ordering::Relaxed)
    }

    pub fn pausar(&self, sim: bool) {
        self.pausada.store(sim, Ordering::Relaxed);
    }

    /// Passa a transmitir `j`. As fontes que continuam valendo não são reabertas.
    pub fn no_ar(&self, j: &Janela) {
        let mut e = self.estado.lock().unwrap();
        e.no_ar = Some(j.clone());
        acertar(&mut e);
    }

    /// Fecha todas as fontes. Microfone, câmera e pausa não passam de uma
    /// transmissão para outra.
    pub fn fora_do_ar(&self) {
        let mut e = self.estado.lock().unwrap();
        e.no_ar = None;
        (e.escolhas.mic_ligado, e.escolhas.mic_mudo) = (false, false);
        acertar(&mut e);
        drop(e);
        self.pausar(false);
        self.canto.desligar();
    }

    /// Troca só o som do que é transmitido, como ao escolher outra aba.
    pub fn refazer_escolhida(&self) {
        let mut e = self.estado.lock().unwrap();
        e.canais.retain(|c| {
            let fica = c.fonte != Fonte::Escolhida;
            c.parar.store(!fica, Ordering::Relaxed);
            fica
        });
        acertar(&mut e);
    }

    pub(crate) fn bloco(&self, limite: &mut Limite) -> Option<Vec<u8>> {
        let canais = self.estado.lock().unwrap().canais.clone();
        if canais.is_empty() {
            return None;
        }
        let mut s = [[0f32; 2]; BLOCO];
        canais.iter().for_each(|c| c.somar(&mut s));
        limite.aplicar(&mut s, self.pausada());
        Some(s.iter().flatten().flat_map(|v| v.to_le_bytes()).collect())
    }

    /// Alimenta `saida` com um bloco a cada 10 ms até `parar`.
    pub fn misturar(self: &Arc<Self>, saida: gst_app::AppSrc, parar: Arc<AtomicBool>) -> std::io::Result<()> {
        const PASSO: Duration = Duration::from_millis(10);
        let mesa = self.clone();
        std::thread::Builder::new().name("mesa".into()).spawn(move || {
            plataforma::pressa();
            // O tempo do pipeline só existe depois que ele começa.
            let base = loop {
                if parar.load(Ordering::Relaxed) {
                    return;
                }
                match saida.current_running_time() {
                    Some(t) => break t,
                    None => std::thread::sleep(Duration::from_millis(5)),
                }
            };
            let (inicio, mut n, mut limite) = (Instant::now(), 0u32, Limite::default());
            while !parar.load(Ordering::Relaxed) {
                let atraso = inicio.elapsed().saturating_sub(PASSO * n);
                if atraso > Duration::from_millis(250) {
                    // O computador dormiu ou travou: segue do agora.
                    n += (atraso.as_millis() / PASSO.as_millis()) as u32;
                }
                std::thread::sleep((inicio + PASSO * n).saturating_duration_since(Instant::now()));
                if let Some(b) = mesa.bloco(&mut limite) {
                    let mut b = gst::Buffer::from_mut_slice(b);
                    let r = b.get_mut().unwrap();
                    let passo = gst::ClockTime::from_mseconds(10);
                    r.set_pts(base + passo * n as u64);
                    r.set_duration(passo);
                    let _ = saida.push_buffer(b);
                }
                n += 1;
            }
        })?;
        Ok(())
    }
}

impl Drop for Mesa {
    fn drop(&mut self) {
        self.fora_do_ar();
    }
}

/// Impede que a soma passe do máximo e distorça. Baixa na hora e volta devagar.
pub(crate) struct Limite {
    ganho: f32,
    /// Vai a zero na pausa.
    geral: f32,
}

impl Default for Limite {
    fn default() -> Self {
        Self { ganho: 1.0, geral: 1.0 }
    }
}

impl Limite {
    fn aplicar(&mut self, s: &mut [Amostra; BLOCO], pausada: bool) {
        let pico = s.iter().flatten().fold(0f32, |m, v| m.max(v.abs()));
        let cabe = if pico > 1.0 { 1.0 / pico } else { 1.0 };
        let (g0, p0) = (self.ganho, self.geral);
        self.ganho = cabe.min(g0 + 0.01);
        self.geral = if pausada { 0.0 } else { 1.0 };
        for (i, a) in s.iter_mut().enumerate() {
            let t = (i as f32 / 96.0).min(1.0);
            let g = (g0 + (self.ganho - g0) * t) * (p0 + (self.geral - p0) * (i as f32 / BLOCO as f32));
            for v in a {
                *v = (*v * g).clamp(-1.0, 1.0);
            }
        }
    }
}

/// Abre o que falta, fecha o que sobra e atualiza os volumes.
fn acertar(e: &mut Estado) {
    let Some(j) = e.no_ar.clone() else {
        e.canais.drain(..).for_each(|c| c.parar.store(true, Ordering::Relaxed));
        return;
    };
    let quer = e.escolhas.fontes(&j);
    e.canais.retain(|c| {
        let fica = quer.contains(&c.fonte) && (c.fonte != Fonte::Escolhida || c.janela == j.id);
        if !fica {
            c.parar.store(true, Ordering::Relaxed);
        }
        fica
    });
    for f in quer {
        let volume = match f {
            Fonte::Microfone(_) if e.escolhas.mic_mudo => 0.0,
            _ => e.volumes.get(&f).copied().unwrap_or(1.0),
        };
        if let Some(c) = e.canais.iter().find(|c| c.fonte == f) {
            c.volume.store(volume.to_bits(), Ordering::Relaxed);
            continue;
        }
        let c = Canal::novo(f, &j.id, volume);
        e.canais.push(c.clone());
        let j = j.clone();
        // Abrir um aparelho pode demorar; a tela não espera.
        std::thread::spawn(move || {
            if let Err(e) = abrir(&j, &c) {
                c.problema(Some(format!("{e:#}")));
            }
        });
    }
}

fn abrir(j: &Janela, c: &Arc<Canal>) -> anyhow::Result<()> {
    let teste = j.id == plataforma::TESTE;
    match &c.fonte {
        Fonte::Escolhida if aba::vale_para(j) || (teste && aba::LIGADO.load(Ordering::Relaxed)) => aba::captar(j, c.clone()),
        Fonte::Escolhida if teste => {
            tom_de_teste(c.clone(), 440.0);
            Ok(())
        }
        // Sem aparelho de verdade: serve aos testes, que não podem ouvir ninguém.
        Fonte::Microfone(id) if id == plataforma::TESTE => {
            tom_de_teste(c.clone(), 1000.0);
            Ok(())
        }
        f => plataforma::captar(f, j, c.clone()),
    }
}

/// Tom baixo em blocos de 256 amostras com atraso irregular, como numa placa de
/// som real. Um relógio perfeito esconderia defeitos de cadência.
fn tom_de_teste(c: Arc<Canal>, hertz: f32) {
    const N: u64 = 256;
    let inicio = Instant::now();
    for n in 0u64.. {
        let atraso = Duration::from_micros(rand::random::<u64>() % 4000);
        let hora = inicio + Duration::from_nanos(n * N * 1_000_000_000 / 48_000) + atraso;
        std::thread::sleep(hora.saturating_duration_since(Instant::now()));
        if c.parou() {
            break;
        }
        let v: Vec<u8> = (0..N)
            .flat_map(|i| {
                let v = (((n * N + i) % 48_000) as f32 / 48_000.0 * hertz * std::f32::consts::TAU).sin() * 0.05;
                [v.to_le_bytes(), v.to_le_bytes()]
            })
            .flatten()
            .collect();
        c.empurrar(&v);
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn som(v: impl IntoIterator<Item = Amostra>) -> Vec<u8> {
        v.into_iter().flatten().flat_map(f32::to_le_bytes).collect()
    }

    fn tom(de: usize, n: usize, volume: f32) -> Vec<u8> {
        som((de..de + n).map(|i| [(i as f64 * 0.05).sin() as f32 * volume; 2]))
    }

    fn canal(f: Fonte) -> Arc<Canal> {
        Canal::novo(f, "", 1.0)
    }

    /// Placas de som 0,1% mais rápidas ou lentas, por dois minutos: sem falhas,
    /// sem saltos e sem acumular atraso.
    #[test]
    fn relogios_diferentes_nao_falham_nem_atrasam() {
        for (bloco, desvio) in [(256, 1.001), (1024, 0.999), (480, 1.0), (2048, 1.001)] {
            let c = canal(Fonte::Escolhida);
            let (mut entrou, mut anterior, mut maior_salto) = (0usize, 0f32, 0f32);
            let (mut falhas, mut comecou) = (0, false);
            for n in 0..12_000usize {
                while (entrou + bloco) as f64 <= n as f64 * 480.0 * desvio {
                    c.empurrar(&tom(entrou, bloco, 0.5));
                    entrou += bloco;
                }
                let mut s = [[0.0; 2]; BLOCO];
                c.somar(&mut s);
                let tocando = c.fila.lock().unwrap().tocando;
                comecou |= tocando;
                falhas += (comecou && !tocando) as u32;
                for a in s {
                    maior_salto = maior_salto.max((a[0] - anterior).abs());
                    anterior = a[0];
                }
            }
            let fila = c.fila.lock().unwrap().som.len();
            assert_eq!(falhas, 0, "bloco {bloco}, desvio {desvio}");
            assert!(maior_salto < 0.03, "salto de {maior_salto} com bloco {bloco}");
            assert!(fila < bloco + BLOCO * 3, "{fila} amostras de atraso com bloco {bloco}");
        }
    }

    #[test]
    fn fonte_que_para_e_volta_nao_estala() {
        let c = canal(Fonte::Escolhida);
        let mut tudo = vec![];
        for n in 0..60 {
            if !(20..40).contains(&n) {
                c.empurrar(&som([[0.5; 2]; BLOCO]));
            }
            let mut s = [[0.0; 2]; BLOCO];
            c.somar(&mut s);
            tudo.extend(s.map(|a| a[0]));
        }
        let salto = tudo.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
        assert!(salto < 0.02, "salto de {salto}");
        assert!(tudo[30 * BLOCO].abs() < 1e-6 && tudo[58 * BLOCO] > 0.49);
    }

    #[test]
    fn soma_alta_nao_distorce_e_pausa_cala() {
        let mut l = Limite::default();
        let onda = |k: f32| std::array::from_fn(|i| [(i as f32 * 0.05).sin() * k; 2]);
        let mut s = onda(0.9);
        l.aplicar(&mut s, false);
        assert_eq!(s, onda(0.9), "o que já cabe passa intacto");
        for _ in 0..3 {
            s = onda(1.8);
            l.aplicar(&mut s, false);
        }
        let cortadas = s.iter().filter(|a| a[0].abs() >= 0.9999).count();
        assert!(cortadas < 12, "{cortadas} amostras no teto: seria distorção");
        l.aplicar(&mut onda(0.5), true);
        s = onda(0.5);
        l.aplicar(&mut s, true);
        assert!(s.iter().flatten().all(|v| *v == 0.0));
    }

    #[test]
    fn voz_de_um_lado_so_vai_para_os_dois() {
        for (entra, sai) in [([0.4, 0.0], 0.4), ([0.0, 0.4], 0.4), ([0.4, 0.4], 0.4)] {
            let c = canal(Fonte::Microfone(String::new()));
            (0..4).for_each(|_| c.empurrar(&som([entra; BLOCO])));
            let mut s = [[0.0; 2]; BLOCO];
            c.somar(&mut s);
            c.somar(&mut s);
            let [e, d] = s[BLOCO - 1];
            assert!(e == d && e > sai * 0.99, "{entra:?} virou {e} e {d}");
        }
    }

    #[test]
    fn o_que_entra_no_som_de_cada_transmissao() {
        let jogo = Janela { id: "1".into(), pid: 7, ..Default::default() };
        let camera = Janela { id: "camera:x".into(), ..Default::default() };
        let tela = Janela::de_tela("1", "Tela".into(), 1, 1);
        let mut e = Escolhas::default();
        assert_eq!(e.fontes(&jogo), [Fonte::Escolhida]);
        assert!(e.fontes(&camera).is_empty());
        e.mic_ligado = true;
        assert_eq!(e.fontes(&camera), [Fonte::Microfone("".into())]);
        e.mic_ligado = false;
        (e.modo, e.programas) = (Modo::Programas, vec![Programa { pid: 9, nome: "Música".into() }]);
        assert_eq!(e.fontes(&jogo), [Fonte::Escolhida, Fonte::Programa(9)]);
        // O som da tela já tem o de todos os programas: somá-los dobraria.
        assert_eq!(e.fontes(&tela), [Fonte::Programa(9)]);
        e.modo = Modo::Aparelho;
        assert_eq!(e.fontes(&jogo), [Fonte::Aparelho("".into())]);
    }

    #[test]
    fn microfone_nao_passa_para_a_proxima_transmissao() {
        let m = Mesa::default();
        m.mudar(|e| (e.mic_ligado, e.microfone) = (true, plataforma::TESTE.into()));
        assert!(!m.tem_som() && m.microfone().is_none(), "fora do ar nada é aberto");
        m.no_ar(&Janela::de_teste());
        assert_eq!(m.microfone(), Some(false));
        std::thread::sleep(Duration::from_millis(150));
        let mut l = Limite::default();
        (0..8).for_each(|_| drop(m.bloco(&mut l)));
        let mic = Fonte::Microfone(plataforma::TESTE.into());
        assert!(m.ler(&mic).unwrap().nivel > 0.01);
        m.mudar(|e| e.mic_mudo = true);
        m.pausar(true);
        m.fora_do_ar();
        assert!(!m.tem_som() && !m.escolhas().mic_ligado && !m.pausada());
    }

    /// Carimbos irregulares fazem o navegador esticar e cortar o som.
    #[test]
    fn audio_sai_em_cadencia_regular() {
        gst::init().unwrap();
        let (mesa, parar) = (Arc::new(Mesa::default()), Arc::new(AtomicBool::new(false)));
        mesa.no_ar(&Janela::de_teste());
        let p = gst::Pipeline::new();
        let bin = gst::parse::bin_from_description(&format!("{} ! {}", plataforma::SOM, plataforma::OPUS), true).unwrap();
        let saida = gst_app::AppSink::builder().sync(false).build();
        p.add_many([bin.upcast_ref::<gst::Element>(), saida.upcast_ref()]).unwrap();
        bin.link(&saida).unwrap();
        mesa.misturar(bin.by_name("som").unwrap().downcast().unwrap(), parar.clone()).unwrap();
        p.set_state(gst::State::Playing).unwrap();
        let pts: Vec<_> = (0..150).map(|_| saida.pull_sample().unwrap().buffer().unwrap().pts().unwrap().nseconds() as i64).collect();
        parar.store(true, Ordering::Relaxed);
        p.set_state(gst::State::Null).unwrap();
        // O primeiro intervalo é mais curto: o Opus desconta a própria partida.
        let irregulares: Vec<_> = pts[1..].windows(2).map(|w| w[1] - w[0]).filter(|d| (d - 10_000_000).abs() > 1_000).collect();
        assert!(irregulares.is_empty(), "{irregulares:?}");
    }
}
