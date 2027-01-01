// As telas que só o app do Android tem: salas guardadas, pessoas, quem pode assistir,
// avisos e ajustes. Uma página faz de conta que é o app, e o computador é o real.
// uso: node celular.mjs <navegador> <cyberstand> [pasta para guardar imagens]
import {spawn} from 'node:child_process';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import vm from 'node:vm';
import {abrirNavegador} from './abrir-navegador.mjs';

const [,, navegador, app, imagens] = process.argv;
const pasta = fs.mkdtempSync(path.join(os.tmpdir(), 'arq-')), dorme = ms => new Promise(r => setTimeout(r, ms));
const servidor = http.createServer((q, r) => { const lib = /^\/qr\/(jsQR|qrcode)\.js$/.test(q.url); r.writeHead(200, {'content-type': lib ? 'text/javascript' : 'text/html; charset=utf-8'}); r.end(fs.readFileSync(lib ? 'web' + q.url : 'web/index.html')); }).listen(0, '127.0.0.1');
await new Promise(r => servidor.on('listening', r));
const base = `http://localhost:${servidor.address().port}/`, filhos = {}, saidas = {};
process.on('exit', c => { Object.values(filhos).forEach(f => f.kill()); if (c) for (const [n, t] of Object.entries(saidas)) console.log(`--- ${n}\n${t.split('\n').slice(-12).join('\n').slice(0, 3000)}`); });
function rodar(nome, args, senha) {
  fs.writeFileSync(`${pasta}/${nome}.json`, JSON.stringify({nome, copia: nome, pagina: 'local', altura_max: 480, fps: 30, kbps: 2000}));
  const f = filhos[nome] = spawn(app, args, {env: {...process.env, CYBERSTAND_CONFIG: `${pasta}/${nome}.json`, CYBERSTAND_SOM: 'fakesink', ...(senha ? {CYBERSTAND_SENHA: senha} : {})}, stdio: ['pipe', 'pipe', 'pipe']});
  saidas[nome] = ''; for (const s of [f.stdout, f.stderr]) s.on('data', d => saidas[nome] += d);
}
async function ate(oque, f, limite = 40) {
  const t = Date.now(); let r;
  while (!(r = await f())) { assert(Date.now() - t < limite * 1000, `passou de ${limite} s esperando: ${oque}`); await dorme(150); }
  console.log(`${oque}: ${((Date.now() - t) / 1000).toFixed(1)} s`); return r;
}
// A câmera de mentira mostra primeiro um código QR qualquer e depois o de uma sala.
const qrcode = vm.runInNewContext(fs.readFileSync('web/qr/qrcode.js', 'utf8') + ';qrcode');
function quadro(texto) {
  const [l, a, k] = [320, 240, 5], c = qrcode(0, 'M'); c.addData(texto); c.make();
  const n = c.getModuleCount(), y = Buffer.alloc(l * a, 200), x0 = (l - n * k) >> 1, y0 = (a - n * k) >> 1;
  for (let j = 0; j < n * k; j++) for (let i = 0; i < n * k; i++) if (c.isDark(Math.floor(j / k), Math.floor(i / k))) y[(y0 + j) * l + x0 + i] = 30;
  return Buffer.concat([Buffer.from('FRAME\n'), y, Buffer.alloc(l * a / 2, 128)]);
}
const [outroQr, salaQr] = ['https://outro.com/1234567890', 'https://cyberhex-chx.github.io/cyberstand/#k7m2p-9xq4t'].map(quadro);
fs.writeFileSync(`${pasta}/camera.y4m`, Buffer.concat([Buffer.from('YUV4MPEG2 W320 H240 F10:1 Ip A1:1 C420\n'), ...Array(20).fill(outroQr), ...Array(60).fill(salaQr)]));
const api = abrirNavegador(navegador, `${pasta}/p`, ['--mute-audio', '--autoplay-policy=no-user-gesture-required', '--use-fake-device-for-media-stream', `--use-file-for-fake-video-capture=${pasta}/camera.y4m`, '--use-fake-ui-for-media-stream',
  '--disable-background-timer-throttling', '--disable-renderer-backgrounding', '--disable-backgrounding-occluded-windows']);
