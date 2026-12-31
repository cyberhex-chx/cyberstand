//! Apresentação entre quem transmite e quem assiste: só as ofertas de conexão passam
//! por aqui, cifradas com uma chave derivada do segredo do link. O broker vê
//! bytes opacos; vídeo e áudio nunca passam por ele.

use crate::{
    config::Broker,
    identidade::{self, Sessao, PESSOA},
};
use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Nonce,
};
use anyhow::{anyhow, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rumqttc::{Client, Event, MqttOptions, Outgoing, Packet, QoS, SubscribeFilter, Transport};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

struct Cofre(Aes256Gcm);

fn hash(rotulo: &str, segredo: &[u8]) -> [u8; 32] {
    Sha256::new().chain_update(rotulo).chain_update(segredo).finalize().into()
}

/// Um código curto poderia ser adivinhado por quem guardasse as mensagens do
/// broker. Este cálculo, igual ao da página, faz cada palpite custar caro.
const VOLTAS: std::num::NonZeroU32 = std::num::NonZeroU32::new(600_000).unwrap();

fn semente(segredo: &str) -> Result<Vec<u8>> {
    if crate::config::e_antigo(segredo) {
        return URL_SAFE_NO_PAD.decode(segredo).map_err(|_| anyhow!("código da sala inválido"));
    }
    let mut s = vec![0; 32];
    aws_lc_rs::pbkdf2::derive(aws_lc_rs::pbkdf2::PBKDF2_HMAC_SHA256, VOLTAS, b"cyberstand sala 1", segredo.as_bytes(), &mut s);
    Ok(s)
}

/// O assunto no broker vem só do código, para quem errou a senha ouvir que há
/// gente ali sem entender nada. A chave precisa dos dois.
fn com_senha(semente: &[u8], senha: &str) -> Vec<u8> {
    if senha.is_empty() {
        return semente.to_vec();
    }
    let mut s = vec![0; 32];
    aws_lc_rs::pbkdf2::derive(aws_lc_rs::pbkdf2::PBKDF2_HMAC_SHA256, VOLTAS, &[b"cyberstand senha 1", semente].concat(), senha.as_bytes(), &mut s);
    s
}

/// O nome da sala no broker.
fn assunto(semente: &[u8]) -> String {
    hash("topico:", semente)[..16].iter().map(|b| format!("{b:02x}")).collect()
}

/// O mesmo, a partir do código dela.
pub fn sala_de(segredo: &str) -> Result<String> {
    Ok(assunto(&semente(segredo)?))
}

/// Como a sala reconhece a mesma cópia do app quando ela volta com outro id.
pub fn copia_na_sala(copia: &str, segredo: &str) -> String {
    hash("copia:", format!("{copia}:{segredo}").as_bytes())[..8].iter().map(|b| format!("{b:02x}")).collect()
}

impl Cofre {
    fn novo(segredo: &[u8]) -> Self {
        Self(Aes256Gcm::new(&hash("chave:", segredo).into()))
    }
    fn fechar(&self, texto: &str) -> Vec<u8> {
        let n: [u8; 12] = rand::random();
        let mut s = n.to_vec();
        s.extend(self.0.encrypt(Nonce::from_slice(&n), texto.as_bytes()).expect("AES-GCM"));
        s
    }
    fn abrir(&self, b: &[u8]) -> Option<Vec<u8>> {
        let (n, c) = b.split_at_checked(12)?;
        self.0.decrypt(Nonce::from_slice(n), c).ok()
    }
}

/// Os brokers são públicos: qualquer um pode guardar mensagens nossas, que não
/// consegue ler, e publicá-las de novo. Cada uma leva a hora de quem enviou, e uma
/// mais velha que as já vistas da mesma pessoa não vale. Só se comparam horas do
/// mesmo relógio, então ele pode estar errado.
#[derive(Default)]
struct Horas(HashMap<String, (u64, Instant)>);

/// Dois brokers entregam em ordens um pouco diferentes.
const FOLGA_MS: u64 = 30_000;
/// Depois disto sem notícias, quem voltar com o relógio acertado é aceito.
const ESQUECER: Duration = Duration::from_secs(120);

impl Horas {
    fn aceitar(&mut self, v: &Value, agora: Instant) -> bool {
        // As despedidas a página cifra ao entrar, e só publica ao sair.
        if matches!(v["t"].as_str(), Some("tchau" | "fechou")) {
            return true;
        }
        self.0.retain(|_, (_, visto)| agora.saturating_duration_since(*visto) < ESQUECER);
        let texto = |k: &str| v[k].as_str().filter(|x| !x.is_empty() && x.len() <= 64);
        // O id muda a cada entrada na sala; a cópia do app, não.
        let quem: Vec<String> = texto("d").or(texto("de")).map(|x| format!("id {x}")).into_iter().chain(texto("c").filter(|_| matches!(v["t"].as_str(), Some("oi" | "sala"))).map(|x| format!("cópia {} {x}", v[PESSOA].as_str().unwrap_or_default()))).collect();
        // Até a 1.2.1 não havia hora: vale, a não ser que essa pessoa já a mande.
        let h = v["h"].as_u64().unwrap_or(0);
        if quem.iter().any(|q| self.0.get(q).is_some_and(|(maior, _)| h + FOLGA_MS < *maior)) {
            return false;
        }
        if h > 0 {
            for q in quem {
                let e = self.0.entry(q).or_insert((h, agora));
                *e = (e.0.max(h), agora);
            }
        }
        true
    }
}

/// Milissegundos desde 1970, sem nunca andar para trás com o app aberto.
fn hora() -> u64 {
    static INICIO: std::sync::LazyLock<(u64, Instant)> = std::sync::LazyLock::new(|| (SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |d| d.as_millis() as u64), Instant::now()));
    INICIO.0 + INICIO.1.elapsed().as_millis() as u64
}

