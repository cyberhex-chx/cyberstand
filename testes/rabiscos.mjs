// Quem assiste rabisca na tela de quem deixa, e todos veem.
// uso: node rabiscos.mjs <navegador> <cyberstand> [pasta para as imagens]
import {spawn} from 'node:child_process';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import {abrirNavegador} from './abrir-navegador.mjs';

const [,, navegador, app, imagens] = process.argv;
const pasta = fs.mkdtempSync(path.join(os.tmpdir(), 'arq-')), dorme = ms => new Promise(r => setTimeout(r, ms));
const servidor = http.createServer((q, r) => { r.writeHead(200, {'content-type': 'text/html; charset=utf-8'}); r.end(fs.readFileSync('web/index.html')); }).listen(0, '127.0.0.1');
await new Promise(r => servidor.on('listening', r));
const apps = {}, saidas = {};
process.on('exit', c => { Object.values(apps).forEach(f => f.kill()); if (c) for (const [n, t] of Object.entries(saidas)) console.log(`--- ${n}\n${t.split('\n').slice(-15).join('\n')}`); });
function rodar(nome, args) {
  fs.writeFileSync(`${pasta}/${nome}.json`, JSON.stringify({nome, copia: nome}));
  const f = apps[nome] = spawn(app, args, {env: {...process.env, CYBERSTAND_CONFIG: `${pasta}/${nome}.json`, CYBERSTAND_SOM: 'fakesink'}, stdio: ['pipe', 'pipe', 'pipe']});
  saidas[nome] = ''; for (const s of [f.stdout, f.stderr]) s.on('data', d => saidas[nome] += d);
}
async function ate(oque, f, limite = 40) {
  const t = Date.now(); let r;
  while (!(r = await f())) { assert(Date.now() - t < limite * 1000, `passou de ${limite} s esperando: ${oque}`); await dorme(100); }
  console.log(`${oque}: ${((Date.now() - t) / 1000).toFixed(1)} s`); return r;
}
const api = abrirNavegador(navegador, `${pasta}/p`, ['--mute-audio', '--autoplay-policy=no-user-gesture-required', '--window-size=1280,800', '--disable-background-timer-throttling', '--disable-renderer-backgrounding', '--disable-backgrounding-occluded-windows']);
async function pagina(nome, link) {
  let a;
  for (let i = 0; i < 80 && !a; i++) { await dorme(250); try { a = await api('/json/new?about:blank', {method: 'PUT'}); } catch {} }
  const ws = new WebSocket(a.webSocketDebuggerUrl); await new Promise(r => ws.onopen = r);
  let n = 0; const espera = new Map();
  ws.onmessage = e => { const m = JSON.parse(e.data); espera.get(m.id)?.(m.result); espera.delete(m.id); };
  const cdp = (method, params = {}) => new Promise(r => { espera.set(++n, r); ws.send(JSON.stringify({id: n, method, params})); });
  const js = async expression => { const r = await cdp('Runtime.evaluate', {expression, awaitPromise: true, returnByValue: true, userGesture: true}); assert(!r.exceptionDetails, r.exceptionDetails?.exception?.description); return r.result.value; };
  await cdp('Page.navigate', {url: link});
  await ate(`página de ${nome}`, () => js(`typeof fontes === 'object' && !!$('entrar').onsubmit`).catch(() => false));
  await js(`$('nome').value='${nome}';$('entrar').requestSubmit()`);
  await ate(`${nome} vendo`, () => js(`document.querySelector('#escolha button')?.click();[...fontes.values()].some(f => f.ligada && f.v.videoWidth > 0)`));
  await js('void (window.f = [...fontes.values()].find(f => f.app))');
  return {js, cdp};
}
const ultimo = quem => saidas[quem].split('\n').filter(l => l.startsWith('rabiscos: ')).at(-1) || '';