async function pagina(agente, comPonte) {
  let a;
  for (let i = 0; i < 80 && !a; i++) { await dorme(250); try { a = await api('/json/new?about:blank', {method: 'PUT'}); } catch {} }
  assert(a, 'o navegador não abriu');
  const ws = new WebSocket(a.webSocketDebuggerUrl); await new Promise(r => ws.onopen = r);
  let n = 0; const espera = new Map();
  ws.onmessage = e => { const m = JSON.parse(e.data); espera.get(m.id)?.(m.result ?? {}); espera.delete(m.id); if (m.method === 'Runtime.exceptionThrown') { console.log('ERRO NA PÁGINA', m.params.exceptionDetails.exception?.description); process.exitCode = 1; } };
  const cdp = (method, params = {}) => new Promise(r => { espera.set(++n, r); ws.send(JSON.stringify({id: n, method, params})); });
  await cdp('Runtime.enable'); await cdp('Page.enable');
  if (agente) await cdp('Emulation.setUserAgentOverride', {userAgent: `Mozilla/5.0 (Linux; Android 16) Mobile ${agente}`});
  await cdp('Emulation.setDeviceMetricsOverride', {width: 412, height: 860, deviceScaleFactor: 2, mobile: true});
  if (comPonte) await cdp('Page.addScriptToEvaluateOnNewDocument', {source: `window.ditos = []; window.cyberspace = {estado: j => { window.dito = JSON.parse(j); }, compartilhar: t => ditos.push(t)};`});
  const js = async expression => { const r = await cdp('Runtime.evaluate', {expression, awaitPromise: true, returnByValue: true, userGesture: true}); assert(!r.exceptionDetails, `${r.exceptionDetails?.exception?.description} em ${expression}`); return r.result?.value; };
  // Trocar só o que vem depois do # recarrega a página: espera a nova.
  const pronta = () => ate('página pronta', () => js(`typeof fontes === 'object' && document.readyState === 'complete' && !window.velha`).catch(() => false));
  const ir = async url => { await cdp('Page.navigate', {url: 'about:blank'}); await cdp('Page.navigate', {url}); await pronta(); };
  const recarrega = async fazer => { await js(`window.velha = true; ${fazer}; 1`); await pronta(); };
  const imagem = async nome => { if (imagens) fs.writeFileSync(`${imagens}/${nome}.png`, Buffer.from((await cdp('Page.captureScreenshot')).data, 'base64')); };
  return {js, ir, recarrega, imagem};
}
const botao = (onde, t) => `[...document.querySelectorAll('${onde} button')].find(b => (b.getAttribute('aria-label') || b.textContent) === '${t}').click()`;
const menu = t => botao('#menu', t);

// O navegador comum continua como era.
const web = await pagina('', false);
await web.ir(base);
assert(await web.js(`$('lar').hidden && !$('baixar').hidden && ['paraSalas', 'convidar', 'abrirAjustes', 'pessoasja', 'meunome'].every(b => $(b).hidden) && !document.body.classList.contains('nolar')`), 'nada do app no navegador');

const cel = await pagina('cyberstand-android/2.1.1', true), {js} = cel;
await cel.ir(base);
assert(await js(`!$('lar').hidden && !salas.lista.length && $('novidade').hidden && !voltar()`), 'abre nas salas, vazias, e voltar sai do app');
await js(`$('codigo').value = 'oi'; $('porcodigo').requestSubmit()`);
assert(await js(`!$('codigoruim').hidden`), 'diz que não é um código');
assert.deepEqual(await js(`['K7M2P 9XQ4T', 'https://cyberhex-chx.github.io/cyberstand/#k7m2p-9xq4t&senha', 'cyberspace://sala/k7m2p-9xq4t/', 'cyberstand://sala/k7m2p-9xq4t&b=wss://x.y:1/mqtt', 'https://outro.com/', ''].map(lerConvite)`),
  ['k7m2p-9xq4t', 'k7m2p-9xq4t&senha', 'k7m2p-9xq4t', 'k7m2p-9xq4t&b=wss://x.y:1/mqtt', '', '']);

