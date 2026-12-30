// A página transmite a câmera, como no app do Android; o app do computador e
// outra página assistem. uso: node camera.mjs <navegador> <cyberstand>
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
const letra = () => '0123456789abcdefghjkmnpqrstvwxyz'[Math.floor(Math.random() * 32)], cinco = () => Array.from({length: 5}, letra).join('');
const link = `http://localhost:${servidor.address().port}/#${cinco()}-${cinco()}`;
const api = abrirNavegador(navegador, `${pasta}/p`, ['--mute-audio', '--autoplay-policy=no-user-gesture-required', '--use-fake-device-for-media-stream',
  '--use-fake-ui-for-media-stream', '--disable-background-timer-throttling', '--disable-renderer-backgrounding', '--disable-backgrounding-occluded-windows']);
let visto = '', pc;
process.on('exit', c => { pc?.kill(); if (c) console.log(visto.split('\n').slice(-25).join('\n')); });

async function pagina(nome, agente) {
  let a;
  for (let i = 0; i < 80 && !a; i++) { await dorme(250); try { a = await api('/json/new?about:blank', {method: 'PUT'}); } catch {} }
  assert(a, 'o navegador não abriu');
  const ws = new WebSocket(a.webSocketDebuggerUrl); await new Promise(r => ws.onopen = r);
  let n = 0; const espera = new Map();
  ws.onmessage = e => { const m = JSON.parse(e.data); espera.get(m.id)?.(m.result); espera.delete(m.id); };
  const cdp = (method, params = {}) => new Promise(r => { espera.set(++n, r); ws.send(JSON.stringify({id: n, method, params})); });
  const js = async expression => { const r = await cdp('Runtime.evaluate', {expression, awaitPromise: true, returnByValue: true, userGesture: true}); assert(!r.exceptionDetails, r.exceptionDetails?.exception?.description); return r.result.value; };
  if (agente) await cdp('Emulation.setUserAgentOverride', {userAgent: agente});
  await cdp('Page.navigate', {url: link});
  await ate('página pronta', () => js(`typeof fontes === 'object' && !!$('entrar').onsubmit`).catch(() => false));
  await js(`$('nome').value='${nome}';$('entrar').requestSubmit()`);
  return js;
}
async function ate(oque, f, limite = 30) {
  const t = Date.now(); let r;
  while (!(r = await f())) { assert(Date.now() - t < limite * 1000, `passou de ${limite} s esperando: ${oque}`); await dorme(150); }
  console.log(`${oque}: ${((Date.now() - t) / 1000).toFixed(1)} s`); return r;
}

const cel = await pagina('Celular', 'Mozilla/5.0 (Linux; Android 16) Mobile cyberstand-android');
await ate('botão da câmera', () => cel(`!$('transmitir').hidden && linhas.some(l => l.pronto)`));
assert(!await cel(`!$('ponte').hidden`), 'dentro do app não se oferece abrir no app');
await cel(`$('transmitir').click()`);
await ate('câmera no ar', () => cel(`!$('minha').hidden && camera.linhas.some(l => l.pronto)`)).catch(async e => { console.log(await cel(`$('detalhe').textContent`)); throw e; });

fs.writeFileSync(`${pasta}/b.json`, '{"nome":"Bia","copia":"bia"}');
pc = spawn(app, ['--assistir', link], {env: {...process.env, CYBERSTAND_CONFIG: `${pasta}/b.json`, CYBERSTAND_SOM: 'fakesink'}, stdio: ['pipe', 'pipe', 'pipe']});
for (const s of [pc.stdout, pc.stderr]) s.on('data', d => visto += d);
const web = await pagina('Leo');
assert(await web(`$('transmitir').hidden`), 'fora do app a câmera não aparece');
const correndo = () => /[1-9][0-9]* fps, .*ligada true/.test(visto);
await ate('app do computador vendo', correndo);
await ate('outra página vendo', () => web(`document.querySelector('#escolha button')?.click();[...fontes.values()].some(f => f.quem === 'Celular' && f.app === 'Câmera' && f.ligada && f.v.videoWidth > 0)`));
await ate('contagem', () => cel(`$('minha').querySelector('p').textContent === '2 pessoas assistindo'`));

const energia = () => web(`(async()=>(await [...fontes.values()].find(f => f.quem === 'Celular').medir()).energia)()`);
await ate('som mudo chegando', async () => await energia() !== undefined); await dorme(1000); const mudo = await energia();
assert(mudo < 1e-6, `o microfone deveria começar desligado (${mudo})`);
await cel(`$('microfone').click()`);
await ate('som do microfone', async () => await energia() > 1e-4);
await cel(`$('microfone').click()`);
await ate('microfone desligado', () => cel(`!camera.microfone`));

const quadros = () => web(`(async()=>(await [...fontes.values()].find(f => f.quem === 'Celular').medir())?.quadros || 0)()`);
await cel(`$('virar').click()`);
await ate('câmera virada', () => cel(`camera.frente && camera.video.readyState === 'live' && !camera.abrindo`));
const antes = await quadros(); await ate('imagem segue depois de virar', async () => await quadros() > antes + 20);

// A qualidade se troca no ar, sem ninguém cair, e fica guardada.
assert.equal(await web(`[...fontes.values()].find(f => f.quem === 'Celular').v.videoHeight`), 720);
await cel(`$('qualidade').click(); $('altura').value = '1080'; $('altura').onchange()`);
await ate('câmera em 1080p', () => web(`[...fontes.values()].find(f => f.quem === 'Celular').v.videoHeight === 1080`));
assert(/1920×1080/.test(await cel(`$('envioagora').textContent`)));
await cel(`$('mbps').value = '5'; $('mbps').onchange()`);
await ate('bitrate escolhido', () => cel(`[...camera.plateia.values()].filter(p => p.video).every(p => p.video.getParameters().encodings[0].maxBitrate === 5e6)`));
assert.deepEqual(await cel(`$('enviopronto').click(), [localStorage['envio:altura'], localStorage['envio:mbps'], $('envio').open]`), ['1080', '5', false]);
visto = ''; await ate('app do computador segue vendo', correndo);

await dorme(6000);
pc.stdin.write(`clipe ${pasta}/visto.mp4\n`);
await ate('clipe no computador', () => /clipe: Ok/.test(visto));

await cel(`$('parar').click()`);
await ate('saiu do ar na página', () => web(`!!$('tela').hidden && [...fontes.values()].every(f => !f.app)`));
await dorme(1500); visto = '';
await cel(`$('transmitir').click()`);
await ate('de volta ao ar', () => web(`[...fontes.values()].some(f => f.app === 'Câmera')`));
await ate('app do computador vendo de novo', correndo);
assert(await web(`[...fontes.values()].every(f => !f.quero && !f.pc)`), 'outra transmissão não abre sozinha');
await ate('outra página escolhe de novo', () => web(`document.querySelector('#escolha button')?.click();[...fontes.values()].some(f => f.app === 'Câmera' && f.ligada)`));
console.log('câmera: OK'); process.exit(0);
