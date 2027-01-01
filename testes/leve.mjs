// A segunda qualidade: desligada não muda nada; ligada, quem pede ou quem perde
// pacotes recebe a menor, e o outro continua na cheia.
// uso: node leve.mjs <navegador> <cyberstand>   (a perda usa iptables, com sudo)
import {spawn, execFileSync} from 'node:child_process';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {abrirNavegador} from './abrir-navegador.mjs';

const [,, navegador, app] = process.argv;
const pasta = fs.mkdtempSync(path.join(os.tmpdir(), 'arq-')), dorme = ms => new Promise(r => setTimeout(r, ms));
// BROKER="mqtt://host:porta ws://host:porta" usa um servidor de encontro próprio.
const [b, w] = (process.env.BROKER || '').split(' ');
fs.writeFileSync(`${pasta}/a.json`, JSON.stringify({nome: 'Ana', copia: 'ana', pagina: 'local', altura_max: 1080, fps: 30, kbps: 6000, clipes: false, ...(b ? {brokers: [{app: b, web: w}]} : {})}));
let visto = '';
const ana = spawn(app, ['--transmitir', 'teste'], {env: {...process.env, CYBERSTAND_CONFIG: `${pasta}/a.json`, CYBERSTAND_SOM: 'fakesink'}, stdio: ['pipe', 'pipe', 'pipe']});
for (const s of [ana.stdout, ana.stderr]) s.on('data', d => visto += d);
const regra = [];
const iptables = (...a) => execFileSync(process.getuid() ? 'sudo' : 'iptables', [...(process.getuid() ? ['-n', 'iptables'] : []), ...a]);
const semPerda = () => { if (regra.length) iptables('-D', ...regra.splice(0)); };
process.on('exit', c => { ana.kill(); try { semPerda(); } catch {} if (c) console.log(visto.split('\n').filter(l => !/^(rabiscos|pedidos)/.test(l)).slice(-30).join('\n')); });
async function ate(oque, f, limite = 30) {
  const t = Date.now(); let r;
  while (!(r = await f())) { assert(Date.now() - t < limite * 1000, `passou de ${limite} s esperando: ${oque}`); await dorme(150); }
  console.log(`${oque}: ${((Date.now() - t) / 1000).toFixed(1)} s`); return r;
}
const api = abrirNavegador(navegador, `${pasta}/p`, ['--no-sandbox', '--mute-audio', '--autoplay-policy=no-user-gesture-required', '--disable-background-timer-throttling', '--disable-renderer-backgrounding', '--disable-backgrounding-occluded-windows', '--disable-features=WebRtcHideLocalIpsWithMdns']);
const link = await ate('no ar', () => visto.match(/^http\S+/m)?.[0]);

async function pagina(nome) {
  const a = await api('/json/new?about:blank', {method: 'PUT'});
  const ws = new WebSocket(a.webSocketDebuggerUrl); await new Promise(r => ws.onopen = r);
  let n = 0; const espera = new Map();
  ws.onmessage = e => { const m = JSON.parse(e.data); espera.get(m.id)?.(m.result); espera.delete(m.id); };
  const cdp = (method, params = {}) => new Promise(r => { espera.set(++n, r); ws.send(JSON.stringify({id: n, method, params})); });
  const js = async expression => { const r = await cdp('Runtime.evaluate', {expression, awaitPromise: true, returnByValue: true, userGesture: true}); assert(!r.exceptionDetails, r.exceptionDetails?.exception?.description); return r.result.value; };
  await cdp('Page.navigate', {url: link});
  await ate('página pronta', () => js(`typeof fontes === 'object' && !!$('entrar').onsubmit`).catch(() => false));
  // Cada pessoa é uma cópia, senão uma tomaria o lugar da outra.
  await js(`copia='${nome}';$('nome').value='${nome}';$('entrar').requestSubmit()`);
  const altura = () => js(`[...fontes.values()].find(f => f.quem === 'Ana')?.v.videoHeight || 0`);
  await ate(`${nome} vendo em 1080p`, async () => { await js(`document.querySelector('#escolha button')?.click()`); return await altura() === 1080; }, 40);
  const quadros = () => js(`[...fontes.values()].find(f => f.quem === 'Ana').v.getVideoPlaybackQuality().totalVideoFrames`);
  const porta = () => js(`(async()=>{const s=[...(await [...fontes.values()].find(f => f.quem === 'Ana').pc.getStats()).values()],t=s.find(x=>x.type==='transport'),p=s.find(x=>x.id===t.selectedCandidatePairId);return s.find(x=>x.id===p.localCandidateId).port})()`);
  return {js, altura, quadros, porta, leve: () => js(`!document.querySelector('#grade .leve').hidden`), clicar: () => js(`document.querySelector('#grade .leve').click()`)};
}
const leo = await pagina('Leo'), bia = await pagina('Bia');
assert(!await leo.leve(), 'desligada por padrão: ninguém a vê');

ana.stdin.write('leve\n');
await ate('opção aparece', async () => await leo.leve() && await bia.leve());
await leo.clicar();
await ate('Leo na leve', async () => await leo.altura() === 720, 15);
const correndo = async (quem, p) => { const q = await p.quadros(); await ate(`${quem} com a imagem correndo`, async () => await p.quadros() > q + 30, 10); };
await correndo('Leo', leo); await correndo('Bia', bia);
assert.equal(await bia.altura(), 1080, 'a Bia segue na cheia');
await leo.clicar();
await ate('Leo de volta à cheia', async () => await leo.altura() === 1080, 15);
await ate('segunda codificação desligada', () => /qualidade leve desligada/.test(visto));
await correndo('Leo', leo);

// Só a Bia perde pacotes: ela muda sozinha, e o bitrate da cheia não desce.
regra.push('OUTPUT', '-p', 'udp', '--dport', String(await bia.porta()), '-m', 'statistic', '--mode', 'random', '--probability', '0.15', '-j', 'DROP');
iptables('-I', ...regra);
await ate('Bia na leve sozinha', () => /qualidade Leve$/m.test(visto), 40);
await ate('Bia em 720p', async () => await bia.altura() === 720, 20);
assert.equal(await leo.altura(), 1080, 'o Leo segue na cheia');
const mbps = [...visto.matchAll(/fps, (\d+) kbps/g)].map(m => +m[1]).filter(k => k);
assert(Math.min(...mbps) === 6000, `a cheia não pode recuar por causa da Bia (${Math.min(...mbps)})`);
semPerda();
// Remontar a captura com alguém na leve não deixa ninguém sem imagem.
const ligadas = () => visto.match(/qualidade leve ligada/g).length, antes = ligadas();
ana.stdin.write('refazer\n');
await ate('leve remontada com a captura', () => ligadas() > antes);
await ate('Bia segue na leve', async () => await bia.altura() === 720);
await correndo('Bia', bia); await correndo('Leo', leo);
ana.stdin.write('leve nao\n');
await ate('desligar devolve a Bia à cheia', async () => await bia.altura() === 1080 && !await bia.leve(), 15);
await correndo('Bia', bia); await correndo('Leo', leo);
console.log('ok');
process.exit(0);
