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

// O zoom, numa imagem 16:9 de verdade: segue o ponteiro, não passa da borda, e os
// rabiscos acompanham a imagem. Com esta janela, as faixas pretas são em cima e embaixo.
await cdp('Emulation.setDeviceMetricsOverride', {width: 1280, height: 800, deviceScaleFactor: 1, mobile: false});
await modo('grade');
await js(`(()=>{const c=document.createElement('canvas');c.width=640;c.height=360;const g=c.getContext('2d');let i=0;setInterval(()=>{for(let y=0;y<9;y++)for(let x=0;x<16;x++){g.fillStyle='hsl('+(x*22)+' 60% '+(25+y*5+(x+y)%2*10)+'%)';g.fillRect(x*40,y*40,40,40)}g.fillStyle='#fff';g.fillRect(i++%640,0,4,4)},50);const f=fontes.get('x');f.v.srcObject=c.captureStream();f.v.muted=true;return f.v.play().then(()=>1)})()`);
for (let i = 0; i < 60 && !(await js(`fontes.get('x').v.videoWidth === 640`)); i++) await dorme(100);
const ana = async () => (await lugares()).Ana, zoom = () => js(`fontes.get('x').zoom.vezes`);
// Onde a imagem está mesmo na tela: a caixa do vídeo, já transformada, sem as faixas.
const imagem = () => js(`(()=>{const r=fontes.get('x').v.getBoundingClientRect(),w=Math.min(r.width,r.height*16/9),h=w*9/16;return [r.x+(r.width-w)/2,r.y+(r.height-h)/2,w,h]})()`);
const fracao = (r, [x, y]) => [(x - r[0]) / r[2], (y - r[1]) / r[3]], igual = (a, b, oque, folga = .003) => assert(a.every((v, i) => Math.abs(v - b[i]) < folga), `${oque}: ${a} e ${b}`);
const roda = (x, y, deltaY) => cdp('Input.dispatchMouseEvent', {type: 'mouseWheel', x, y, deltaX: 0, deltaY});
const a = await ana(), sem = await imagem(), em = [a[0] + a[2] * .7, a[1] + a[3] * .5];
for (let i = 0; i < 5; i++) await roda(...em, -100);
const com = await imagem(); assert(await zoom() > 2.5, 'a roda aproxima');
assert(Math.abs(fracao(com, em)[0] - fracao(sem, em)[0]) < .003, 'o que está sob o ponteiro não sai dele');
assert(com[1] <= a[1] + 1 && com[1] + com[3] >= a[1] + a[3] - 1, 'ela passa a ocupar as faixas pretas');
assert.deepEqual(await ana(), a, 'o espaço dela não muda');
await foto('zoom');
// O rabisco cai no mesmo ponto da imagem, com ou sem zoom.
await js(`(()=>{const f=fontes.get('x');f.lousa.permitir(60);f.lousa.usar(true)})()`);
await arrastar(em, [em[0] + 40, em[1] + 20]);
igual(await js(`(()=>{const f=fontes.get('x');const p=f.lousa.riscos[0].partes.get(0);f.lousa.usar(false);return [p[0]/1e4,p[1]/1e4]})()`), fracao(com, em), 'rabisco');
await modo('livre'); const sitio = await ana(), la = meio(sitio), preso = await imagem();
await arrastar(la, [la[0] + 50, la[1]]); igual([(await imagem())[0]], [preso[0] + 50], 'arrastar passeia', 1.5);
for (let i = 0; i < 8; i++) await arrastar(la, [la[0] + 250, la[1]]); igual([(await imagem())[0]], [sitio[0]], 'até a borda', 1.5);
assert.deepEqual(await ana(), sitio, 'aproximada, ela não troca de lugar');
await js(`fontes.get('x').el.querySelector('.zoom').click()`);
assert(await zoom() === 1 && await js(`!fontes.get('x').v.style.transform && fontes.get('x').el.querySelector('.zoom').hidden`), 'a placa tira o zoom');
// A pinça, com dois dedos, sem trocar as transmissões de lugar.
const toque = (type, ...p) => cdp('Input.dispatchTouchEvent', {type, touchPoints: p.map(([x, y], id) => ({x, y, id}))});
await cdp('Emulation.setTouchEmulationEnabled', {enabled: true, maxTouchPoints: 2});
const dedos = d => [[la[0] - d, la[1]], [la[0] + d, la[1]]];
await toque('touchStart', dedos(20)[0]); await toque('touchStart', ...dedos(20)); for (const d of [30, 40, 50, 60]) await toque('touchMove', ...dedos(d)); await toque('touchEnd');
assert(Math.abs(await zoom() - 3) < .1, 'a pinça triplica: ' + await zoom());
assert.deepEqual(await ana(), sitio, 'a pinça não troca de lugar');
assert.deepEqual(await js(`[fontes.get('x').zoom.dedos.size, document.querySelectorAll('.arrastada,.passeando').length]`), [0, 0]);
await cdp('Emulation.setTouchEmulationEnabled', {enabled: false});
// Numa pequena a imagem aparece inteira; de volta à grande, como estava.
await modo('destaque'); await js(`grande='y';arrumar()`); assert(await js(`!fontes.get('x').v.style.transform`), 'pequena sem zoom');
await js(`grande='x';arrumar()`); assert(await js(`!!fontes.get('x').v.style.transform`), 'grande com o zoom que tinha');
await js(`fontes.get('x').ver(false)`); assert(await zoom() === 1, 'parar de ver esquece o zoom');
console.log('arranjos da página: OK');
process.exit(0);
