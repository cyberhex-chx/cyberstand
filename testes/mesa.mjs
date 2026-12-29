// Um amigo no navegador, enquanto quem transmite liga o microfone, pausa e põe a
// câmera no canto. uso: node mesa.mjs <navegador> <app> [argumentos do app]
// Usa o microfone, a câmera e a imagem de teste: nada do computador é gravado.
import {spawn} from 'node:child_process';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const [,, navegador, programa] = process.argv;
const dorme = ms => new Promise(r => setTimeout(r, ms));
const ate = async (s, oque, f) => { const t = Date.now(); let r; while (!(r = await f())) { assert(Date.now() - t < s * 1000, `passou de ${s} s esperando: ${oque}`); await dorme(100); } console.log(`${oque}: ${((Date.now() - t) / 1000).toFixed(1)} s`); return r; };
const app = spawn(programa, ['--transmitir', 'teste'], {stdio: ['pipe', 'pipe', 'inherit']});
let saida = ''; app.stdout.on('data', d => saida += d);
const ordem = async o => { const antes = saida.length; app.stdin.write(o + '\n'); await ate(5, o, () => saida.includes('ordem: ' + o, antes)); };
const perfil = fs.mkdtempSync(path.join(os.tmpdir(), 'arq-'));
const b = spawn(navegador, ['--headless=new', '--mute-audio', '--no-first-run', '--autoplay-policy=no-user-gesture-required', `--user-data-dir=${perfil}`, '--remote-debugging-port=9337', 'about:blank'], {stdio: 'ignore'});
process.on('exit', () => { b.kill(); app.kill(); });
const link = await ate(30, 'no ar', () => saida.includes('sinal true') && /^http\S+/m.exec(saida)?.[0]);
const alvo = await ate(20, 'navegador', async () => { try { return (await (await fetch('http://127.0.0.1:9337/json')).json()).find(t => t.type === 'page'); } catch {} });
const ws = new WebSocket(alvo.webSocketDebuggerUrl); await new Promise(r => ws.onopen = r);
let n = 0; const espera = new Map();
ws.onmessage = e => { const m = JSON.parse(e.data); espera.get(m.id)?.(m.result); espera.delete(m.id); };
const cdp = (method, params = {}) => new Promise(r => { espera.set(++n, r); ws.send(JSON.stringify({id: n, method, params})); });
const js = async expression => { const r = await cdp('Runtime.evaluate', {expression, awaitPromise: true, returnByValue: true, userGesture: true}); assert(!r.exceptionDetails, r.exceptionDetails?.exception?.description); return r.result.value; };
await cdp('Page.navigate', {url: link});
await ate(20, 'página da sala', () => js(`typeof fontes==='object'&&!!$('entrar').onsubmit`).catch(() => false));
await js(`$('nome').value='Robô';$('entrar').requestSubmit()`);
await ate(40, 'vendo', () => js(`[...fontes.values()].some(f=>f.ligada&&f.v.videoWidth>0)`));
await js(`(()=>{window.f=[...fontes.values()][0];const c=new AudioContext(),an=c.createAnalyser();an.fftSize=8192;an.smoothingTimeConstant=0;c.createMediaStreamSource(f.v.srcObject).connect(an);
  window.db=()=>{const d=new Float32Array(an.frequencyBinCount);an.getFloatFrequencyData(d);const m=hz=>{const i=Math.round(hz*8192/c.sampleRate);return Math.round(Math.max(-200,...d.slice(i-3,i+4)))};return [m(440),m(1000)]};
  const t=document.createElement('canvas');t.width=160;t.height=90;const x=t.getContext('2d',{willReadFrequently:true});
  window.ver=()=>{x.drawImage(f.v,0,0,160,90);return x.getImageData(0,0,160,90).data};
  // A bolinha anda sempre; quanto a imagem mudou em meio segundo diz se congelou.
  window.andou=async()=>{const a=ver();await new Promise(r=>setTimeout(r,500));const b=ver();let m=0;for(let i=0;i<a.length;i+=4)m=Math.max(m,Math.abs(a[i]-b[i]));return m};
  window.cor=(l,c)=>{const d=ver(),i=(Math.round(c*90)*160+Math.round(l*160))*4;return [d[i],d[i+1],d[i+2]]}})()`);