pub struct Sinal {
    cofre: Arc<Cofre>,
    /// Quem somos aqui.
    pub sessao: Arc<Sessao>,
    /// O nome do assunto no broker; entra no que se assina.
    pub sala: String,
    clientes: Vec<Client>,
    aos_que_assistem: String,
    aos_que_transmitem: String,
    conectados: Arc<AtomicUsize>,
    fim: Arc<AtomicBool>,
}

/// Para quem a mensagem foi escrita. Cada app na sala lê as duas direções.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Direcao {
    AQuemTransmite,
    AQuemAssiste,
}

impl Sinal {
    /// Usa todos os brokers ao mesmo tempo: basta um funcionar.
    /// Fora de qualquer sala: não fala com ninguém.
    pub fn mudo(sessao: Arc<Sessao>) -> Self {
        Self { cofre: Arc::new(Cofre::novo(&[])), sessao, sala: String::new(), clientes: vec![], aos_que_assistem: String::new(), aos_que_transmitem: String::new(), conectados: Default::default(), fim: Default::default() }
    }

    pub fn novo(segredo: &str, senha: &str, brokers: &[Broker], sessao: Arc<Sessao>, ao_receber: impl Fn(Direcao, Value) + Send + Sync + 'static) -> Result<Self> {
        let seg = semente(segredo)?;
        let cofre = Arc::new(Cofre::novo(&com_senha(&seg, senha)));
        let ilegivel = Arc::new(AtomicBool::new(false));
        let sala = assunto(&seg);
        let (aos_que_transmitem, aos_que_assistem) = (format!("arq1/{sala}/h"), format!("arq1/{sala}/e"));
        let vistos = Arc::new(Mutex::new((VecDeque::<String>::new(), Horas::default())));
        let ao_receber = Arc::new(ao_receber);
        let (conectados, fim) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
        let mut clientes = vec![];
        for b in brokers {
            let (tls, resto) = match b.app.split_once("://") {
                Some(("mqtts", r)) => (true, r),
                Some(("mqtt", r)) => (false, r),
                _ => return Err(anyhow!("broker inválido: {}", b.app)),
            };
            let (host, porta) = resto.rsplit_once(':').ok_or_else(|| anyhow!("broker sem porta: {}", b.app))?;
            let mut o = MqttOptions::new(format!("arq{:016x}", rand::random::<u64>()), host, porta.parse()?);
            o.set_keep_alive(Duration::from_secs(20));
            o.set_max_packet_size(256 * 1024, 256 * 1024);
            if tls {
                o.set_transport(Transport::tls_with_default_config());
            }
            let (cliente, mut conexao) = Client::new(o, 256);
            clientes.push(cliente.clone());
            let servidor = host.to_string();
            let assunto = sala.clone();
            let (cofre, ilegivel, vistos, ao_receber, entradas, conectados, fim) =
                (cofre.clone(), ilegivel.clone(), vistos.clone(), ao_receber.clone(), [aos_que_transmitem.clone(), aos_que_assistem.clone()], conectados.clone(), fim.clone());
            std::thread::Builder::new().name("sinal".into()).spawn(move || {
                let (mut no_ar, mut saindo) = (false, None);
                for ev in conexao.iter() {
                    // Ao sair ainda há despedidas na fila: só acaba depois delas.
                    if fim.load(Ordering::Relaxed) {
                        let ate = *saindo.get_or_insert_with(|| Instant::now() + Duration::from_secs(2));
                        if matches!(ev, Err(_) | Ok(Event::Outgoing(Outgoing::Disconnect))) || Instant::now() > ate {
                            break;
                        }
                        continue;
                    }
                    match ev {
                        Ok(Event::Incoming(Packet::ConnAck(_))) => {
                            let _ = cliente.try_subscribe_many(entradas.iter().map(|t| SubscribeFilter::new(t.clone(), QoS::AtMostOnce)));
                        }
                        Ok(Event::Incoming(Packet::SubAck(_))) => {
                            if !std::mem::replace(&mut no_ar, true) {
                                conectados.fetch_add(1, Ordering::Relaxed);
                                crate::anotar!("sinal: ligado a {servidor}");
                            }
                            ao_receber(Direcao::AQuemTransmite, json!({"t": "pronto"}));
                        }
                        Ok(Event::Incoming(Packet::Publish(p))) => {
                            let Some(texto) = cofre.abrir(&p.payload) else {
                                if !ilegivel.swap(true, Ordering::Relaxed) {
                                    ao_receber(Direcao::AQuemTransmite, json!({"t": "ilegivel"}));
                                }
                                continue;
                            };
                            let (direcao, letra) = if p.topic == entradas[0] { (Direcao::AQuemTransmite, "h") } else { (Direcao::AQuemAssiste, "e") };
                            let Some(v) = identidade::conferir(&assunto, letra, &texto) else { continue };
                            let id = v["i"].as_str().unwrap_or_default().to_string();
                            let mut h = vistos.lock().unwrap();
                            if id.is_empty() || h.0.contains(&id) || !h.1.aceitar(&v, Instant::now()) {
                                continue;
                            }
                            h.0.push_back(id);
                            if h.0.len() > 1024 {
                                h.0.pop_front();
                            }
                            drop(h);
                            ao_receber(direcao, v);
                        }
                        Err(e) => {
                            crate::anotar!("sinal: {servidor}: {e}");
                            if std::mem::replace(&mut no_ar, false) {
                                conectados.fetch_sub(1, Ordering::Relaxed);
                            }
                            std::thread::sleep(Duration::from_secs(2));
                        }
                        _ => {}
                    }
                }
            })?;
        }
        Ok(Self { cofre, sessao, sala, clientes, aos_que_assistem, aos_que_transmitem, conectados, fim })
    }