// Criar uma sala com senha. Da primeira vez falta o nome da pessoa.
await cel.recarrega(`$('novonome').value = 'Jogatina'; $('novasenha').value = 'maçã'; $('criar').requestSubmit()`);
assert(await js(`!$('entrar').hidden && !chave`), 'ainda não sabe o nome');
await js(`$('nome').value = 'Celular'; $('entrar').requestSubmit()`);
await ate('na sala criada', () => js(`$('titulo').textContent === 'Jogatina' && camera.linhas.some(l => l.pronto)`));
await cel.imagem('sala-vazia');
await js(`$('convidar').click()`);
await ate('código QR desenhado', () => js(`!$('convite').querySelector('canvas').hidden`));
await cel.imagem('convite');
assert(await js(`$('convitetitulo').textContent === 'Convidar para Jogatina' && /A senha não vai junto/.test($('convitetexto').textContent)`));
const lido = await js(`biblioteca(LEITOR_QR).then(ler => { const q = $('convite').querySelector('canvas'), d = q.getContext('2d').getImageData(0, 0, q.width, q.height); return ler(d.data, q.width, q.height)?.data; })`);
await js(`$('convitemandar').click(); $('convitepronto').click()`);
assert.equal(lido, await js('ditos[0]'), 'o código leva o mesmo link');
const convite = await js('ditos[0]'), sala = convite.split('#')[1];
assert(/^[0-9a-z]{5}-[0-9a-z]{5}&senha$/.test(sala), sala);
assert(!convite.includes('ma'), 'a senha não vai no convite');
const codigo = sala.split('&')[0];

rodar('Bia', ['--assistir', convite], 'maçã');
await ate('Bia aparece na lista de pessoas', () => js(`turma().some(x => x.n === 'Bia')`));
await js(`$('pessoasja').click()`);
assert.equal(await js(`$('pessoasja').textContent`), 'Pessoas (2)');
await cel.imagem('pessoas');
await js(`document.querySelector('#turmalista .mais').click()`);
assert(await js(`[...$('menu').children].map(b => b.textContent).join()`).then(t => /Adicionar aos amigos,Código de segurança,Não deixar me assistir,Bloquear/.test(t)));
assert(await js(`$('menu').closest('dialog') === $('turma')`), 'o menu fica por cima da janela aberta');
await cel.imagem('menu');
// Voltar fecha uma coisa de cada vez.
assert.deepEqual(await js(`[voltar(), !!$('menu'), $('turma').open, voltar(), $('turma').open]`), [true, false, true, true, false]);

// Morta sem se despedir, a sala só a esqueceria 35 s depois.
const fechar = async () => { const f = filhos.Bia; f.kill('SIGKILL'); await new Promise(r => f.exitCode ?? f.signalCode ? r() : f.on('exit', r)); await dorme(500); await js(`turma().forEach(x => sumirCom(x.id))`); };

// Perguntar antes.
await js(`$('abrirAjustes').click(); ${botao('#quemve', 'Perguntar antes')}; $('ajustespronto').click(); $('transmitir').click()`);
await ate('Bia pede para assistir', () => js(`!!document.querySelector('.pedido')`));
await cel.imagem('pedido');
await ate('Bia sabe que espera', () => /Some\("esperando"\)/.test(saidas.Bia));
assert(await js(`[...camera.plateia.values()].every(p => !p.pc)`), 'ninguém vê sem a resposta');
await js(botao('#pedidos', 'Deixar: Bia'));
const assiste = () => /[1-9][0-9]* fps, .*ligada true/.test(saidas.Bia.split('\n').slice(-4).join('\n'));
await ate('Bia assiste', assiste);
await ate('avisos na hora certa', () => js(`tocados.join()`).then(t => t === 'comecei,entrou,entrou'));
assert.deepEqual(await js(`[dito.camera, dito.assiste]`), [true, false], 'o Android sabe da câmera');

