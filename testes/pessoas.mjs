// Quem pode assistir e quem pode entrar: perguntar antes, recusar, sala fechada, e a
// convivência com a 1.5.2, que não assina nada.
// uso: node pessoas.mjs <navegador> <cyberstand> [cyberstand 1.5.2]
import {spawn} from 'node:child_process';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import {abrirNavegador} from './abrir-navegador.mjs';

const [,, navegador, app, velho] = process.argv;
const pasta = fs.mkdtempSync(path.join(os.tmpdir(), 'arq-')), dorme = ms => new Promise(r => setTimeout(r, ms));
const servidor = http.createServer((q, r) => { r.writeHead(200, {'content-type': 'text/html; charset=utf-8'}); r.end(fs.readFileSync('web/index.html')); }).listen(0, '127.0.0.1');
await new Promise(r => servidor.on('listening', r));
const filhos = {}, saidas = {};
process.on('exit', c => { Object.values(filhos).forEach(f => f.kill()); if (c) for (const [n, t] of Object.entries(saidas)) console.log(`--- ${n}\n${t.split('\n').slice(-15).join('\n')}`); });
function rodar(nome, args, programa = app) {
  fs.writeFileSync(`${pasta}/${nome}.json`, JSON.stringify({nome, copia: nome, pagina: 'local', altura_max: 480, fps: 30, kbps: 2000}));
  // A transmissão de teste da 1.5.2 não funciona em placas NVIDIA: sem elas, vai pelo processador.
  const semPlaca = programa === velho ? {CUDA_VISIBLE_DEVICES: '-1', XDG_CACHE_HOME: `${pasta}/${nome}-cache`} : {};
  const f = filhos[nome] = spawn(programa, args, {env: {...process.env, ...semPlaca, CYBERSTAND_CONFIG: `${pasta}/${nome}.json`, CYBERSTAND_SOM: 'fakesink', APPIMAGE_EXTRACT_AND_RUN: '1'}, stdio: ['pipe', 'pipe', 'pipe']});
  saidas[nome] = ''; for (const s of [f.stdout, f.stderr]) s.on('data', d => saidas[nome] += d);
}
async function ate(oque, f, limite = 40) {
  const t = Date.now(); let r;
  while (!(r = await f())) { assert(Date.now() - t < limite * 1000, `passou de ${limite} s esperando: ${oque}`); await dorme(150); }
  console.log(`${oque}: ${((Date.now() - t) / 1000).toFixed(1)} s`); return r;
}
const mandar = (nome, t) => filhos[nome].stdin.write(t + '\n');
const ultima = (nome, comeco) => saidas[nome].split('\n').filter(l => l.startsWith(comeco)).at(-1) || '';
const pedidos = nome => ultima(nome, 'pedidos: '), assiste = nome => /[1-9][0-9]* fps, .*ligada true/.test(saidas[nome]);
const linkDe = async nome => `http://localhost:${servidor.address().port}/#${(await ate(`link de ${nome}`, () => /https?:\S+#\S+/.exec(saidas[nome])?.[0])).split('#')[1]}`;

rodar('Ana', ['--transmitir', 'teste']);
if (velho) rodar('Vera', ['--transmitir', 'teste'], velho);
const link = await linkDe('Ana');
await ate('Ana no ar', () => /sinal true/.test(saidas.Ana));
mandar('Ana', 'quem-ve perguntar');

const api = abrirNavegador(navegador, `${pasta}/p`, ['--mute-audio', '--autoplay-policy=no-user-gesture-required']);
let a;
for (let i = 0; i < 80 && !a; i++) { await dorme(250); try { a = (await api('/json')).find(t => t.type === 'page'); } catch {} }
const ws = new WebSocket(a.webSocketDebuggerUrl); await new Promise(r => ws.onopen = r);
let n = 0; const espera = new Map();
ws.onmessage = e => { const m = JSON.parse(e.data); espera.get(m.id)?.(m.result); espera.delete(m.id); };
const cdp = (method, params = {}) => new Promise(r => { espera.set(++n, r); ws.send(JSON.stringify({id: n, method, params})); });
const js = async expression => { const r = await cdp('Runtime.evaluate', {expression, awaitPromise: true, returnByValue: true, userGesture: true}); assert(!r.exceptionDetails, r.exceptionDetails?.exception?.description); return r.result.value; };
const entrar = async url => {
  await cdp('Page.navigate', {url: 'about:blank'}); await cdp('Page.navigate', {url});
  await ate('página pronta', () => js(`typeof fontes === 'object' && !!$('entrar').onsubmit`).catch(() => false));
  await js(`$('nome').value='Leo';$('entrar').requestSubmit()`);
};
const escolher = () => ate('página oferece a transmissão', () => js(`!!document.querySelector('#escolha button') && (document.querySelector('#escolha button').click(), true)`));
const vendo = () => js(`[...fontes.values()].some(f => f.ligada && f.v.videoWidth > 0)`);

