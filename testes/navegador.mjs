// Assiste a uma sala num navegador Chromium sem janela e confere imagem e som.
// uso: node navegador.mjs <navegador> <link> [--sem-som]
// Com CAMERA=1, exige também o verde da câmera de teste no canto.
import {spawn} from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const [,, navegador, link, opcao] = process.argv;
const porta = process.env.PORTA || 9333;
const perfil = fs.mkdtempSync(path.join(os.tmpdir(), 'arq-'));
const b = spawn(navegador, ['--headless=new', '--mute-audio', '--no-first-run', '--autoplay-policy=no-user-gesture-required',
  `--user-data-dir=${perfil}`, `--remote-debugging-port=${porta}`, 'about:blank'], {stdio: 'ignore'});
process.on('exit', () => b.kill());
const dorme = ms => new Promise(r => setTimeout(r, ms));

let alvo;
for (let i = 0; i < 80 && !alvo; i++) {
  await dorme(250);
  try { alvo = (await (await fetch(`http://127.0.0.1:${porta}/json`)).json()).find(t => t.type === 'page'); } catch {}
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
  return JSON.stringify(r)})()`) ?? (console.log('a página não respondeu em 5 s'), '{}'));
// A imagem de teste traz a hora em que foi gerada, em 14 blocos claros ou
// escuros. É com ela que se confere a latência que a página estima. Poucas
// leituras por segundo: sem placa de vídeo, copiar cada quadro trava a página.
await js(`(()=>{const f=[...fontes.values()][0];if(!f)return;const t=document.createElement('canvas');t.width=512;t.height=16;const c=t.getContext('2d',{willReadFrequently:true});
  window.reais=[];window.leitura=0;let ultima=0;const ver=()=>{const v=f.v,t0=performance.now();v.requestVideoFrameCallback(ver);if(t0-ultima<200)return;ultima=t0;const l=v.videoWidth/32;c.drawImage(v,0,0,v.videoWidth,l,0,0,512,16);const agora=Date.now(),d=c.getImageData(0,8,512,1).data,b=n=>d[(n*16+8)*4]>125;
  if(b(0)&&!b(1)){let h=0;for(let n=0;n<14;n++)h|=b(n+2)<<n;reais.push(((agora-h)%16384+16384)%16384);if(reais.length>30)reais.shift()}leitura=Math.max(leitura,performance.now()-t0)};f.v.requestVideoFrameCallback(ver)})()`);
const latencia = async () => JSON.parse(await js(`JSON.stringify([[...fontes.values()][0]?.latencia??null,window.reais?.length>10?[...reais].sort((a,b)=>a-b)[reais.length>>1]:null])`) ?? '[null,null]');
// Termina assim que houver imagem e som suficientes para julgar: mais de 60
// quadros e 5 s de som, com menos de 5% dele remendado.
const medida = Date.now();
let r, quadros, som, falho, ok, estimada, real;
do {
  await dorme(250);
  r = await medir();
  quadros = r.video?.framesDecoded ?? 0;
  som = r.audio?.totalSamplesReceived ?? 0;
  falho = som ? r.audio.concealedSamples / som : 1;
  [estimada, real] = await latencia();
  const certa = real === null || (estimada !== null && Math.abs(estimada - real) < 30);
  ok = certa && quadros > 60 && (opcao === '--sem-som' || (som > 5 * 48000 && falho < 0.05));
} while (!ok && Date.now() - medida < 20000);
console.log(r.titulo, '|', r.numeros, '|', quadros, 'quadros |', `som falho ${(falho * 100).toFixed(1)}%`);
console.log(`latência estimada ${estimada?.toFixed(0)} ms, real ${real} ms; leitura mais lenta ${(await js('window.leitura'))?.toFixed(0)} ms`);
if (process.env.CAMERA) {
  let cor;
  for (let i = 0; i < 100 && !(cor && cor[1] > 120 && cor[0] < 90 && cor[2] < 90); i++) {
    await dorme(100);
    cor = await js(`(()=>{const v=[...fontes.values()][0].v,t=document.createElement('canvas');t.width=160;t.height=90;const c=t.getContext('2d');c.drawImage(v,0,0,160,90);return [...c.getImageData(142,77,1,1).data]})()`);
  }
  console.log('canto da câmera:', cor);
  ok &&= !!cor && cor[1] > 120 && cor[0] < 90 && cor[2] < 90;
}
// Recarregar a página não pode deixar a pessoa duas vezes na sala.
const gente = await js('pessoas');
await cdp('Page.reload');
await dorme(500);
for (let i = 0; i < 100 && !(await js(`typeof fontes === 'object' && !!$('entrar').onsubmit`)); i++) await dorme(100);
await js(`$('nome').value='Robô';$('entrar').requestSubmit()`);
// Só vale contar depois de a sala ter atendido a página nova.
for (let i = 0; i < 200 && !(await js(`[...fontes.values()].some(f=>f.ligada)`)); i++) await dorme(100);
let depois;
for (let i = 0; i < 30 && depois !== gente; i++) { await dorme(200); depois = await js('pessoas'); }
console.log(`pessoas na sala: ${gente}, depois de recarregar: ${depois}`);
ok &&= gente > 0 && gente === depois;
console.log(ok ? 'OK' : 'FALHOU');
process.exit(ok ? 0 : 1);
