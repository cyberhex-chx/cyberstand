//! Quem é quem na sala. Ter o código dela basta para entrar, e por isso não prova
//! quem fala. Cada instalação tem uma chave própria, que nunca sai do computador e
//! assina cada mensagem: o resumo dela é a pessoa.
//!
//! O id com que se aparece na sala é o resumo da chave com um sorteio, então ninguém
//! fala pelo id de outro. As versões 1.x não assinam: valem, mas "sem identidade".
//!
//! As mesmas contas estão em `web/index.html`; P-256 porque os navegadores de celulares
//! mais antigos ainda não têm Ed25519.

use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Nonce,
};
use anyhow::{anyhow, Result};
use aws_lc_rs::{
    agreement,
    rand::SystemRandom,
    signature::{EcdsaKeyPair, KeyPair, UnparsedPublicKey, ECDSA_P256_SHA256_FIXED, ECDSA_P256_SHA256_FIXED_SIGNING},
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{path::Path, sync::Arc};

/// Onde fica, na mensagem já conferida, a pessoa que a assinou. Se vier de fora, cai.
pub const PESSOA: &str = "#";
/// `,"f":"` + 86 caracteres + `"}`
const FIM: usize = 94;

fn hexa(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

fn resumo(partes: &[&[u8]]) -> [u8; 32] {
    partes.iter().fold(Sha256::new(), |h, p| h.chain_update(p)).finalize().into()
}

fn pessoa_de(publica: &[u8]) -> String {
    hexa(&resumo(&[b"cyberspace pessoa 1", publica])[..16])
}

/// O `k` separa estes dos ids sorteados das 1.x, que são só hexadecimais: quem usa um
/// destes tem de assinar.
fn id_de(publica: &[u8], sal: &[u8]) -> String {
    format!("k{}", hexa(&resumo(&[b"cyberspace sessao 1", publica, sal])[..12]))
}

fn assinado(sala: &str, direcao: &str, corpo: &[u8]) -> Vec<u8> {
    [format!("cyberspace mensagem 1\n{sala}\n{direcao}\n").as_bytes(), corpo].concat()
}

/// Se o texto tem a forma do resumo de uma pessoa.
pub fn e_pessoa(t: &str) -> bool {
    t.len() == 32 && t.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

pub struct Identidade {
    chave: EcdsaKeyPair,
    pub pessoa: String,
}

impl Identidade {
    fn de(pkcs8: &[u8]) -> Result<Self> {
        let chave = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8).map_err(|_| anyhow!("chave ilegível"))?;
        Ok(Self { pessoa: pessoa_de(chave.public_key().as_ref()), chave })
    }

    fn sorteada() -> (Self, Vec<u8>) {
        let d = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &SystemRandom::new()).expect("sorteio da chave");
        (Self::de(d.as_ref()).expect("chave recém-feita"), d.as_ref().to_vec())
    }

    /// Vale só enquanto o app estiver aberto.
    pub fn passageira() -> Arc<Self> {
        Arc::new(Self::sorteada().0)
    }

    /// Faz uma identidade nova no lugar da que houver.
    pub fn trocar(arquivo: &Path) -> Result<Arc<Self>> {
        let (i, d) = Self::sorteada();
        crate::config::guardar(arquivo, B64.encode(d).as_bytes())?;
        Ok(Arc::new(i))
    }

    pub fn carregar(arquivo: &Path) -> Arc<Self> {
        let lida = match std::fs::read_to_string(arquivo) {
            Ok(t) => B64.decode(t.trim()).map_err(|e| anyhow!("{e}")).and_then(|d| Self::de(&d)).map(Arc::new),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::trocar(arquivo),
            Err(e) => Err(e.into()),
        };
        // Um arquivo que não se lê fica onde está: pode ser só um disco com problema.
        lida.unwrap_or_else(|e| {
            crate::anotar!("identidade: {e:#}; usando uma só para agora");
            Self::passageira()
        })
    }

    fn assinar(&self, m: &[u8]) -> String {
        B64.encode(self.chave.sign(&SystemRandom::new(), m).expect("assinatura"))
    }

    fn publica(&self) -> String {
        B64.encode(self.chave.public_key().as_ref())
    }

    /// Assina as regras de uma sala nossa. Quem está nela as repassa a quem chega.
    pub fn assinar_regra(&self, sala: &str, texto: &str) -> Value {
        json!({"x": texto, "pk": self.publica(), "f": self.assinar(&regra_assinada(sala, texto))})
    }
}

fn regra_assinada(sala: &str, texto: &str) -> Vec<u8> {
    format!("cyberspace regra 1\n{sala}\n{texto}").into_bytes()
}

/// O texto das regras e quem as assinou.
pub fn conferir_regra(sala: &str, v: &Value) -> Option<(String, String)> {
    let (x, pk, f) = (v["x"].as_str()?, B64.decode(v["pk"].as_str()?).ok()?, B64.decode(v["f"].as_str()?).ok()?);
    UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, &pk).verify(&regra_assinada(sala, x), &f).ok()?;
    Some((x.into(), pessoa_de(&pk)))
}