rodar('Ana', ['--transmitir', 'teste']);
const link = `http://localhost:${servidor.address().port}/#` + (await ate('link', () => /https?:\S+#\S+/.exec(saidas.Ana)?.[0])).split('#')[1];
rodar('Bia', ['--assistir', link]);
const caio = await pagina('Caio', link), leo = await pagina('Leo', link);
await ate('app vendo', () => /[1-9][0-9]* fps, .*ligada true/.test(saidas.Bia));
assert(await leo.js(`f.lousa.botao.hidden`), 'desligado até quem transmite deixar');
apps.Ana.stdin.write('rabiscos 6\n');
await ate('botão de rabiscar', () => leo.js(`!f.lousa.botao.hidden`));

const mouse = (type, x, y) => leo.cdp('Input.dispatchMouseEvent', {type, x, y, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1});
const em = async (x, y) => { const [l, t, w, h] = await leo.js(`(() => { const r = f.lousa.tela.getBoundingClientRect(), [x, y, w, h] = f.lousa.lugar(); return [r.x + x, r.y + y, w, h]; })()`); return [l + x * w, t + y * h]; };
const riscar = async (...v) => { for (const [i, p] of v.entries()) { await mouse(i ? 'mouseMoved' : 'mousePressed', ...await em(...p)); await dorme(20); } await mouse('mouseReleased', ...await em(...v.at(-1))); };
const tinta = (x, y) => leo.js(`new Promise(r => requestAnimationFrame(() => requestAnimationFrame(() => { const t = f.lousa.tela, [a, b, w, h] = f.lousa.lugar(), k = t.width / t.clientWidth; r([...t.getContext('2d').getImageData((a + ${x} * w) * k, (b + ${y} * h) * k, 1, 1).data]); })))`);

await riscar([.2, .3], [.4, .3]);
assert.equal(await leo.js('f.lousa.riscos.length'), 0, 'sem pegar a caneta, clicar no vídeo não desenha');
await leo.js(`f.lousa.botao.click(); const c = f.lousa.estojo.querySelector('.tinta'); c.value = '#3060ff'; c.oninput({target: c}); const p = f.lousa.estojo.querySelector('.ponta'); p.value = 20; p.oninput({target: p})`);
await riscar([.2, .3], [.3, .3], [.4, .3], [.5, .3]);
assert.deepEqual(await tinta(.35, .3), [0x30, 0x60, 0xff, 255], 'aparece na hora para quem desenha');
assert.deepEqual(await tinta(.35, .4), [0, 0, 0, 0]);
if (imagens) fs.writeFileSync(path.join(imagens, 'web-rabisco.png'), Buffer.from((await leo.cdp('Page.captureScreenshot')).data, 'base64'));
const certo = /4 pontos \[48, 96, 255\] 185/;
await ate('quem transmite vê', () => certo.test(ultimo('Ana')), 5);
await ate('outro app vê', () => certo.test(ultimo('Bia')), 5);
const caioVe = () => caio.js(`f.lousa.riscos.map(r => [r.c, r.g, f.lousa.pontos(r).length])`);
await ate('outra página vê', async () => JSON.stringify(await caioVe()) === '[["3060ff",185,4]]', 5);
const pontos = await caio.js('f.lousa.pontos(f.lousa.riscos[0])');
assert(Math.abs(pontos[0][0] - 2000) < 20 && Math.abs(pontos[3][0] - 5000) < 20 && pontos.every(p => Math.abs(p[1] - 3000) < 20), JSON.stringify(pontos));

// Um segundo risco: a borracha leva só o que toca, e só os próprios.
await riscar([.2, .6], [.5, .6]);
apps.Bia.stdin.write('riscar\n');
await ate('risco do app na página', () => leo.js(`f.lousa.riscos.length === 3 && f.lousa.riscos.some(r => r.quem && r.c === '00ff00')`), 5);
await leo.js(`f.lousa.estojo.querySelector('.borracha').click()`);
await riscar([.35, .5], [.35, .6], [.3, .55]);
assert.equal(await leo.js('f.lousa.riscos.length'), 2);
await ate('apagado também nos outros', async () => (await caioVe()).length === 2, 5);
await ate('some sozinho em 6 s', async () => (await caioVe()).length === 0 && ultimo('Ana') === 'rabiscos: []' && await leo.js('f.lousa.riscos.length === 0'), 9);
assert.deepEqual(await tinta(.35, .3), [0, 0, 0, 0]);

await leo.js(`f.lousa.estojo.querySelector('.borracha').click()`);
await riscar([.2, .3], [.5, .3]); await ate('de novo', async () => (await caioVe()).length === 1, 5);
apps.Ana.stdin.write('limpar\n');
await ate('quem transmite limpa', async () => (await caioVe()).length === 0 && await leo.js('f.lousa.riscos.length === 0'), 5);
await ate('no app também', () => ultimo('Bia') === 'rabiscos: []', 5);
await riscar([.2, .3], [.5, .3]);
apps.Ana.stdin.write('rabiscos não\n');
await ate('desligado, some a caneta e o que havia', () => leo.js(`f.lousa.botao.hidden && !f.lousa.usando && f.lousa.estojo.hidden && !f.lousa.riscos.length`), 5);
console.log('rabiscos: tudo certo');
process.exit(0);