// Só amigos: quem já assistia sem ser amigo deixa de assistir; virando amigo, volta.
await js(`decididos.clear(); guardado('quem_ve', 'amigos'); aplicarQuemVe(true)`);
await ate('Bia sai', () => js(`[...camera.plateia.values()].every(p => !p.pc)`));
await ate('Bia sabe que é só para amigos', () => /amigos/.test(saidas.Bia));
await fechar();
rodar('Bia', ['--assistir', convite], 'maçã');
await ate('Bia volta', () => js(`turma().some(x => x.pessoa)`));
await js(`mudarRelacao(turma()[0].pessoa, 'Bia', 'amiga')`);
await fechar();
rodar('Bia', ['--assistir', convite], 'maçã');
await ate('Bia, amiga, assiste sem pedir', assiste);
assert(await js(`!document.querySelector('.pedido')`));

// Bloqueada, some e não volta.
await js(`mudarRelacao(turma()[0].pessoa, 'Bia', 'bloqueada')`);
await ate('Bia some', () => js(`!turma().length && !camera.plateia.size`));
await dorme(9000);
assert(await js(`!turma().length && !camera.plateia.size`), 'bloqueada não volta com o próximo aviso');
await js(`mostrarAjustes(); $('ajustes').showModal(); $('bloqueados').scrollIntoView()`);
await cel.imagem('bloqueados');
await js(`${botao('#bloqueados', 'Desbloquear Bia')}; $('ajustes').scrollTop = 0`);
await cel.imagem('ajustes');
await js(`$('ajustespronto').click(); guardado('quem_ve', 'todos'); $('parar').click()`);
await ate('Bia de volta', () => js(`turma().length === 1`));
// Um "não" continua valendo para a transmissão seguinte.
await js(`opcoesDaPessoa(turma()[0]).find(o => o?.[0] === 'Não deixar me assistir')[1](); $('transmitir').click()`);
await ate('câmera de novo no ar', () => js(`!!camera.video`)); await dorme(5000);
assert(await js(`[...camera.plateia.values()].every(p => !p.pc) && JSON.parse(sessionStorage.decididos).length === 1`), 'recusada não volta a assistir');
await js(`decididos.clear(); $('parar').click()`);

// Mudar o nome chega a quem está na sala, e só vale do dono.
await js(`mudarSala(estaSala()); $('mudarnome').value = 'Cinema'; $('mudarform').requestSubmit()`);
await js(`$('mudarsala').open && $('mudarsala').close()`);
await ate('nome novo na outra página', async () => { if (!web.dentro) { web.dentro = true; await web.ir(convite); await web.js(`$('senha').value = 'maçã'; $('nome').value = 'Leo'; $('entrar').requestSubmit()`); } return web.js(`nomeSala === 'Cinema' && donoDaSala === [...fontes.values()].find(f => f.quem === 'Celular')?.pessoa`); });
await js(`tratar({t: 'sala', de: 'x', quem: 'Intruso', dono: true, nome_sala: 'Tomada', '#': 'f'.repeat(32), gente: 1, v: 4})`);
assert.equal(await js('nomeSala'), 'Cinema', 'a sala é nossa');
await ate('quem está pela página aparece', () => js(`turma().some(x => x.n === 'Leo')`));

// A foto e a cor da sala chegam a quem está nela.
await js(`$('opcoesdasala').click()`); await cel.imagem('opcoes-da-sala');
await js(`${menu('Mudar foto e cor')}; (async () => { const c = new OffscreenCanvas(400, 300), g = c.getContext('2d'); g.fillStyle = '#1f6b75'; g.fillRect(0, 0, 400, 300); g.fillStyle = '#f2d05c'; g.fillRect(120, 70, 160, 160); await recorte.abrir(await c.convertToBlob()); await recorte.usar(); })()`);
await js(botao('#cores', 'Verde'));
assert(await js(`$('perfiltitulo').textContent === 'Foto e cor da sala' && $('meunome').hidden && !minha.av && !minha.cor && !!estaSala().img`), 'muda a sala, e não a pessoa');
await cel.imagem('foto-da-sala');
await js(`$('pronto').click()`);
await ate('foto e cor da sala na outra página', () => web.js(`cara.cor === '7fd88a' && !!foto(cara.av)`));
await js(`abrirPerfil()`);
assert(await js(`$('perfiltitulo').textContent === 'Seu perfil' && !$('meunome').hidden && $('tirar').hidden`), 'o perfil da pessoa continua dela');
await js(`$('pronto').click()`);

