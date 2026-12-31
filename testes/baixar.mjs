// A página oferece o app para o sistema de quem a abre, com e sem sala no
// endereço. uso: node baixar.mjs <navegador> [pasta para as imagens]
import assert from 'node:assert/strict';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import {abrirNavegador} from './abrir-navegador.mjs';

const [,, navegador, pasta] = process.argv, dorme = ms => new Promise(r => setTimeout(r, ms));
const servidor = http.createServer((q, r) => { r.writeHead(200, {'content-type': 'text/html; charset=utf-8'}); r.end(fs.readFileSync('web/index.html')); }).listen(0, '127.0.0.1');
await new Promise(r => servidor.on('listening', r));
const base = `http://localhost:${servidor.address().port}/`;
const api = abrirNavegador(navegador, fs.mkdtempSync(path.join(os.tmpdir(), 'arq-')), ['--window-size=1280,800']);
const alvo = (await api('/json')).find(t => t.type === 'page');
const ws = new WebSocket(alvo.webSocketDebuggerUrl); await new Promise(r => ws.onopen = r);
let n = 0; const espera = new Map();
ws.onmessage = e => { const m = JSON.parse(e.data); espera.get(m.id)?.(m.result); espera.delete(m.id); };
const cdp = (method, params = {}) => new Promise(r => { espera.set(++n, r); ws.send(JSON.stringify({id: n, method, params})); });
const js = async expression => { const r = await cdp('Runtime.evaluate', {expression, returnByValue: true}); assert(!r.exceptionDetails, r.exceptionDetails?.exception?.description); return r.result.value; };
async function abrir(url, userAgent) {
  await cdp('Emulation.setUserAgentOverride', {userAgent});
  await cdp('Page.navigate', {url: 'about:blank'}); await cdp('Page.navigate', {url});
  for (let i = 0; i < 100 && !(await js(`typeof sistema !== 'undefined' && document.readyState === 'complete'`).catch(() => false)); i++) await dorme(50);
}
const visivel = id => js(`$('${id}').getClientRects().length > 0`);
const arquivo = {Windows: 'cyberspace-windows-x64.exe', Linux: 'cyberspace-linux-x86_64.AppImage', Android: 'cyberspace-android.apk'};
const onde = s => 'https://github.com/cyberhex-chx/cyberstand/releases/latest/download/' + arquivo[s];

const casos = [
  ['Windows', 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/150.0 Safari/537.36'],
  ['Linux', 'Mozilla/5.0 (X11; Linux x86_64; rv:150.0) Gecko/20100101 Firefox/150.0'],
  // O do Android também diz "Linux".
  ['Android', 'Mozilla/5.0 (Linux; Android 16; Pixel 9) AppleWebKit/537.36 Chrome/150.0 Mobile Safari/537.36'],
  [null, 'Mozilla/5.0 (iPhone; CPU iPhone OS 19_0 like Mac OS X) AppleWebKit/605.1.15 Version/19.0 Mobile Safari/604.1'],
  [null, 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 Version/19.0 Safari/605.1.15'],
];
for (const [s, ua] of casos) {
  await abrir(base, ua);
  assert.equal(await js(`$('titulo').textContent`), 'Baixe o cyberspace.');
  assert.equal(await visivel('nome'), false, 'sem sala não há onde entrar');
  assert.equal(await visivel('baixarbotao'), !!s);
  if (s) assert.deepEqual(await js(`[$('baixarbotao').textContent, $('baixarbotao').href]`), ['Baixar para ' + s, onde(s)]);
  assert.deepEqual(await js(`[...$('outros').querySelectorAll('a')].map(a => [a.textContent, a.href])`), Object.keys(arquivo).filter(x => x !== s).map(x => [x, onde(x)]));
  if (pasta) fs.writeFileSync(path.join(pasta, `baixar-${s || (ua.includes('iPhone') ? 'iphone' : 'mac')}.png`), Buffer.from((await cdp('Page.captureScreenshot')).data, 'base64'));
  await abrir(base + '#k7m2p-9xq4t', ua);
  assert.deepEqual([await visivel('nome'), await visivel('baixar'), await visivel('ponte')], [true, false, !!s]);
  if (s) assert.deepEqual(await js(`[$('baixarja').textContent, $('baixarja').href]`), ['Baixar para ' + s, onde(s)]);
  if (pasta && s === 'Windows') fs.writeFileSync(path.join(pasta, 'baixar-sala.png'), Buffer.from((await cdp('Page.captureScreenshot')).data, 'base64'));
  console.log(`${s || 'sem app'}: certo`);
}
// Dentro do app do Android não se oferece baixá-lo.
const app = casos[2][1] + ' cyberstand-android/1';
await abrir(base + '#k7m2p-9xq4t', app); assert.equal(await visivel('ponte'), false);
await abrir(base, app); assert.deepEqual([await visivel('baixar'), await js(`document.querySelector('#lar h1').checkVisibility()`)], [false, true]);
console.log('baixar: OK');
process.exit(0);
