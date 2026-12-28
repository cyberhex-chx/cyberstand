//! Apresentação entre host e espectadores: só as ofertas de conexão passam
//! por aqui, cifradas com uma chave derivada do segredo do link. O broker vê
//! bytes opacos; vídeo e áudio nunca passam por ele.

use crate::config::Broker;
use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Nonce,
};
use anyhow::{anyhow, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rumqttc::{Client, Event, MqttOptions, Packet, QoS, Transport};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

struct Cofre(Aes256Gcm);

fn hash(rotulo: &str, segredo: &[u8]) -> [u8; 32] {
    Sha256::new().chain_update(rotulo).chain_update(segredo).finalize().into()
}

impl Cofre {
    fn novo(segredo: &[u8]) -> Self {
        Self(Aes256Gcm::new(&hash("chave:", segredo).into()))
    }
    fn fechar(&self, v: &Value) -> Vec<u8> {
        let n: [u8; 12] = rand::random();
        let mut s = n.to_vec();
        s.extend(self.0.encrypt(Nonce::from_slice(&n), v.to_string().as_bytes()).expect("AES-GCM"));
        s
    }
    fn abrir(&self, b: &[u8]) -> Option<Value> {
        let (n, c) = b.split_at_checked(12)?;
        serde_json::from_slice(&self.0.decrypt(Nonce::from_slice(n), c).ok()?).ok()
    }
}

pub struct Sinal {
    cofre: Arc<Cofre>,
    clientes: Vec<Client>,
    topico_saida: String,
    conectados: Arc<AtomicUsize>,
    fim: Arc<AtomicBool>,
}

impl Sinal {
    /// Usa todos os brokers ao mesmo tempo: basta um funcionar.
    pub fn novo(segredo: &str, brokers: &[Broker], ao_receber: impl Fn(Value) + Send + Sync + 'static) -> Result<Self> {
        let seg = URL_SAFE_NO_PAD.decode(segredo).map_err(|_| anyhow!("segredo da sala inválido"))?;
        let cofre = Arc::new(Cofre::novo(&seg));
        let sala: String = hash("topico:", &seg)[..16].iter().map(|b| format!("{b:02x}")).collect();
        let (entrada, topico_saida) = (format!("arq1/{sala}/h"), format!("arq1/{sala}/e"));
        let vistos = Arc::new(Mutex::new(VecDeque::<String>::new()));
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
            let (cofre, vistos, ao_receber, entrada, conectados, fim) =
                (cofre.clone(), vistos.clone(), ao_receber.clone(), entrada.clone(), conectados.clone(), fim.clone());
            std::thread::Builder::new().name("sinal".into()).spawn(move || {
                let mut no_ar = false;
                for ev in conexao.iter() {
                    if fim.load(Ordering::Relaxed) {
                        break;
                    }
                    match ev {
                        Ok(Event::Incoming(Packet::ConnAck(_))) => {
                            let _ = cliente.try_subscribe(&entrada, QoS::AtMostOnce);
                        }
                        Ok(Event::Incoming(Packet::SubAck(_))) => {
                            if !std::mem::replace(&mut no_ar, true) {
                                conectados.fetch_add(1, Ordering::Relaxed);
                            }
                            ao_receber(json!({"t": "pronto"}));
                        }
                        Ok(Event::Incoming(Packet::Publish(p))) => {
                            let Some(v) = cofre.abrir(&p.payload) else { continue };
                            let id = v["i"].as_str().unwrap_or_default().to_string();
                            let mut h = vistos.lock().unwrap();
                            if id.is_empty() || h.contains(&id) {
                                continue;
                            }
                            h.push_back(id);
                            if h.len() > 1024 {
                                h.pop_front();
                            }
                            drop(h);
                            ao_receber(v);
                        }
                        Err(_) => {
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
        Ok(Self { cofre, clientes, topico_saida, conectados, fim })
    }

    pub fn conectados(&self) -> usize {
        self.conectados.load(Ordering::Relaxed)
    }

    /// `para` vazio fala com a sala toda.
    pub fn enviar(&self, para: &str, mut v: Value) {
        v["i"] = json!(format!("{:016x}", rand::random::<u64>()));
        v["p"] = json!(para);
        let b = self.cofre.fechar(&v);
        for c in &self.clientes {
            let _ = c.try_publish(&self.topico_saida, QoS::AtMostOnce, false, b.clone());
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
    fn cofre_abre_o_que_fechou_e_rejeita_o_resto() {
        let a = Cofre::novo(b"um");
        let mut b = a.fechar(&json!({"t": "oi"}));
        assert_eq!(a.abrir(&b).unwrap()["t"], "oi");
        assert!(Cofre::novo(b"outro").abrir(&b).is_none());
        b[15] ^= 1;
        assert!(a.abrir(&b).is_none());
        assert!(a.abrir(b"curto").is_none());
    }
}
