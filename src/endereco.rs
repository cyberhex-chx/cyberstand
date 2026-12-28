//! Descobre se conseguimos saber o nosso endereço IPv4 público.
//!
//! Sem ele, quem só tem IPv4 não alcança esta máquina. O webrtcbin aceita um
//! servidor STUN só e não avisa quando ele fica mudo, o que acontece em algumas
//! redes. Por isso perguntamos antes a mais de um e entregamos o que respondeu.
use std::{
    collections::HashMap,
    net::{Ipv4Addr, SocketAddr, SocketAddrV4, ToSocketAddrs, UdpSocket},
    sync::{Mutex, Once},
    time::{Duration, Instant},
};

const PADRAO: &str = "stun.l.google.com:19302";
const RESERVA: &str = "stun.cloudflare.com:3478";
const COOKIE: [u8; 4] = [0x21, 0x12, 0xa4, 0x42];

#[derive(Clone, PartialEq, Debug)]
struct Achado {
    servidor: String,
    /// Se o roteador usa outra porta para cada destino. Aí a conexão direta só
    /// funciona com quem tem uma rede mais permissiva.
    simetrico: Option<bool>,
}

static ACHADO: Mutex<Option<Achado>> = Mutex::new(None);

/// Testa a rede agora e de tempos em tempos, porque ela muda com o app aberto.
pub fn vigiar(stun: &str) {
    static UMA_VEZ: Once = Once::new();
    if stun.is_empty() {
        return;
    }
    let mut servidores = vec![stun.to_string()];
    if stun == PADRAO {
        servidores.push(RESERVA.into());
    }
    UMA_VEZ.call_once(|| {
        std::thread::spawn(move || {
            let mut antes = None;
            loop {
                let respostas = sondar(&servidores).unwrap_or_default();
                let resumo = resumir(&servidores, &respostas);
                let novo = escolher(&servidores, &respostas);
                let espera = if novo.is_some() { 600 } else { 60 };
                *ACHADO.lock().unwrap() = novo;
                if antes.as_ref() != Some(&resumo) {
                    crate::anotar!("{resumo}");
                    antes = Some(resumo);
                }
                std::thread::sleep(Duration::from_secs(espera));
            }
        });
    });
}

/// O servidor que respondeu a esta máquina, ou o sugerido se nenhum respondeu.
pub fn stun(sugerido: &str) -> String {
    match &*ACHADO.lock().unwrap() {
        Some(a) if !sugerido.is_empty() => a.servidor.clone(),
        _ => sugerido.into(),
    }
}

/// Posição do servidor na lista e o nosso endereço visto por ele.
type Respostas = HashMap<usize, SocketAddrV4>;

fn escolher(servidores: &[String], r: &Respostas) -> Option<Achado> {
    let primeiro = r.keys().min()?;
    let mut vistos = r.values();
    let um = vistos.next()?;
    let simetrico = (r.len() > 1).then(|| vistos.any(|v| v != um));
    Some(Achado { servidor: servidores[*primeiro].clone(), simetrico })
}

fn resumir(servidores: &[String], r: &Respostas) -> String {
    let quem: Vec<String> = servidores
        .iter()
        .enumerate()
        .map(|(i, s)| format!("{} {}", s.split(':').next().unwrap_or_default(), if r.contains_key(&i) { "respondeu" } else { "mudo" }))
        .collect();
    let tipo = match escolher(servidores, r) {
        None => "endereço público v4 desconhecido: só conecta com quem tem IPv6 ou está na mesma rede",
        Some(Achado { simetrico: Some(true), .. }) => "o roteador troca de porta a cada destino, o que dificulta a conexão direta",
        Some(Achado { simetrico: Some(false), .. }) => "roteador comum, bom para conexão direta",
        Some(_) => "endereço público v4 conhecido",
    };
    format!("rede: {}; {tipo}", quem.join(", "))
}