/// Uma passagem por uma sala: o id nela e uma chave que se esquece ao sair, para
/// falar com cada pessoa sem que as outras leiam.
pub struct Sessao {
    pub identidade: Arc<Identidade>,
    pub id: String,
    sal: String,
    dh: agreement::PrivateKey,
    dh_publica: String,
}

impl Sessao {
    pub fn nova(identidade: Arc<Identidade>) -> Arc<Self> {
        let sal: [u8; 8] = rand::random();
        let dh = agreement::PrivateKey::generate(&agreement::ECDH_P256).expect("sorteio da chave");
        let dh_publica = B64.encode(dh.compute_public_key().expect("chave pública"));
        Arc::new(Self { id: id_de(identidade.chave.public_key().as_ref(), &sal), sal: B64.encode(sal), dh, dh_publica, identidade })
    }

    pub fn dh(&self) -> &str {
        &self.dh_publica
    }

    /// O texto da mensagem, com a assinatura no fim.
    pub fn assinar(&self, sala: &str, direcao: &str, mut v: Value) -> String {
        (v["pk"], v["sal"]) = (json!(self.identidade.publica()), json!(self.sal));
        let mut t = v.to_string();
        t.pop();
        let f = self.identidade.assinar(&assinado(sala, direcao, t.as_bytes()));
        t + ",\"f\":\"" + &f + "\"}"
    }

    /// O cofre que só nós e a outra pessoa abrimos.
    pub fn par(&self, dh: &str, id: &str) -> Option<Par> {
        let publica = agreement::UnparsedPublicKey::new(&agreement::ECDH_P256, B64.decode(dh).ok()?);
        let (a, b) = if *self.id < *id { (&*self.id, id) } else { (id, &*self.id) };
        agreement::agree(&self.dh, publica, (), |s| Ok(resumo(&[b"cyberspace par 1", s, a.as_bytes(), b.as_bytes()]))).ok().map(|k| Par(Aes256Gcm::new(&k.into())))
    }
}

pub struct Par(Aes256Gcm);

impl Par {
    pub fn fechar(&self, v: &Value) -> String {
        let n: [u8; 12] = rand::random();
        let c = self.0.encrypt(Nonce::from_slice(&n), v.to_string().as_bytes()).expect("AES-GCM");
        B64.encode([&n[..], &c].concat())
    }

    pub fn abrir(&self, z: &str) -> Option<Value> {
        let b = B64.decode(z).ok()?;
        let (n, c) = b.split_at_checked(12)?;
        serde_json::from_slice(&self.0.decrypt(Nonce::from_slice(n), c).ok()?).ok()
    }
}

/// Lê uma mensagem da sala. `None` se diz ser de alguém com identidade e não prova.
pub fn conferir(sala: &str, direcao: &str, texto: &[u8]) -> Option<Value> {
    let mut v: Value = serde_json::from_slice(texto).ok()?;
    let m = v.as_object_mut()?;
    m.remove(PESSOA);
    let id = m.get("d").or(m.get("de")).and_then(Value::as_str).unwrap_or_default().to_string();
    if !id.starts_with('k') && !m.contains_key("f") {
        return Some(v);
    }
    // Uma mensagem fala por um só.
    if m.contains_key("d") && m.contains_key("de") {
        return None;
    }
    let de = |k: &str| m.get(k).and_then(Value::as_str).and_then(|t| B64.decode(t).ok());
    let (pk, sal, f) = (de("pk")?, de("sal")?, de("f")?);
    let corpo = texto.len().checked_sub(FIM).map(|n| &texto[..n])?;
    if id != id_de(&pk, &sal) || !texto[corpo.len()..].starts_with(b",\"f\":\"") {
        return None;
    }
    UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, &pk).verify(&assinado(sala, direcao, corpo), &f).ok()?;
    m.insert(PESSOA.into(), json!(pessoa_de(&pk)));
    Some(v)
}