    pub fn conectados(&self) -> usize {
        self.conectados.load(Ordering::Relaxed)
    }

    /// `para` vazio fala com a sala toda.
    pub fn enviar(&self, para: &str, mut v: Value) {
        v["p"] = json!(para);
        self.publicar(&self.aos_que_assistem, "e", v);
    }

    pub fn pedir(&self, v: Value) {
        self.publicar(&self.aos_que_transmitem, "h", v);
    }

    fn publicar(&self, topico: &str, letra: &str, mut v: Value) {
        v["i"] = json!(format!("{:016x}", rand::random::<u64>()));
        v["h"] = json!(hora());
        let b = self.cofre.fechar(&self.sessao.assinar(&self.sala, letra, v));
        for c in &self.clientes {
            let _ = c.try_publish(topico, QoS::AtMostOnce, false, b.clone());
        }
    }
}

impl Drop for Sinal {
    fn drop(&mut self) {
        self.fim.store(true, Ordering::Relaxed);
        for c in &self.clientes {
            let _ = c.try_disconnect();
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn codigo_curto_vira_a_mesma_chave_em_toda_versao() {
        // Conferido com outra implementação; mudar isto separa quem já está na sala.
        let s: String = semente("k7m2p-9xq4t").unwrap().iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(s, "98785867c27b86339f3c3ca37e9010e56f2aca0c297f164025cfe6309b4a3048");
        assert_eq!(semente("AAECAwQFBgcICQoLDA0ODw").unwrap(), (0..16).collect::<Vec<u8>>());
    }

    #[test]
    fn sem_a_senha_nao_se_le_a_sala() {
        let s = semente("k7m2p-9xq4t").unwrap();
        assert_eq!(com_senha(&s, ""), s, "sem senha, a mesma chave das versões antigas");
        // Conferido com outra implementação; a página faz a mesma conta.
        assert_eq!(com_senha(&s, "abacate").iter().map(|b| format!("{b:02x}")).collect::<String>(), "66ba38006f0d054f1418a9570fea64e73d81a09a87d266c38589573f3d53a792");
        let (certo, errado) = (Cofre::novo(&com_senha(&s, "abacate")), Cofre::novo(&com_senha(&s, "abacaxi")));
        let m = certo.fechar("oi");
        assert!(certo.abrir(&m).is_some() && errado.abrir(&m).is_none() && Cofre::novo(&s).abrir(&m).is_none());
    }

    #[test]
    fn mensagem_antiga_publicada_de_novo_nao_vale() {
        let (mut h, t) = (Horas::default(), Instant::now());
        let oi = |d: &str, h: u64| json!({"t": "oi", "d": d, "c": "ana", "h": h});
        assert!(h.aceitar(&oi("a1", 1_000_000), t));
        assert!(h.aceitar(&oi("a1", 990_000), t), "os brokers podem trocar a ordem");
        assert!(!h.aceitar(&oi("a1", 900_000), t));
        assert!(h.aceitar(&oi("a2", 1_100_000), t), "reabriu o app");
        assert!(!h.aceitar(&oi("a1", 1_000_000), t), "a cópia já voltou com outro id");
        assert!(!h.aceitar(&json!({"t": "oi", "d": "a2", "c": "ana"}), t), "quem manda a hora sempre manda");
        assert!(!h.aceitar(&json!({"t": "ice", "d": "a2", "h": 1}), t));
        // Relógio de cada um é assunto de cada um, e versões antigas não a mandam.
        assert!(h.aceitar(&json!({"t": "sala", "de": "b", "c": "bia", "h": 5}), t));
        assert!(h.aceitar(&json!({"t": "sala", "de": "c", "c": "caio"}), t));
        assert!(h.aceitar(&json!({"t": "tchau", "d": "a2", "h": 1}), t));
        assert!(h.aceitar(&oi("a3", 7), t + ESQUECER), "relógio acertado entre uma visita e outra");
        assert!(hora() > 1_600_000_000_000 && hora() <= hora());
    }

    #[test]
    fn despedida_sai_antes_de_a_conexao_fechar() {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let b = Broker { app: format!("mqtt://{}", l.local_addr().unwrap()), web: String::new() };
        // Um broker que só aceita, e conta o que chegou até a conexão fechar.
        let broker = std::thread::spawn(move || {
            let mut c = l.accept().unwrap().0;
            c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut recebidas = 0;
            loop {
                let mut um = [0u8];
                if !matches!(c.read(&mut um), Ok(1)) {
                    return recebidas;
                }
                let (tipo, mut tam, mut casa) = (um[0] >> 4, 0usize, 0);
                loop {
                    c.read_exact(&mut um).unwrap();
                    tam |= ((um[0] & 127) as usize) << casa;
                    casa += 7;
                    if um[0] < 128 {
                        break;
                    }
                }
                let mut corpo = vec![0; tam];
                c.read_exact(&mut corpo).unwrap();
                match tipo {
                    1 => c.write_all(&[0x20, 2, 0, 0]).unwrap(),
                    8 => c.write_all(&[0x90, 4, corpo[0], corpo[1], 0, 0]).unwrap(),
                    3 => recebidas += 1,
                    _ => {}
                }
            }
        });
        let s = Sinal::novo("k7m2p-9xq4t", "", &[b], Sessao::nova(identidade::Identidade::passageira()), |_, _| {}).unwrap();
        while s.conectados() == 0 {
            std::thread::sleep(Duration::from_millis(5));
        }
        s.enviar("", json!({"t": "fechou"}));
        s.pedir(json!({"t": "tchau"}));
        drop(s);
        assert_eq!(broker.join().unwrap(), 2);
    }

    #[test]
    fn cofre_abre_o_que_fechou_e_rejeita_o_resto() {
        let a = Cofre::novo(b"um");
        let mut b = a.fechar("oi");
        assert_eq!(a.abrir(&b).unwrap(), b"oi");
        assert!(Cofre::novo(b"outro").abrir(&b).is_none());
        b[15] ^= 1;
        assert!(a.abrir(&b).is_none());
        assert!(a.abrir(b"curto").is_none());
    }
}
