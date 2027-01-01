// Avatares, cores e quem assiste a cada transmissão, entre apps e página; e a
// conexão bloqueada, que se tenta de novo até dar certo ou a pessoa cancelar.
// uso: node avatar.mjs <navegador> <cyberstand> [cyberstand antigo] [pasta para as imagens]
import {spawn} from 'node:child_process';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import {abrirNavegador} from './abrir-navegador.mjs';

const [,, navegador, app, antigo, imagens] = process.argv;
const pasta = fs.mkdtempSync(path.join(os.tmpdir(), 'arq-')), dorme = ms => new Promise(r => setTimeout(r, ms));
const servidor = http.createServer((q, r) => { r.writeHead(200, {'content-type': 'text/html; charset=utf-8'}); r.end(fs.readFileSync('web/index.html')); }).listen(0, '127.0.0.1');
await new Promise(r => servidor.on('listening', r));
const filhos = [], saidas = {};
process.on('exit', c => { filhos.forEach(f => f.kill()); if (c) for (const [n, t] of Object.entries(saidas)) console.log(`--- ${n}\n${t.split('\n').slice(-15).join('\n')}`); });
function rodar(nome, args, cfg = {}, qual = app) {
  fs.writeFileSync(`${pasta}/${nome}.json`, JSON.stringify({nome, copia: nome, ...cfg}));
  const f = spawn(qual, args, {env: {...process.env, CYBERSTAND_CONFIG: `${pasta}/${nome}.json`, CYBERSTAND_SOM: 'fakesink'}, stdio: ['pipe', 'pipe', 'pipe']});
  saidas[nome] = ''; for (const s of [f.stdout, f.stderr]) s.on('data', d => saidas[nome] += d);
  filhos.push(f);
}
async function ate(oque, f, limite = 40) {
  const t = Date.now(); let r;
  while (!(r = await f())) { assert(Date.now() - t < limite * 1000, `passou de ${limite} s esperando: ${oque}`); await dorme(150); }
  console.log(`${oque}: ${((Date.now() - t) / 1000).toFixed(1)} s`); return r;
}

const api = abrirNavegador(navegador, `${pasta}/p`, ['--mute-audio', '--autoplay-policy=no-user-gesture-required', '--window-size=1280,800']);
let a;
for (let i = 0; i < 80 && !a; i++) { await dorme(250); try { a = (await api('/json')).find(t => t.type === 'page'); } catch {} }
const ws = new WebSocket(a.webSocketDebuggerUrl); await new Promise(r => ws.onopen = r);
let n = 0; const espera = new Map();
ws.onmessage = e => { const m = JSON.parse(e.data); espera.get(m.id)?.(m.result); espera.delete(m.id); };
const cdp = (method, params = {}) => new Promise(r => { espera.set(++n, r); ws.send(JSON.stringify({id: n, method, params})); });
const js = async expression => { const r = await cdp('Runtime.evaluate', {expression, awaitPromise: true, returnByValue: true, userGesture: true}); assert(!r.exceptionDetails, r.exceptionDetails?.exception?.description); return r.result.value; };
const retrato = async nome => { if (imagens) fs.writeFileSync(path.join(imagens, `web-${nome}.png`), Buffer.from((await cdp('Page.captureScreenshot')).data, 'base64')); };
const mouse = (type, x, y, button = 'left') => cdp('Input.dispatchMouseEvent', {type, x, y, button, buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1});
const abrir = async url => { await cdp('Page.navigate', {url: 'about:blank'}); await cdp('Page.navigate', {url}); await ate('página pronta', () => js(`typeof fontes === 'object' && !!$('entrar').onsubmit`).catch(() => false)); };
const base = `http://localhost:${servidor.address().port}/`;