const ouve = (jogo, mic) => async () => { const [a, b] = await js('db()'); return (jogo ? a > -70 : a < -90) && (mic ? b > -70 : b < -90) && [a, b]; };
const verde = async () => { const [r, g, b] = await js('cor(.89,.86)'); return g > 120 && r < 90 && b < 90; };

console.log(await ate(10, 'só o jogo', ouve(true, false)));
await ordem('microfone teste');
console.log(await ate(5, 'jogo e microfone', ouve(true, true)));
await ordem('mudo');
await ate(5, 'microfone mudo', ouve(true, false));
await ordem('microfone teste');
await ate(5, 'microfone de volta', ouve(true, true));

assert(!await verde());
await ordem('camera camera:teste');
await ate(10, 'câmera no canto', verde);
assert(await js('andou()') > 60, 'com a câmera, a imagem tem de continuar andando');

await ordem('pausar');
await ate(5, 'silêncio na pausa', ouve(false, false));
await ate(5, 'imagem parada', async () => await js('andou()') < 25);
assert(await js(`!f.el.querySelector('.pausada').hidden`), 'a página precisa avisar que pausou');
assert(await js('f.ligada'), 'ninguém pode cair na pausa');
// Quem chega durante a pausa também vê a imagem parada.
await cdp('Page.reload'); await dorme(300);
await ate(20, 'página de novo', () => js(`typeof fontes==='object'&&!!$('entrar').onsubmit`).catch(() => false));
await js(`$('nome').value='Robô';$('entrar').requestSubmit()`);
await ate(40, 'imagem para quem chega na pausa', () => js(`[...fontes.values()].some(f=>f.ligada&&f.v.videoWidth>0)`));
await ordem('retomar');
await ate(5, 'aviso some', () => js(`[...fontes.values()][0].el.querySelector('.pausada').hidden`));
const falhas = async () => js(`(async()=>{let r;(await [...fontes.values()][0].pc.getStats()).forEach(s=>{if(s.type==='inbound-rtp'&&s.kind==='audio')r=[s.totalSamplesReceived,s.concealedSamples]});return r})()`);
const antes = await falhas(); await dorme(5000); const depois = await falhas();
const falho = (depois[1] - antes[1]) / (depois[0] - antes[0]);
console.log(`som remendado depois da pausa: ${(falho * 100).toFixed(1)}%`);
assert(depois[0] - antes[0] > 4 * 48000 && falho < 0.05);

// O clipe tem de abrir num navegador comum, com imagem e som.
const clipe = path.join(perfil, 'clipe.mp4');
await ordem('clipe ' + clipe);
await ate(20, 'clipe salvo', () => /clipe: Ok/.test(saida));
const tamanho = fs.statSync(clipe).size;
// Vai pelo próprio canal de controle: sem servidor, não há porta para esperar.
const b64 = fs.readFileSync(clipe).toString('base64');
const v = await js(`new Promise((ok,erro)=>{const v=document.createElement('video');v.muted=true;v.onerror=()=>erro(new Error('não abriu: '+v.error.message));
  v.ontimeupdate=()=>{if(v.currentTime>2)ok({dura:v.duration,largura:v.videoWidth,som:v.webkitAudioDecodedByteCount})};
  v.src=URL.createObjectURL(new Blob([Uint8Array.from(atob('${b64}'),c=>c.charCodeAt())],{type:'video/mp4'}));v.play()})`);
console.log('clipe', v, `${(tamanho / 1e6).toFixed(1)} MB`);
// No Windows, ligar a câmera refaz a captura, e o clipe conta daí.
assert(v.dura >= 6 && v.dura < 60 && v.largura > 0 && v.som > 0);
console.log('mesa: OK');
process.exit(0);