// Fechar a entrada: quem está fica, quem chega espera a resposta.
await ate('Bia ainda aqui', () => js(`turma().some(x => x.n === 'Bia')`));
await js(`sumirCom('x')`);
await js(`mudarSala(estaSala()); $('mudarfechada').click()`); await cel.imagem('mudar-sala');
await js(`$('mudarform').requestSubmit()`);
await ate('a outra página recebe as regras', () => web.js(`regras.fechada && !deFora && regras.dentro.length === 2`));
assert(await js(`regras.fechada && ['Bia', 'Leo'].every(n => turma().some(x => x.n === n)) && estaSala().regras.dentro.length === 2`), 'quem está continua');
const fechado = await js('convite(estaSala())');
assert(fechado.endsWith('&d=' + await js('minhasChaves.pessoa')), 'o link diz quem criou a sala');
rodar('Duda', ['--assistir', fechado], 'maçã');
await ate('Duda pede para entrar', () => js(`/^Duda.?quer entrar na sua sala/.test(document.querySelector('.pedido .duas')?.textContent)`));
await cel.imagem('pedido-de-entrada');
await ate('Duda sabe que espera', () => /esperando aprovação/.test(saidas.Duda));
assert(await js(`!turma().some(x => x.n === 'Duda')`), 'de fora não aparece na sala');
await js(botao('#pedidos', 'Deixar: Duda'));
await ate('Duda entra', () => js(`turma().some(x => x.n === 'Duda') && !document.querySelector('.pedido')`));
// Outra identidade é outra pessoa: ouve que não, e não pergunta de novo.
await web.js(`new Promise(r => { const a = indexedDB.deleteDatabase('cyberspace'); a.onsuccess = a.onerror = r; })`);
await web.ir(fechado); await web.js(`$('senha').value = 'maçã'; $('nome').value = 'Eva'; $('entrar').requestSubmit()`);
await ate('Eva pede para entrar', () => js(`/^Eva/.test(document.querySelector('.pedido .duas')?.textContent)`));
await ate('Eva vê que espera', () => web.js(`$('titulo').textContent === 'Esperando aprovação'`));
await js(botao('#pedidos', 'Não: Eva')); await dorme(9000);
assert(await js(`!document.querySelector('.pedido') && !turma().some(x => x.n === 'Eva')`), 'quem ouviu não fica de fora, calada');
// Aberta de novo, entra quem tem o link.
await js(`mudarSala(estaSala()); $('mudarfechada').click(); $('mudarform').requestSubmit()`);
await ate('Eva entra na sala aberta', () => js(`turma().some(x => x.n === 'Eva')`));
await js(`mudarSala(estaSala()); $('mudarfechada').click(); $('mudarform').requestSubmit()`);
await ate('fechada com a Eva dentro', () => web.js(`regras.fechada && !deFora && regras.dentro.length === 4`));