// Uma foto larga: esquerda de uma cor, direita de outra. O recorte decide qual fica.
const escolher = (esquerda, direita) => js(`(async () => {
  const c = document.createElement('canvas'), g = c.getContext('2d'); c.width = 1200; c.height = 600;
  g.fillStyle = '${esquerda}'; g.fillRect(0, 0, 600, 600); g.fillStyle = '${direita}'; g.fillRect(600, 0, 600, 600);
  if (!$('perfil').open) $('eu').click();
  await recorte.abrir(await new Promise(r => c.toBlob(r)));
  return [recorte.x, recorte.y, recorte.lado];
})()`);
const cor = () => js(`(async () => { const i = await createImageBitmap(new Blob([bytesDe(minha.img)])), c = document.createElement('canvas'), g = c.getContext('2d'); c.width = c.height = 256; g.drawImage(i, 0, 0); return [i.width, i.height, ...g.getImageData(128, 128, 1, 1).data.slice(0, 3)].map(Number); })()`);
const perto = (a, b) => a.every((x, i) => Math.abs(x - b[i]) < 12);

await abrir(base + '#k7m2p-9xq4t');
assert.equal(await js(`$('eu').textContent`), '?');
await js(`$('nome').value='léo';$('nome').dispatchEvent(new Event('input'))`);
assert.equal(await js(`$('eu').textContent`), 'L', 'sem foto, a inicial');
assert.equal(await js(`$('eu').click(), $('perfil').open`), true);
await js(`$('fecharperfil').click()`);
assert.equal(await js(`$('perfil').open`), false, 'o X fecha o perfil');
// O desenho da letra, e não o espaço dela no texto, fica no meio do círculo.
for (const l of ['P', 'L', 'J', 'Q', 'É']) {
  await js(`document.fonts.load("700 100px 'JetBrainsMono Nerd Font'").then(() => { const r = rosto('${l}', '', '', 200); r.id = 'medida'; r.style.cssText += ';position:fixed;left:0;top:0;z-index:99;background:#000'; document.body.append(r); })`);
  const {data} = await cdp('Page.captureScreenshot', {clip: {x: 0, y: 0, width: 200, height: 200, scale: 1}});
  const [x, y] = await js(`(async () => {
    $('medida').remove();
    const i = await createImageBitmap(new Blob([bytesDe('${data}')])), c = document.createElement('canvas'), g = c.getContext('2d'); c.width = c.height = 200; g.drawImage(i, 0, 0, 200, 200);
    const d = g.getImageData(0, 0, 200, 200).data, xs = [], ys = [];
    for (let k = 0; k < 40000; k++) { const x = k % 200, y = k / 200 | 0; if (Math.hypot(x - 99.5, y - 99.5) < 90 && d[k * 4] > 128) { xs.push(x); ys.push(y); } }
    return [xs, ys].map(v => (Math.min(...v) + Math.max(...v)) / 2 - 99.5);
  })()`);
  assert(Math.abs(x) <= 1.5 && Math.abs(y) <= 1.5, `${l} fora do meio: ${x}, ${y}`);
  console.log(`${l} no meio: ${x}, ${y}`);
}
const fotos = {};
for (const [quem, x] of [['Ana', '#c02020'], ['Bia', '#20a040']]) {
  assert.deepEqual(await escolher(x, x), [300, 0, 600], 'começa no maior quadrado, no meio');
  await js(`recorte.usar()`); fotos[quem] = await js('({av: minha.av, img: minha.img})');
}
await escolher('#2040c0', '#e0c020');
await retrato('recorte');
const q = await js(`(() => { const r = $('quadrado').getBoundingClientRect(); return [r.x, r.y, r.width, r.height]; })()`);
// Puxa o canto de baixo à direita para dentro, e leva o quadrado todo para a direita.
await mouse('mousePressed', q[0] + q[2], q[1] + q[3]); await mouse('mouseMoved', q[0] + q[2] / 2, q[1] + q[3] / 2); await mouse('mouseReleased', q[0] + q[2] / 2, q[1] + q[3] / 2);
let r = await js('[recorte.x, recorte.y, recorte.lado]');
assert(perto([r[0] / 10, r[1] / 10, r[2] / 10], [30, 0, 30]), `o canto oposto fica parado: ${r}`);
await mouse('mousePressed', q[0] + q[2] / 4, q[1] + q[3] / 4); await mouse('mouseMoved', q[0] + q[2] * 3, q[1] + q[3] / 4); await mouse('mouseReleased', q[0] + q[2] * 3, q[1] + q[3] / 4);
r = await js('[recorte.x, recorte.y, recorte.lado]');
assert(Math.abs(r[0] + r[2] - 1200) < 1 && r[2] < 330, `não passa da borda: ${r}`);
await js(`$('usar').click()`); await ate('foto recortada', () => js(`$('recorte').hidden && !!minha.av`));
r = await cor(); assert(perto(r, [256, 256, 0xe0, 0xc0, 0x20]), `256x256 com a parte escolhida: ${r}`);
await js(`$('cores').querySelector('[data-cor="7fd88a"]').click()`);
await retrato('perfil');
const minha = await js('window.minhaFoto = minha.img, minha.av');
await js(`$('pronto').click()`);
assert.equal(await js(`legivel('000000')`) !== 'rgb(0,0,0)' && await js(`legivel('7fd88a')`), 'rgb(127,216,138)', 'só clareia o que não se leria');
// As mesmas contas de src/retrato.rs (`qualquer_tema_se_le` as imprime).
assert.deepEqual(await js(`[tons(''), tons('7fd88a'), tons('000000')]`), [['#702090', '#8630aa', '#c18ae0', '#fff'], ['rgb(127,216,138)', 'rgb(139,219,149)', 'rgb(127,216,138)', '#000'], ['rgb(63,63,63)', 'rgb(82,82,82)', 'rgb(153,153,153)', '#fff']]);

