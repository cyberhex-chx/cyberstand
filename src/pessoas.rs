//! Quem a pessoa conhece, quem ela não quer ver e quem pode assistir a ela.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Relacao {
    Amiga,
    Bloqueada,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Conhecida {
    /// A pessoa ou, de quem usa uma versão 1.x, a cópia do app dela (`chave_de`).
    pub chave: String,
    /// Como ela se chamava quando foi guardada.
    pub nome: String,
    pub relacao: Relacao,
}

/// O volume que demos a uma transmissão de alguém.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Volume {
    /// A mesma de `Conhecida`.
    pub chave: String,
    pub app: String,
    pub volume: f64,
}

/// Bem mais do que se assiste em meses; passou disso, sai o que há mais tempo não muda.
const VOLUMES: usize = 300;

/// O mais recente fica na frente.
pub fn guardar_volume(v: &mut Vec<Volume>, chave: &str, app: &str, volume: f64) {
    if chave.is_empty() {
        return;
    }
    v.retain(|x| x.chave != chave || x.app != app);
    v.insert(0, Volume { chave: chave.into(), app: app.into(), volume: volume.clamp(0.0, 3.0) });
    v.truncate(VOLUMES);
}

/// Quem começa a transmitir algo que nunca ouvimos vem no último volume que demos a
/// ela. Já uma troca de janela só muda o volume se o desse app estiver guardado.
pub fn volume_guardado(v: &[Volume], chave: &str, app: &str, chegando: bool) -> Option<f64> {
    let mut dela = v.iter().filter(|x| !chave.is_empty() && x.chave == chave);
    dela.clone().find(|x| x.app == app).or_else(|| dela.next().filter(|_| chegando)).map(|x| x.volume.clamp(0.0, 3.0))
}

/// Quem pode assistir às nossas transmissões, em qualquer sala.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QuemVe {
    #[default]
    Todos,
    /// Amigos entram direto; os outros esperam a resposta.
    Perguntar,
    Amigos,
}

impl QuemVe {
    pub const TODAS: [(Self, &'static str); 3] = [(Self::Todos, "Todos da sala"), (Self::Perguntar, "Perguntar antes"), (Self::Amigos, "Só amigos")];
}

/// Quem entra numa sala. Só quem a criou muda; a versão mais nova vale.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Regras {
    pub v: u64,
    /// Só entra quem foi aprovado.
    pub fechada: bool,
    pub dentro: Vec<String>,
}

/// Aprovadas numa sala.
pub const DENTRO_MAX: usize = 300;

impl Regras {
    pub fn mudar(&mut self, agora: u64) {
        self.v = agora.max(self.v + 1);
    }

    pub fn aprovar(&mut self, pessoa: &str, agora: u64) {
        if !self.dentro.iter().any(|p| p == pessoa) {
            if self.dentro.len() >= DENTRO_MAX {
                self.dentro.remove(0);
            }
            self.dentro.push(pessoa.into());
            self.mudar(agora);
        }
    }

    pub fn deixa(&self, pessoa: &str, dono: &str) -> bool {
        !self.fechada || (!pessoa.is_empty() && (pessoa == dono || self.dentro.iter().any(|p| p == pessoa)))
    }
}

/// Como se guarda alguém: pela identidade ou, sem ela, pela cópia do app, que numa
/// mesma sala é sempre igual. Vazia se não há como reconhecê-la depois.
pub fn chave_de(pessoa: &str, copia: &str) -> String {
    match (pessoa, copia) {
        ("", "") => String::new(),
        ("", c) => format!("c:{c}"),
        (p, _) => p.into(),
    }
}

pub fn relacao(v: &[Conhecida], chave: &str) -> Option<Relacao> {
    v.iter().find(|c| !chave.is_empty() && c.chave == chave).map(|c| c.relacao)
}

/// `None` esquece a pessoa.
pub fn guardar(v: &mut Vec<Conhecida>, chave: &str, nome: &str, r: Option<Relacao>) {
    v.retain(|c| c.chave != chave);
    if let Some(relacao) = r.filter(|_| !chave.is_empty()) {
        v.push(Conhecida { chave: chave.into(), nome: nome.into(), relacao });
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn volumes_guardados_nao_crescem_sem_fim() {
        let mut v = vec![];
        guardar_volume(&mut v, "", "Jogo", 0.5);
        assert!(v.is_empty(), "sem saber de quem é, não há o que guardar");
        for i in 0..VOLUMES + 5 {
            guardar_volume(&mut v, "ana", &format!("Jogo {i}"), 9.0);
        }
        guardar_volume(&mut v, "ana", "Jogo 40", 0.5);
        assert_eq!((v.len(), v[0].app.as_str()), (VOLUMES, "Jogo 40"));
        assert_eq!(volume_guardado(&v, "ana", "Jogo 41", false), Some(3.0));
        assert_eq!((volume_guardado(&v, "ana", "Jogo 0", false), volume_guardado(&v, "ana", "Jogo 0", true)), (None, Some(0.5)));
        assert_eq!(volume_guardado(&v, "", "Jogo 41", true), None);
    }

    #[test]
    fn regras_deixam_so_quem_foi_aprovado() {
        let mut r = Regras::default();
        assert!(r.deixa("", "ana"), "aberta, entra até quem não tem identidade");
        r.fechada = true;
        r.aprovar("bia", 100);
        assert_eq!(r.v, 100);
        r.aprovar("caio", 90);
        assert_eq!(r.v, 101, "o relógio andou para trás e a versão não");
        r.aprovar("caio", 200);
        assert_eq!(r.v, 101);
        assert!(r.deixa("ana", "ana") && r.deixa("bia", "ana") && !r.deixa("leo", "ana") && !r.deixa("", "") && !r.deixa("", "ana"));
        (0..400).for_each(|n| r.aprovar(&n.to_string(), 0));
        assert_eq!(r.dentro.len(), DENTRO_MAX);
    }

    #[test]
    fn cada_pessoa_esta_numa_lista_so() {
        let mut v = vec![];
        guardar(&mut v, "ana", "Ana", Some(Relacao::Amiga));
        guardar(&mut v, "ana", "Ana", Some(Relacao::Bloqueada));
        guardar(&mut v, "", "Ninguém", Some(Relacao::Bloqueada));
        assert_eq!((v.len(), relacao(&v, "ana"), relacao(&v, "")), (1, Some(Relacao::Bloqueada), None));
        guardar(&mut v, "ana", "", None);
        assert!(v.is_empty());
        assert_eq!((chave_de("p", "c"), chave_de("", "c"), chave_de("", "")), ("p".into(), "c:c".into(), String::new()));
    }
}