fn sondar(servidores: &[String]) -> std::io::Result<Respostas> {
    // O mesmo soquete para todos: é o que revela se a porta pública muda.
    let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    s.set_read_timeout(Some(Duration::from_millis(100)))?;
    let alvos: Vec<Option<SocketAddr>> = servidores.iter().map(|n| n.to_socket_addrs().ok().and_then(|mut a| a.find(SocketAddr::is_ipv4))).collect();
    let sorteio: [u8; 11] = rand::random();
    let pedido = |i: usize| {
        let mut p = vec![0, 1, 0, 0];
        p.extend(COOKIE);
        p.extend(sorteio);
        p.push(i as u8);
        p
    };
    let mut r = Respostas::new();
    let (comeco, mut envios) = (Instant::now(), 0);
    while comeco.elapsed() < Duration::from_secs(2) && r.len() < alvos.iter().flatten().count() {
        if comeco.elapsed() >= Duration::from_millis(500) * envios {
            envios += 1;
            for (i, a) in alvos.iter().enumerate() {
                if let (Some(a), false) = (a, r.contains_key(&i)) {
                    let _ = s.send_to(&pedido(i), a);
                }
            }
        }
        let mut b = [0u8; 1500];
        // No Windows, um destino recusado aparece como erro de leitura.
        if let Ok((n, de)) = s.recv_from(&mut b) {
            if let Some(i) = alvos.iter().position(|a| *a == Some(de)) {
                if let Some(nosso) = ler(&b[..n], &pedido(i)[8..]) {
                    r.insert(i, nosso);
                }
            }
        }
    }
    Ok(r)
}

/// O endereço dentro de uma resposta STUN ao pedido com este sorteio.
fn ler(b: &[u8], sorteio: &[u8]) -> Option<SocketAddrV4> {
    if b.get(..2)? != [1, 1] || b.get(4..8)? != COOKIE || b.get(8..20)? != sorteio {
        return None;
    }
    let mut resto = &b[20..];
    loop {
        let (tipo, n) = (u16::from_be_bytes([*resto.first()?, *resto.get(1)?]), u16::from_be_bytes([*resto.get(2)?, *resto.get(3)?]) as usize);
        let v = resto.get(4..4 + n)?;
        // XOR-MAPPED-ADDRESS, família IPv4
        if tipo == 0x20 && n == 8 && v[1] == 1 {
            let ip: Vec<u8> = v[4..8].iter().zip(COOKIE).map(|(a, c)| a ^ c).collect();
            return Some(SocketAddrV4::new(Ipv4Addr::new(ip[0], ip[1], ip[2], ip[3]), u16::from_be_bytes([v[2] ^ COOKIE[0], v[3] ^ COOKIE[1]])));
        }
        resto = resto.get(4 + n.next_multiple_of(4)..)?;
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn servidor(responde: bool, troca: u16) -> String {
        let s = UdpSocket::bind("127.0.0.1:0").unwrap();
        let onde = s.local_addr().unwrap().to_string();
        std::thread::spawn(move || {
            let mut b = [0u8; 100];
            while let Ok((_, de)) = s.recv_from(&mut b) {
                let SocketAddr::V4(v4) = de else { continue };
                let porta = (v4.port() ^ 0x2112 ^ troca).to_be_bytes();
                let ip: Vec<u8> = v4.ip().octets().iter().zip(COOKIE).map(|(a, c)| a ^ c).collect();
                let r = [&[1, 1, 0, 12][..], &b[4..20], &[0, 0x20, 0, 8, 0, 1], &porta, &ip].concat();
                if responde {
                    let _ = s.send_to(&r, de);
                }
            }
        });
        onde
    }

    #[test]
    fn usa_o_reserva_quando_o_primeiro_fica_mudo() {
        let s = [servidor(false, 0), servidor(true, 0)];
        let r = sondar(&s).unwrap();
        assert_eq!(escolher(&s, &r), Some(Achado { servidor: s[1].clone(), simetrico: None }));
        assert!(resumir(&s, &r).contains("mudo"));
    }

    #[test]
    fn reconhece_o_roteador_que_troca_de_porta() {
        for (troca, simetrico) in [(0, false), (1, true)] {
            let s = [servidor(true, 0), servidor(true, troca)];
            assert_eq!(escolher(&s, &sondar(&s).unwrap()), Some(Achado { servidor: s[0].clone(), simetrico: Some(simetrico) }));
        }
    }

    #[test]
    fn resposta_estragada_nao_derruba() {
        for b in [&[][..], &[1, 1], &[0; 20], &[1, 1, 0, 0, 0x21, 0x12, 0xa4, 0x42, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x20, 0xff]] {
            assert_eq!(ler(b, &[0; 12]), None);
        }
    }
}