// A sala é da Ana, com foto e cor próprias; a foto é a que era da Bia, com outra beirada.
await escolher('#7030a0', '#7030a0'); await js(`recorte.usar()`); const daSala = await js('({av: minha.av, img: minha.img})');
await js(`mudarRosto({av: '${minha}', img: ${JSON.stringify(await js('window.minhaFoto'))}})`);
rodar('Ana', ['--transmitir', 'teste'], {avatar: fotos.Ana.img, cor: [0xff, 0x8f, 0xc8], segredo: 'a1b2c-3d4e5', salas: [{segredo: 'a1b2c-3d4e5', minha: true, nome: 'Cinema', avatar: daSala.img, cor: [0x7f, 0xd8, 0x8a], cara: 5}]});
const link = base + '#' + (await ate('link', () => /https?:\S+#\S+/.exec(saidas.Ana)?.[0])).split('#')[1];
rodar('Bia', ['--assistir', link], {avatar: fotos.Bia.img});
if (antigo) rodar('Velho', ['--assistir', link], {}, antigo);
await abrir(link);
assert.deepEqual(await js(`carregada.then(() => [minha.av, minha.cor, $('nome').value])`), [minha, '7fd88a', ''], 'a foto e a cor ficam guardadas');
// A primeira conexão da página não tem por onde passar.
await js(`window.RTCReal = RTCPeerConnection; window.quantas = 0; window.RTCPeerConnection = function (c) { return new RTCReal(quantas++ ? c : {...c, iceServers: [], iceTransportPolicy: 'relay'}); }`);
await js(`$('nome').value='Leo';$('entrar').requestSubmit()`);
await ate('transmissão com a foto e a plateia', () => js(`!!document.querySelector('#escolha button > .rosto img') && /Bia/.test(document.querySelector('#escolha .plateia').title)`));
await ate('foto da sala na página', () => js(`!$('cara').hidden && !!$('cara').querySelector('img') && $('cara').title === 'Cinema'`));
assert.deepEqual(await js(`['--roxo', '--vivo', '--lilas', '--sobre'].map(v => document.documentElement.style.getPropertyValue(v))`), await js(`tons('7fd88a')`), 'a página veste a cor da sala');
await js(`ouvirCara({dono: false, cara: {av: '', cor: '', v: 3}})`);
assert.equal(await js('cara.v'), 5, 'uma lembrança velha não desfaz a nova');
await retrato('escolha');
assert(await js(`[...document.querySelectorAll('.rosto')].map(e => e.getBoundingClientRect()).every(r => Math.abs(r.width - r.height) < .5)`), 'todo rosto é redondo');
await js(`document.querySelector('#escolha button').click()`);
await ate('tentando de novo', () => js(`/2ª tentativa/.test(document.querySelector('.recado').textContent) || quantas > 1`));
await ate('conectou insistindo', () => js(`[...fontes.values()].some(f => f.ligada && f.v.videoWidth > 0)`));
await ate('contado no registro de quem transmite', () => /conectou com [2-9] tentativas, em \d+ s/.test(saidas.Ana));

const vistos = nome => { const l = saidas[nome].split('\n').filter(l => l.startsWith('avatares: ')).at(-1) || ''; return h => l.includes(h); };
await ate('app que assiste tem a foto da sala', () => vistos('Bia')(daSala.av));
await ate('app que transmite tem todas as fotos', () => [fotos.Bia.av, minha].every(vistos('Ana')));
await ate('app que assiste tem todas as fotos', () => [fotos.Ana.av, minha].every(vistos('Bia')));
await ate('plateia na página, com você no fim', () => js(`(() => { const p = document.querySelector('.barra .plateia'); return /^Assistindo: .*Bia.* e você$/.test(p.title) && p.querySelectorAll('img').length === 2; })()`));
assert.equal(await js(`document.querySelector('.titulo b span').style.color`), 'rgb(255, 143, 200)', 'o nome tem a cor de quem transmite');
if (antigo) { await ate('versão antiga assiste', () => /[1-9][0-9]* fps, .*ligada true/.test(saidas.Velho)); await ate('versão antiga aparece na plateia', () => js(`/Velho/.test(document.querySelector('.barra .plateia').title)`)); }

const v = await js(`(() => { const r = document.querySelector('.fonte').getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 3]; })()`);
await mouse('mousePressed', ...v, 'right'); await mouse('mouseReleased', ...v, 'right');
await retrato('menu');
assert.deepEqual(await js(`[...document.querySelectorAll('#menu button')].map(b => b.textContent).filter(t => t !== 'Janela flutuante')`), ['Silenciar', 'Ampliar', 'Aproximar', 'Tela cheia', 'Código de segurança', 'Parar de ver', 'Sua foto e cor']);
await js(`[...document.querySelectorAll('#menu button')].find(b => b.textContent === 'Parar de ver').click()`);
assert(await js(`!document.querySelector('#menu') && $('tela').hidden`));
await ate('quem saiu some da plateia', () => js(`!/você/.test(document.querySelector('#escolha .plateia').title)`));

// Outra tentativa sem saída, e desta vez a pessoa desiste.
await js(`quantas = 0; document.querySelector('#escolha button').click()`);
await ate('tentando', () => js('quantas === 1')); await dorme(500);
await retrato('conectando');
await js(`document.querySelector('.recado button').click()`);
await ate('desistência no registro', () => /cancelada por quem assistia depois de 1 tentativa,/.test(saidas.Ana));
// Trocar a cor no meio chega a todos; foto que não é a anunciada não entra.
await js(`mudarRosto({av: '', img: ''})`);
await ate('foto tirada se esquece', () => !vistos('Ana')(minha));
assert.equal(await js(`conferirFoto('${Buffer.from('nada').toString('base64')}')`), '');
console.log('avatares e insistência: tudo certo');
process.exit(0);
