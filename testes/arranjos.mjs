// Confere os arranjos de tela da página com três transmissões de mentira.
// uso: node arranjos.mjs <navegador> [pasta para as imagens]
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {pathToFileURL} from 'node:url';
import {abrirNavegador} from './abrir-navegador.mjs';

const [,, navegador, pasta] = process.argv;
const perfil = fs.mkdtempSync(path.join(os.tmpdir(), 'arq-'));
const api = abrirNavegador(navegador, perfil, ['--window-size=1280,800', '--mute-audio', '--autoplay-policy=no-user-gesture-required']);
const dorme = ms => new Promise(r => setTimeout(r, ms));
let alvo;
for (let i = 0; i < 80 && !alvo; i++) { await dorme(250); try { alvo = (await api('/json')).find(t => t.type === 'page'); } catch {} }
assert(alvo, 'o navegador não abriu');
const ws = new WebSocket(alvo.webSocketDebuggerUrl); await new Promise(r => ws.onopen = r);
let n = 0; const espera = new Map();
ws.onmessage = e => { const m = JSON.parse(e.data); espera.get(m.id)?.(m); espera.delete(m.id); };
const cdp = (method, params = {}) => new Promise((r, x) => { espera.set(++n, m => m.error ? x(new Error(m.error.message)) : r(m.result)); ws.send(JSON.stringify({id: n, method, params})); });
const js = async expression => { const r = await cdp('Runtime.evaluate', {expression, returnByValue: true}); assert(!r.exceptionDetails, r.exceptionDetails?.exception?.description); return r.result.value; };
const mouse = (type, x, y) => cdp('Input.dispatchMouseEvent', {type, x, y, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1});
const clicar = async ([x, y]) => { await mouse('mousePressed', x, y); await mouse('mouseReleased', x, y); };
const arrastar = async ([x, y], [x2, y2]) => { await mouse('mousePressed', x, y); for (const t of [.2, .6, 1]) await mouse('mouseMoved', x + (x2 - x) * t, y + (y2 - y) * t); await mouse('mouseReleased', x2, y2); };
const lugares = () => js(`Object.fromEntries([...fontes.values()].filter(f=>f.el.isConnected).map(f=>{const r=f.el.getBoundingClientRect();return [f.quem,[r.x,r.y,r.width,r.height].map(Math.round)]}))`);
const meio = r => [r[0] + r[2] / 2, r[1] + r[3] / 2], area = r => r[2] * r[3];
const modo = m => js(`document.querySelector('[data-modo=${m}]').click()`);
const foto = async nome => { if (pasta) fs.writeFileSync(path.join(pasta, `web-${nome}.png`), Buffer.from((await cdp('Page.captureScreenshot')).data, 'base64')); };
const conferir = r => { const v = Object.values(r); v.forEach((a, i) => v.slice(0, i).forEach(b => assert(a[0] >= b[0] + b[2] - 1 || b[0] >= a[0] + a[2] - 1 || a[1] >= b[1] + b[3] - 1 || b[1] >= a[1] + a[3] - 1, 'sobrepostas: ' + JSON.stringify(r)))); };

const abrir = async () => {
  await cdp('Page.navigate', {url: pathToFileURL(path.resolve('web/index.html')).href});
  for (let i = 0; i < 50 && !(await js(`typeof Fonte === 'function' && document.readyState === 'complete'`)); i++) await dorme(100);
};
const por = (id, quem) => js(`(()=>{const f=new Fonte('${id}');fontes.set('${id}',f);f.quem='${quem}';f.app='Elden Ring';f.quero=true;f.recado('');f.el.querySelector('b').textContent=f.nome;f.el.style.background='hsl(${id.charCodeAt(0) * 70} 45% 30%)';desenhar()})()`);
await abrir();
for (const [i, q] of [['a', 'Ana'], ['b', 'Bia'], ['c', 'Caio']]) await por(i, q);