// Perguntar antes: ninguém assiste sem a resposta.
rodar('Bia', ['--assistir', link]);
await ate('Bia pede', () => /"Bia", false/.test(pedidos('Ana')));
await ate('Bia sabe que espera', () => /Some\("esperando"\)/.test(saidas.Bia));
assert(!assiste('Bia'));
mandar('Ana', 'deixar');
await ate('Bia assiste', () => assiste('Bia'));
await entrar(link); await escolher();
await ate('página pede', () => /"Leo", false/.test(pedidos('Ana')));
await ate('página sabe que espera', () => js(`/^Esperando/.test(document.querySelector('.fonte .recado span')?.textContent || document.querySelector('.fonte .recado')?.textContent || '')`));
const [pessoa, par] = await js(`(() => { const f = [...fontes.values()].find(f => f.quem === 'Ana'); return [f.pessoa, !!fichas.get(f.id)?.par]; })()`);
assert(/^[0-9a-f]{32}$/.test(pessoa) && par, 'a página sabe quem é a Ana e fala com ela em particular');
mandar('Ana', 'recusar');
await ate('página ouve que não há lugar', () => js(`[...lotadas.values()].join() === 'lugares ocupados'`));
assert(!await vendo());

if (velho) {
  rodar('Velma', ['--assistir', link], velho);
  await ate('quem usa a 1.5.2 também pede', () => /"Velma", false/.test(pedidos('Ana')));
  mandar('Ana', 'deixar');
  await ate('a 1.5.2 assiste à nova', () => assiste('Velma'));
  const dela = await linkDe('Vera');
  rodar('Caco', ['--assistir', dela]);
  await ate('a nova assiste à 1.5.2', () => assiste('Caco'));
  await entrar(dela); await escolher();
  await ate('a página assiste à 1.5.2', vendo);
  assert.equal(await js(`[...fontes.values()].find(f => f.quem === 'Vera').pessoa`), '');
}

// Sala fechada: quem estava fica; quem chega espera.
await entrar(link); await ate('página na sala', () => js(`fontes.size > 0`));
await dorme(1500);
mandar('Ana', 'quem-ve todos'); mandar('Ana', 'fechar');
await ate('a página recebe as regras', () => js(`regras.fechada && !deFora && regras.dentro.length >= 2`));
rodar('Duda', ['--assistir', link]);
await ate('Duda pede para entrar', () => /"Duda", true/.test(pedidos('Ana')));
await ate('Duda sabe que espera', () => /esperando aprovação/.test(saidas.Duda));
assert(!/Ana \(/.test(saidas.Duda), 'de fora não se vê quem transmite');
await dorme(4000);
assert(/esperando aprovação\nna sala: \[\]/.test(saidas.Duda) && /"Duda", true/.test(pedidos('Ana')), 'de fora não se vê quem está, e o pedido não some');
mandar('Ana', 'deixar');
await ate('Duda entra e assiste', () => assiste('Duda'));
await entrar(link); await escolher();
// Aprovada na sala, mas quem transmite já tinha dito que não: recarregar não muda isso.
await ate('página volta à sala e continua sem poder assistir', () => js(`!deFora && [...lotadas.values()].join() === 'lugares ocupados'`));
// Outra identidade é outra pessoa.
await js(`new Promise(r => { const a = indexedDB.deleteDatabase('cyberspace'); a.onsuccess = a.onerror = r; })`);
await entrar(link);
await ate('identidade nova espera', async () => await js(`$('titulo').textContent`) === 'Esperando aprovação');
assert.equal(await js(`document.querySelectorAll('#escolha button').length`), 0);
await ate('e pede para entrar', () => /"Leo", true/.test(pedidos('Ana')));
mandar('Ana', 'deixar');
await escolher();
await ate('página aprovada assiste', vendo);
// Tirar alguém: a sala muda de código e quem fica vai junto. Que o tirado não o recebe,
// quem prova é o teste de unidade em src/sala.rs.
const antes = await js('segredo');
mandar('Ana', 'tirar Bia');
await ate('a página segue o código novo e entra sozinha', () => js(`segredo !== '${antes}' && /^[0-9a-z]{5}-[0-9a-z]{5}$/.test(segredo) && !!chave && linhas.length > 0`).catch(() => false));
assert.equal(await js('donoDaSala'), pessoa, 'e sabe de quem são as regras de lá');
console.log('pessoas: tudo certo');
process.exit(0);
