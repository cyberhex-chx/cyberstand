// Sala com nome e senha: sem a certa, nem o app nem a página entendem a sala;
// com ela, os dois assistem. uso: node senha.mjs <navegador> <cyberstand>
import {spawn} from 'node:child_process';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import {abrirNavegador} from './abrir-navegador.mjs';

const [,, navegador, app] = process.argv;
const pasta = fs.mkdtempSync(path.join(os.tmpdir(), 'arq-')), dorme = ms => new Promise(r => setTimeout(r, ms));
const servidor = http.createServer((q, r) => { r.writeHead(200, {'content-type': 'text/html; charset=utf-8'}); r.end(fs.readFileSync('web/index.html')); }).listen(0, '127.0.0.1');
await new Promise(r => servidor.on('listening', r));
const filhos = [], saidas = {};
process.on('exit', c => { filhos.forEach(f => f.kill()); if (c) for (const [n, t] of Object.entries(saidas)) console.log(`--- ${n}\n${t.split('\n').slice(-15).join('\n')}`); });
function rodar(nome, args, senha) {
  fs.writeFileSync(`${pasta}/${nome}.json`, JSON.stringify({nome, copia: nome}));
  const env = {...process.env, CYBERSTAND_CONFIG: `${pasta}/${nome}.json`, CYBERSTAND_SOM: 'fakesink'};
  if (senha) env.CYBERSTAND_SENHA = senha;
  const f = spawn(app, args, {env, stdio: ['pipe', 'pipe', 'pipe']});
  saidas[nome] = ''; for (const s of [f.stdout, f.stderr]) s.on('data', d => saidas[nome] += d);
  filhos.push(f);
}
async function ate(oque, f, limite = 40) {
  const t = Date.now(); let r;
  while (!(r = await f())) { assert(Date.now() - t < limite * 1000, `passou de ${limite} s esperando: ${oque}`); await dorme(150); }
  console.log(`${oque}: ${((Date.now() - t) / 1000).toFixed(1)} s`); return r;
}

rodar('Ana', ['--transmitir', 'teste'], 'maçã verde');
const original = await ate('link', () => /https?:\S+#\S+/.exec(saidas.Ana)?.[0]);
assert(/&senha$/.test(original) && !/ma/.test(original.split('#')[1].split('&')[1].replace('senha', '')), original);
const link = `http://localhost:${servidor.address().port}/#${original.split('#')[1]}`;
rodar('Certa', ['--assistir', link], ' maçã verde ');
rodar('Errada', ['--assistir', link], 'maçã');
rodar('Nenhuma', ['--assistir', link.replace('&senha', '')]);

const api = abrirNavegador(navegador, `${pasta}/p`, ['--mute-audio', '--autoplay-policy=no-user-gesture-required']);
let a;
for (let i = 0; i < 80 && !a; i++) { await dorme(250); try { a = (await api('/json')).find(t => t.type === 'page'); } catch {} }
const ws = new WebSocket(a.webSocketDebuggerUrl); await new Promise(r => ws.onopen = r);
let n = 0; const espera = new Map();
ws.onmessage = e => { const m = JSON.parse(e.data); espera.get(m.id)?.(m.result); espera.delete(m.id); };
const cdp = (method, params = {}) => new Promise(r => { espera.set(++n, r); ws.send(JSON.stringify({id: n, method, params})); });
const js = async expression => { const r = await cdp('Runtime.evaluate', {expression, awaitPromise: true, returnByValue: true, userGesture: true}); assert(!r.exceptionDetails, r.exceptionDetails?.exception?.description); return r.result.value; };
const abrir = async url => { await cdp('Page.navigate', {url: 'about:blank'}); await cdp('Page.navigate', {url}); await ate('página pronta', () => js(`typeof fontes === 'object' && !!$('entrar').onsubmit`).catch(() => false)); };
const titulo = () => js(`$('titulo').textContent`), vendo = () => js(`document.querySelector('#escolha button')?.click();[...fontes.values()].some(f => f.ligada && f.v.videoWidth > 0)`);

// O link sem o aviso: só se descobre a senha ouvindo a sala.
await abrir(link.replace('&senha', ''));
assert(await js(`$('senha').hidden`));
await js(`$('nome').value='Leo';$('entrar').requestSubmit()`);
await ate('página pede a senha', async () => await titulo() === 'Esta sala tem senha' && !await js(`$('senha').hidden`));
await js(`$('senha').value='maçã';$('entrar').requestSubmit()`);
await ate('página recusa a errada', async () => await titulo() === 'A senha não confere');
assert(!await js(`!!chave || linhas.length`), 'as conexões da tentativa anterior se fecham');
// A mesma palavra com os acentos separados, como alguns teclados mandam.
await js(`$('senha').value=' maçã verde '.normalize('NFD');$('entrar').requestSubmit()`);
// Entrar não basta: só se assiste ao que se escolhe.
await ate('página oferece a transmissão', () => js(`!!document.querySelector('#escolha button')`));
await dorme(1500);
assert(await js(`[...fontes.values()].every(f => !f.quero && !f.pc)`), 'nada abre sozinho');
await ate('página assiste', vendo);
await abrir(link);
assert.deepEqual(await js(`[$('senha').hidden, $('senha').value]`), [false, 'maçã verde'], 'a aba lembra a senha');
await js(`$('nome').value='Leo';$('entrar').requestSubmit()`);
await ate('página assiste de novo', vendo);
// Um aviso de pausa que ficou para trás num dos servidores, e um novo.
const pausada = () => js(`!document.querySelector('.fonte .pausada').hidden`), repete = h => js(`repetida({t: 'sala', de: 'x', h: ${h}})`);
assert.deepEqual([await repete(100000), await repete(100200), await repete(100150), await repete(100200)], [false, false, true, false], 'aviso atrasado não vale');
assert(!await pausada());
await js(`tratar({t: 'senha', de: 'x'})`);
assert.notEqual(await titulo(), 'A senha não confere', 'só quem criou a sala diz que a senha mudou');
await js(`tratar({t: 'senha', de: 'dono', '#': donoDaSala})`);
assert.deepEqual([await titulo(), await js('fontes.size'), await js(`$('entrar').hidden`)], ['A senha não confere', 0, false], 'quem criou a sala mudou a senha');

await ate('app com a senha assiste', () => /[1-9][0-9]* fps, .*ligada true/.test(saidas.Certa));
await ate('app com a errada percebe', () => /senha errada true/.test(saidas.Errada));
await ate('app sem senha percebe', () => /senha errada true/.test(saidas.Nenhuma));
for (const n of ['Errada', 'Nenhuma']) assert(!/ligada true|Ana/.test(saidas[n]), `${n} não vê nada da sala`);
assert(!/senha errada true/.test(saidas.Certa));
for (const [n, t] of Object.entries(saidas)) assert(!t.includes('maçã'), `a senha não aparece no que ${n} escreve`);
console.log('senha: tudo certo');
process.exit(0);