let r = await lugares(); conferir(r); await foto('grade');
assert(Math.abs(area(r.Ana) - area(r.Caio)) < 3000, 'na grade são todas iguais');
await modo('destaque'); r = await lugares(); conferir(r); await foto('destaque');
assert(area(r.Ana) > area(r.Bia) * 5);
await clicar(meio(r.Caio)); r = await lugares(); conferir(r);
assert(area(r.Caio) > area(r.Ana) * 5, 'clicar na pequena a destaca');
await modo('livre'); const antes = await lugares(); conferir(antes); await foto('livre');
await arrastar(meio(antes.Ana), meio(antes.Caio)); r = await lugares(); conferir(r);
assert.deepEqual([r.Ana, r.Caio], [antes.Caio, antes.Ana], 'arrastar troca as duas');
const d = await js(`(()=>{const r=[...document.querySelectorAll('.divisoria')].at(-1).getBoundingClientRect();return [r.x,r.y,r.width,r.height]})()`);
await arrastar(meio(d), d[2] < d[3] ? [meio(d)[0] + 200, meio(d)[1]] : [meio(d)[0], meio(d)[1] + 150]);
const mexido = await lugares(); conferir(mexido); assert.notDeepEqual(mexido, r, 'a divisória redimensiona');
// Sair devolve o espaço; voltar com outro id, depois de recarregar, acha o lugar.
await js(`fechar(fontes.get('b'));desenhar()`); conferir(await lugares());
await abrir(); for (const [i, q] of [['x', 'Ana'], ['y', 'Bia'], ['z', 'Caio']]) await por(i, q);
assert.deepEqual(await lugares(), mexido, 'o arranjo fica guardado');
// Mensagem antiga publicada de novo por um estranho; como no teste em src/sinal.rs.
// Um "oi" só um pouco atrasado também não vale; o resto tem 30 s de folga.
assert.deepEqual(await js(`[{d:'a1',h:1000000},{d:'a1',h:990000},{t:'ice',d:'a1',h:990000},{d:'a1',h:900000},{d:'a2',h:1100000},{d:'a1',h:1000000},{d:'a2'},{d:'b',c:'bia',h:5},{d:'c',c:'caio'},{t:'tchau',d:'a2',h:1}].map(m=>repetida({t:'oi',c:'ana',...m}))`),
  [false, true, false, true, false, true, true, false, false, false]);

// O nivelador, com os mesmos casos do nivelador.rs: baixo e alto chegam juntos, uma
// cena calma continua calma, e o silêncio não levanta o chiado.
const nivel = passos => js(`(()=>{const n={media:0,ouvido:0,ganho:0},r=[];for(const [db,s] of ${JSON.stringify(passos)}){for(let i=0;i<s*10;i++)nivelar(n,10**((db+.691)/10),.1,true);r.push(Math.round(n.ganho*10)/10)}return r})()`);
assert.deepEqual(await nivel([[-37, 10]]), [17]);
assert.deepEqual(await nivel([[-7, 10]]), [-12]);
assert.deepEqual(await nivel([[-37, 10], [-80, 20]]), [17, 17]);
r = await nivel([[-17, 10], [-45, 3], [-45, 100]]);
assert(r[1] - r[0] < 1.5 && r[2] - r[0] > 15, 'pausa e mudança: ' + r);
// Com som de verdade: um tom fraco sobe pelo amplificador, sem mexer na régua.
await js(`(()=>{const c=new AudioContext(),o=c.createOscillator(),g=c.createGain(),d=c.createMediaStreamDestination();o.frequency.value=997;g.gain.value=.01;o.connect(g).connect(d);o.start();const f=fontes.get('x');f.v.srcObject=d.stream;$('som').hidden=true;return f.v.play().then(()=>1)})()`);
for (let i = 0; i < 60 && !(await js(`fontes.get('x').som?.ganho.gain.value > 3`)); i++) await dorme(100);
r = await js(`(()=>{const f=fontes.get('x');return [f.som?.ganho.gain.value, f.faixa.value, f.el.classList.contains('reforco')]})()`);
assert(r[0] > 3 && r[1] === '100' && !r[2], 'tom fraco: ' + r);
await js(`fontes.get('x').el.querySelector('.nivelar').click()`);
for (let i = 0; i < 40 && !(await js(`fontes.get('x').nivel.ganho === 0`)); i++) await dorme(100);
assert.deepEqual(await js(`[fontes.get('x').nivel.ganho, localStorage.nivelar, document.querySelectorAll('.nivelar[aria-pressed=false]').length]`), [0, 'nao', 3]);
await foto('nivelar');
console.log('arranjos da página: OK');
process.exit(0);