// Mudar a senha desconecta os outros e nos mantém dentro.
await js(`window.velha = true; mudarSala(estaSala()); $('mudarsenha').value = 'pera'; $('mudarform').requestSubmit()`);
await ate('a página pede a senha nova', () => web.js(`$('titulo').textContent === 'A senha não confere'`));
await ate('de volta sem perguntar nada', () => js(`!window.velha && !!chave && senha === 'pera' && camera.linhas.some(l => l.pronto)`).catch(() => false));
assert(await js(`regras.fechada && regras.dentro.length === 4 && !!regra && !!cara.img && cara.cor === '7fd88a'`), 'as regras e a foto ficam guardadas');
filhos.Bia.kill(); filhos.Duda.kill();
rodar('Ana', ['--transmitir', 'teste']);
const daAna = base + '#' + (await ate('link da Ana', () => /https?:\S+#\S+/.exec(saidas.Ana)?.[0])).split('#')[1];

// Voltar vai para a lista; a sala continua nela, e um toque entra.
await cel.recarrega('voltar()');
// Ler um código QR com a câmera. Voltar desliga a câmera.
await js(`window.ditas = []; window.falar0 = leitor.dizer; leitor.dizer = t => { ditas.push(t); falar0.call(leitor, t); }; $('lerqr').click()`);
assert(await js(`!!leitor.midia || document.querySelector('.visor.carregando p').checkVisibility()`), 'enquanto a câmera não abre, diz que está carregando');
await ate('câmera do leitor', () => js(`!!leitor.midia && $('leitor').querySelector('video').videoWidth > 0`));
await ate('acabou de carregar', () => js(`!document.querySelector('.visor.carregando') && $('leitor').querySelector('[role=status]').textContent !== ''`));
await cel.imagem('leitor');
assert(await js(`(() => { const t = leitor.midia.getTracks()[0]; return voltar() && new Promise(r => setTimeout(() => r(t.readyState === 'ended' && !leitor.midia && !$('leitor').open), 200)); })()`), 'voltar desliga a câmera');
await js(`ditas.length = 0; $('lerqr').click()`);
await ate('recusa outro código', () => js(`ditas.includes('Este código QR não é de uma sala.')`));
await ate('entra na sala do código', () => js(`segredo === 'k7m2p-9xq4t' && !!chave`).catch(() => false));
await cel.recarrega('voltar()');
await js(`salas.esquecer(salas.achar('k7m2p-9xq4t')); listarSalas()`);
assert.deepEqual(await js(`[$('lar').hidden, salas.lista.length, document.querySelector('.sala b').textContent, document.querySelector('.sala small').textContent]`), [false, 1, 'Cinema', 'Criada por você, com senha, só aprovados, há pouco']);
await ate('Ana no ar', () => /sinal true/.test(saidas.Ana));
await cel.recarrega(`$('codigo').value = ${JSON.stringify(daAna)}; $('porcodigo').requestSubmit()`);
await ate('a transmissão da Ana aparece', () => js(`!!document.querySelector('#escolha button')`));
await dorme(1500);
assert(await js(`!!chave && $('entrar').hidden && [...fontes.values()].every(f => !f.quero && !f.pc) && !dito.assiste`), 'entra direto, e nada abre sozinho');
assert(!(await js('tocados.join()')).includes('aovivo'), 'a Ana já estava no ar');
await cel.imagem('escolha');
await js(`document.querySelector('#escolha button').click()`);
await ate('assiste', () => js(`[...fontes.values()].some(f => f.ligada && f.v.videoWidth > 0) && dito.assiste && dito.l > 0 && dito.flutua && dito.fundo`));
await dorme(500); await cel.imagem('assistindo');
// O volume fica guardado para esta pessoa com este jogo.
await js(`(f => { f.faixa.value = 150; f.faixa.oninput(); })([...fontes.values()].find(f => f.ligada))`);
await cel.recarrega('location.reload()');
await ate('a Ana volta no volume dela', () => js(`[...fontes.values()].some(f => f.app && f.faixa.value === '150')`));
assert.deepEqual(await js(`(() => {
  const nova = (pessoa, quem, app) => { const f = new Fonte('t'); f.pessoa = pessoa; f.chegou({t: 'sala', quem, no_ar: app}); return f; };
  const muda = (f, v) => { f.faixa.value = v; f.faixa.oninput(); };
  const a = nova('p1', 'Zé', 'Elden Ring'), r = [a.faixa.value]; muda(a, 60);
  a.chegou({t: 'sala', quem: 'Zé', no_ar: 'Valorant'}); r.push(a.faixa.value); muda(a, 200);
  a.chegou({t: 'sala', quem: 'Zé', no_ar: 'Elden Ring'}); r.push(a.faixa.value);
  r.push(nova('p1', 'José', 'Valorant').faixa.value, nova('p1', 'José', 'Minecraft').faixa.value, nova('p2', 'Bia', 'Valorant').faixa.value); return r;
})()`), ['100', '60', '60', '200', '200', '100'], 'volume por pessoa e por jogo');
// A lista de quem mais está no ar não espreme o rótulo.
await js(`(f => { f.pessoa = 'p9'; fontes.set('t9', f); f.chegou({t: 'sala', quem: 'Ana', no_ar: 'VALORANT'}); })(new Fonte('t9')); [...fontes.values()].find(f => f.id !== 't9').ver(true)`);
await ate('rótulo em cima dos nomes', () => js(`(() => { const [r, l] = [...$('mais').children].map(e => e.getBoundingClientRect()); return !$('mais').hidden && r.height > 0 && r.height < 40 && r.bottom <= l.top; })()`));
await cel.imagem('tambem-na-sala');
await js(`fechar(fontes.get('t9'))`);
await js(`$('pessoasja').click(); flutuar(true)`);
assert(await js(`!$('turma').open && getComputedStyle($('sair')).display === 'none' && getComputedStyle(document.querySelector('.barra')).display === 'none'`), 'na janela flutuante só há imagem');
await cel.imagem('flutuante');
await js(`flutuar(false); pararTudo()`);
await ate('fechada a janela, para de ver', () => js(`!dito.assiste && [...fontes.values()].every(f => !f.pc)`));
await cel.recarrega('sairDaSala()');
await cel.imagem('salas');
assert.deepEqual(await js(`[...document.querySelectorAll('.sala b')].map(b => b.textContent)`), ['Ana', 'Cinema']);
await js(`document.querySelector('.sala .mais').click(); ${menu('Sair da sala')}`);
await cel.imagem('sair-da-sala');
await js(`$('mudarform').requestSubmit()`);
assert.deepEqual(await js(`[salas.lista.length, JSON.parse(localStorage.salas).length]`), [1, 1]);
await cel.recarrega(`document.querySelector('.sala .ir').click()`);
await ate('de volta à nossa, com a senha', () => js(`!!chave && senha === 'pera' && nomeSala === 'Cinema' && dono`));

// Trocar o código: o link antigo fica para trás, e a sala segue a mesma.
const velhoCodigo = await js('segredo');
await js(`window.velha = true; $('opcoesdasala').click(); ${menu('Trocar o código')}`); await cel.imagem('trocar-o-codigo');
await js(`$('mudarform').requestSubmit()`);
await ate('de volta com outro código', () => js(`!window.velha && !!chave && segredo !== '${velhoCodigo}' && camera.linhas.some(l => l.pronto)`).catch(() => false));
assert.deepEqual(await js(`[nomeSala, senha, dono, regras.fechada, regras.dentro.length, !!cara.img, salas.lista.length, !!salas.achar('${velhoCodigo}')]`), ['Cinema', 'pera', true, true, 4, true, 1, false]);
rodar('Bia', ['--assistir', await js('convite(estaSala())')], 'pera');
await ate('Bia, já aprovada, entra pelo link novo sem pedir', () => js(`turma().some(x => x.n === 'Bia')`));
assert(await js(`!document.querySelector('.pedido') && !tocados.includes('entrou')`));

// Quem tem um app antigo, sem a ponte, fica sabendo da versão nova; dispensar vale até a próxima.
const velho = await pagina('cyberstand-android', false);
await velho.ir(base);
assert(await velho.js(`!$('novidade').hidden && !ponte && /cyberspace-android.apk$/.test($('baixarnova').href)`));
await velho.imagem('versao-nova');
await velho.js(`$('depois').click()`); await velho.ir(base);
assert(await velho.js(`$('novidade').hidden`));
assert.deepEqual(await js(`[maisNova('2.1.0', '2.0.9'), maisNova('2.1.0', '2.1.0'), maisNova('2.1.0', '2.10.0'), maisNova('3.0', '2.9.9')]`), [true, false, false, true]);
if (process.exitCode) process.exit(1);
console.log('celular: tudo certo');
process.exit(0);
