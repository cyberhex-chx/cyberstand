// Assiste a uma sala num navegador Chromium sem janela e confere imagem e som.
// uso: node navegador.mjs <navegador> <link> [--sem-som]
import {spawn} from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const [,, navegador, link, opcao] = process.argv;
const perfil = fs.mkdtempSync(path.join(os.tmpdir(), 'arq-'));
const b = spawn(navegador, ['--headless=new', '--mute-audio', '--no-first-run', '--autoplay-policy=no-user-gesture-required',
  `--user-data-dir=${perfil}`, '--remote-debugging-port=9333', 'about:blank'], {stdio: 'ignore'});
process.on('exit', () => b.kill());
const dorme = ms => new Promise(r => setTimeout(r, ms));

let alvo;
for (let i = 0; i < 80 && !alvo; i++) {
  await dorme(250);
  try { alvo = (await (await fetch('http://127.0.0.1:9333/json')).json()).find(t => t.type === 'page'); } catch {}
}
if (!alvo) { console.error('o navegador não abriu'); process.exit(1); }
const ws = new WebSocket(alvo.webSocketDebuggerUrl);
await new Promise(r => ws.onopen = r);
let n = 0; const pendentes = new Map();
ws.onmessage = e => { const m = JSON.parse(e.data); pendentes.get(m.id)?.(m.result); pendentes.delete(m.id); };
const cdp = (method, params = {}) => new Promise(r => { pendentes.set(++n, r); setTimeout(r, 5000, {}); ws.send(JSON.stringify({id: n, method, params})); });
const js = async expression => (await cdp('Runtime.evaluate', {expression, awaitPromise: true, returnByValue: true}))?.result?.value;

await cdp('Page.navigate', {url: link});
for (let i = 0; i < 150 && !(await js(`typeof fontes === 'object' && !!$('entrar').onsubmit`)); i++) await dorme(100);
await js(`$('nome').value='Robô';$('entrar').requestSubmit()`);
const inicio = Date.now();
while (Date.now() - inicio < 45000 && !(await js(`[...fontes.values()].some(f=>f.ligada&&f.v.videoWidth>0)`))) await dorme(100);
console.log('primeira imagem em', Date.now() - inicio, 'ms');
console.log('estado:', await js(`JSON.stringify({linhas: linhas.map(l => [l.url, l.pronto, l.ws?.readyState]), fontes: [...fontes.values()].map(f => [f.quem, f.app, f.quero, f.pc?.connectionState]), silencio: Date.now() - ultimoSinal})`));
const medir = async () => JSON.parse(await js(`(async()=>{const r={titulo:$('titulo').textContent,numeros:[...fontes.values()].map(f=>f.el.querySelector('.numeros').textContent).join()};
  const pc=[...fontes.values()][0]?.pc;if(pc)(await pc.getStats()).forEach(s=>{if(s.type==='inbound-rtp')r[s.kind]=s});
  return JSON.stringify(r)})()`));
// Termina assim que houver imagem e som suficientes para julgar: mais de 60
// quadros e 5 s de som, com menos de 5% dele remendado.
const medida = Date.now();
let r, quadros, som, falho, ok;
do {
  await dorme(250);
  r = await medir();
  quadros = r.video?.framesDecoded ?? 0;
  som = r.audio?.totalSamplesReceived ?? 0;
  falho = som ? r.audio.concealedSamples / som : 1;
  ok = quadros > 60 && (opcao === '--sem-som' || (som > 5 * 48000 && falho < 0.05));
} while (!ok && Date.now() - medida < 15000);
console.log(r.titulo, '|', r.numeros, '|', quadros, 'quadros |', `som falho ${(falho * 100).toFixed(1)}%`);
console.log(ok ? 'OK' : 'FALHOU');
process.exit(ok ? 0 : 1);
