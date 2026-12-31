// A página faz as mesmas contas de src/identidade.rs? Roda o código dela no Node e
// guarda o resultado em identidade.json, que o teste em Rust confere.
// uso: node testes/identidade.mjs [--guardar]
import assert from 'node:assert/strict';
import fs from 'node:fs';
const codigo = /\/\* identidade \*\/([^]*?)\/\* fim da identidade \*\//.exec(fs.readFileSync('web/index.html', 'utf8'))[1];
const I = new Function(codigo + '; return {chaves, fazerSessao, assinar, conferir, conferirRegra, assinado, par, fecharPar, abrirPar, codigoDeSeguranca, b64, de64, resumo, P256, DH};')();
const guardado = new URL('identidade.json', import.meta.url), enc = new TextEncoder();
const c = await I.chaves(), s = await I.fazerSessao(c), m = await I.assinar(s, 'sala', 'h', {t: 'oi', d: s.id, nome: 'Ána'});
const lida = await I.conferir('sala', 'h', enc.encode(m));
assert.equal(lida['#'], c.pessoa); assert.equal(lida.nome, 'Ána');
for (const [sala, dir, t] of [['outra', 'h', m], ['sala', 'e', m], ['sala', 'h', m.replace('Ána', 'Eva')], ['sala', 'h', JSON.stringify({t: 'oi', d: s.id})]]) assert.equal(await I.conferir(sala, dir, enc.encode(t)), null);
assert.equal((await I.conferir('sala', 'h', enc.encode('{"t":"oi","d":"00ff","#":"x"}')))['#'], undefined);
const outra = await I.fazerSessao(await I.chaves()), z = await I.fecharPar(await I.par(s, outra.dhPublica, outra.id), {sdp: 'olá'});
assert.equal((await I.abrirPar(await I.par(outra, s.dhPublica, s.id), z)).sdp, 'olá');
const regra = {x: '{"v":3}', pk: c.pk, f: await I.assinado(c, 'cyberspace regra 1\nsala\n{"v":3}')};
assert.deepEqual(await I.conferirRegra('sala', regra), ['{"v":3}', c.pessoa]); assert.equal(await I.conferirRegra('outra', regra), null);
if (process.argv.includes('--guardar')) {
  const dela = await crypto.subtle.generateKey(I.DH, true, ['deriveBits']), minha = await crypto.subtle.generateKey(I.DH, true, ['deriveBits']);
  const p = await I.par({id: 'ka', dh: dela}, I.b64(await crypto.subtle.exportKey('raw', minha.publicKey)), 'kb');
  fs.writeFileSync(guardado, JSON.stringify({pessoa: c.pessoa, mensagem: m, regra, codigo: await I.codigoDeSeguranca(c.pessoa, '0'.repeat(32)), dh: I.b64(await crypto.subtle.exportKey('raw', dela.publicKey)), dh_minha: (await crypto.subtle.exportKey('jwk', minha.privateKey)).d, z: await I.fecharPar(p, {sdp: 'olá'})}, null, 1) + '\n');
}
// O que já está guardado continua valendo com o código de agora.
const g = JSON.parse(fs.readFileSync(guardado));
assert.equal((await I.conferir('sala', 'h', enc.encode(g.mensagem)))['#'], g.pessoa);
assert.equal((await I.conferirRegra('sala', g.regra))[1], g.pessoa);
assert.equal(await I.codigoDeSeguranca('0'.repeat(32), g.pessoa), g.codigo);
console.log('identidade: OK');
process.exit(0);
