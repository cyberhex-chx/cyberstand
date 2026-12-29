// Duas janelas do navegador tocam tons diferentes; só o da aba escolhida pode
// chegar a quem assiste. uso: node aba.mjs <navegador> <link da sala> <url da janelinha>
import {spawn} from 'node:child_process';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const [,, navegador, link, janelinha] = process.argv;
const perfil = fs.mkdtempSync(path.join(os.tmpdir(), 'arq-'));
// --mute-audio calaria também o que se captura; este só desliga a saída.
const b = spawn(navegador, ['--headless=new', '--disable-audio-output', '--no-first-run', '--autoplay-policy=no-user-gesture-required',
  '--auto-select-tab-capture-source-by-title=Tom escolhido', `--user-data-dir=${perfil}`, '--remote-debugging-port=9335', 'about:blank'], {stdio: 'ignore'});
process.on('exit', () => b.kill());
const dorme = ms => new Promise(r => setTimeout(r, ms));
let v;
for (let i = 0; i < 100 && !v; i++) { await dorme(200); try { v = await (await fetch('http://127.0.0.1:9335/json/version')).json(); } catch {} }
assert(v, 'o navegador não abriu');
const ws = new WebSocket(v.webSocketDebuggerUrl); await new Promise(r => ws.onopen = r);
let n = 0; const espera = new Map();
ws.onmessage = e => { const m = JSON.parse(e.data); espera.get(m.id)?.(m); espera.delete(m.id); };
const cdp = (method, params = {}, sessionId) => new Promise((r, x) => { espera.set(++n, m => m.error ? x(new Error(method + ': ' + m.error.message)) : r(m.result)); ws.send(JSON.stringify({id: n, method, params, sessionId})); });
const abrir = async url => { const {targetId} = await cdp('Target.createTarget', {url, newWindow: true}); return {targetId, s: (await cdp('Target.attachToTarget', {targetId, flatten: true})).sessionId}; };
const js = async (p, expression) => { const r = await cdp('Runtime.evaluate', {expression, awaitPromise: true, returnByValue: true, userGesture: true}, p.s); assert(!r.exceptionDetails, r.exceptionDetails?.exception?.description); return r.result.value; };
const ate = async (s, oque, f) => { const t = Date.now(); let r; while (!(r = await f())) { assert(Date.now() - t < s * 1000, `passou de ${s} s esperando: ${oque}`); await dorme(200); } console.log(`${oque}: ${((Date.now() - t) / 1000).toFixed(1)} s`); return r; };
const tom = (titulo, hz) => 'data:text/html,' + encodeURIComponent(`<title>${titulo}</title><script>const c=new AudioContext(),o=c.createOscillator(),g=c.createGain();o.frequency.value=${hz};g.gain.value=.1;o.connect(g).connect(c.destination);o.start()</script>`);

const escolhida = await abrir(tom('Tom escolhido', 440)); await abrir(tom('Tom de outra janela', 1000));
const amigo = await abrir(link);
await ate(20, 'página da sala', () => js(amigo, `typeof fontes==='object'&&!!document.getElementById('entrar').onsubmit`).catch(() => false));
await js(amigo, `$('nome').value='Robô';$('entrar').requestSubmit()`);
await ate(40, 'vendo', () => js(amigo, `[...fontes.values()].some(f=>f.ligada&&f.v.srcObject)`));
await js(amigo, `(()=>{const c=new AudioContext();window.an=c.createAnalyser();an.fftSize=8192;an.smoothingTimeConstant=0;window.orig=c.createMediaStreamSource([...fontes.values()].find(f=>f.v.srcObject).v.srcObject);orig.connect(an);
  window.db=()=>{const d=new Float32Array(an.frequencyBinCount);an.getFloatFrequencyData(d);const m=hz=>{const i=Math.round(hz*8192/c.sampleRate);return Math.round(Math.max(-200,...d.slice(i-3,i+4)))};return [m(440),m(1000)]}})()`);
const ouvir = () => js(amigo, 'db()');
const ouve = async () => { const [a, b] = await ouvir(); return a > -70 && [a, b]; }, mudo = async () => { const [a, b] = await ouvir(); return a < -90 && [a, b]; };
await dorme(500);
assert(await mudo(), 'antes da escolha não pode ir som nenhum');
const j = await abrir(janelinha);
await ate(10, 'janelinha', () => js(j, `typeof escolher==='function'`).catch(() => false));
await js(j, `escolher()`);
assert.equal(await js(j, `$('erro').textContent`), '');
let r = await ate(15, 'som da aba', ouve);
await dorme(1000); r = await ouvir();
console.log(`escolhida ${r[0]} dB, outra janela ${r[1]} dB`);
assert(r[0] - r[1] > 40, 'vazou o som da outra janela');
// Minimizada, como a pessoa vai deixar.
const {windowId} = await cdp('Browser.getWindowForTarget', {targetId: j.targetId});
await cdp('Browser.setWindowBounds', {windowId, bounds: {windowState: 'minimized'}});
let baixos = 0;
for (let i = 0; i < 40; i++) { await dorme(100); if (!(await ouve())) baixos++; }
console.log(`minimizada: ${baixos} de 40 medidas sem o tom`);
assert(baixos <= 2);
// Fechou: silêncio, e nunca o navegador inteiro.
await cdp('Target.closeTarget', {targetId: j.targetId});
r = await ate(5, 'silêncio ao fechar', mudo);
assert(r[1] < -90);
console.log('som de uma aba: OK');
process.exit(0);