/// O mesmo para os dois lados e só para eles: se por voz conferir, ninguém está no
/// meio. O cálculo caro impede procurar duas chaves que dessem um código igual.
pub fn codigo_de_seguranca(a: &str, b: &str) -> String {
    let (a, b) = if a < b { (a, b) } else { (b, a) };
    let mut s = [0u8; 10];
    aws_lc_rs::pbkdf2::derive(aws_lc_rs::pbkdf2::PBKDF2_HMAC_SHA256, 100_000.try_into().unwrap(), b"cyberspace codigo 1", format!("{a}{b}").as_bytes(), &mut s);
    s.chunks(2).map(|p| format!("{:04}", u16::from_be_bytes([p[0], p[1]]) % 10_000)).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod testes {
    use super::*;

    /// As contas da página, feitas por ela mesma: veja `testes/identidade.mjs`.
    #[test]
    fn mesma_conta_que_a_da_pagina() {
        let v: Value = serde_json::from_str(include_str!("../testes/identidade.json")).unwrap();
        let t = |k: &str| v[k].as_str().unwrap().to_string();
        let m = conferir("sala", "h", t("mensagem").as_bytes()).unwrap();
        assert_eq!((m["nome"].as_str(), m[PESSOA].as_str()), (Some("Ána"), v["pessoa"].as_str()));
        assert_eq!(conferir_regra("sala", &v["regra"]).unwrap(), ("{\"v\":3}".into(), t("pessoa")));
        assert_eq!(codigo_de_seguranca(&t("pessoa"), &"0".repeat(32)), t("codigo"));
        // O acordo de chaves, com a parte particular que a página usou.
        let dh = agreement::PrivateKey::from_private_key(&agreement::ECDH_P256, &B64.decode(t("dh_minha")).unwrap()).unwrap();
        let s = Sessao { identidade: Identidade::passageira(), id: "kb".into(), sal: String::new(), dh, dh_publica: String::new() };
        assert_eq!(s.par(&t("dh"), "ka").unwrap().abrir(&t("z")).unwrap()["sdp"], "olá");
    }

    #[test]
    fn ninguem_fala_por_quem_tem_identidade() {
        let (ana, bia) = (Sessao::nova(Identidade::passageira()), Sessao::nova(Identidade::passageira()));
        let oi = json!({"t": "oi", "d": ana.id, "nome": "Ana", "#": "mentira"});
        let certa = ana.assinar("sala", "h", oi.clone());
        let ler = |t: &str| conferir("sala", "h", t.as_bytes());
        assert_eq!(ler(&certa).unwrap()[PESSOA], ana.identidade.pessoa);
        assert!(conferir("outra", "h", certa.as_bytes()).is_none() && conferir("sala", "e", certa.as_bytes()).is_none(), "vale onde e para onde foi escrita");
        assert!(ler(&certa.replace("Ana", "Eva")).is_none());
        assert!(ler(&oi.to_string()).is_none(), "sem assinar");
        assert!(ler(&bia.assinar("sala", "h", oi)).is_none(), "assinada por outra");
        assert!(ler(&ana.assinar("sala", "h", json!({"t": "oi", "d": ana.id, "de": "outro"}))).is_none());
        // As 1.x, que não assinam.
        let antiga = ler(r##"{"t":"oi","d":"00ff","#":"mentira"}"##).unwrap();
        assert!(antiga[PESSOA].is_null() && antiga["d"] == "00ff");
        assert!(ler("[]").is_none() && ler("{\"d\":\"k1\",\"f\":\"\"}").is_none());
    }

    #[test]
    fn so_o_par_le_o_que_e_do_par() {
        let [a, b, c] = std::array::from_fn(|_| Sessao::nova(Identidade::passageira()));
        let z = a.par(b.dh(), &b.id).unwrap().fechar(&json!({"sdp": "x"}));
        assert_eq!(b.par(a.dh(), &a.id).unwrap().abrir(&z).unwrap()["sdp"], "x");
        assert!(c.par(a.dh(), &a.id).unwrap().abrir(&z).is_none());
        assert!(a.par("AAAA", &b.id).is_none() && a.par(a.dh(), &a.id).unwrap().abrir("??").is_none());
    }

    #[test]
    fn a_identidade_fica_guardada_e_se_troca() {
        let p = std::env::temp_dir().join(format!("cyberspace-id-{:x}", rand::random::<u64>()));
        let a = Identidade::carregar(&p).pessoa.clone();
        assert!(e_pessoa(&a) && !e_pessoa("x"));
        assert_eq!(Identidade::carregar(&p).pessoa, a);
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&p).unwrap().permissions()) & 0o777, 0o600);
        assert_ne!(Identidade::trocar(&p).unwrap().pessoa, a);
        std::fs::write(&p, "estragado").unwrap();
        Identidade::carregar(&p);
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "estragado");
        std::fs::remove_file(&p).unwrap();
        let (x, y) = (codigo_de_seguranca("a", "b"), codigo_de_seguranca("b", "a"));
        assert!(x == y && x.len() == 24 && x != codigo_de_seguranca("a", "c"));
    }
}
