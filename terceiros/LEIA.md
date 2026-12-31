# Código de terceiros

## rumqttc 0.25.1

Cópia de <https://crates.io/crates/rumqttc/0.25.1> (Apache-2.0, em `rumqttc/LICENSE`),
sem exemplos nem testes. Só mudou uma linha do `Cargo.toml`: `rustls-webpki` passou da
0.102 para a 0.103.13, que corrige GHSA-82j2-j2ch-gfr8, GHSA-pwjx-qhcg-rvj4,
GHSA-xgp8-3hg3-c2mh e GHSA-965h-392x-2mh5. O código em `src/` é o original.

Quando sair uma versão oficial com isso, apague a pasta e o `[patch.crates-io]`.
Para conferir: `diff -r rumqttc/src <cópia baixada do crates.io>/src`.
