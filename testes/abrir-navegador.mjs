// Abre um navegador Chromium sem janela para os testes, numa porta que ele mesmo
// escolhe. Com porta fixa, um navegador que ainda não saiu do teste anterior
// deixava o seguinte sem responder em 127.0.0.1.
import {spawn} from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

export function abrirNavegador(programa, perfil, opcoes = []) {
  const b = spawn(programa, ['--headless=new', '--no-first-run', ...opcoes, `--user-data-dir=${perfil}`, '--remote-debugging-port=0', 'about:blank'], {stdio: ['ignore', 'ignore', 'pipe']});
  let erros = '';
  b.stderr.on('data', d => erros = (erros + d).slice(-4000));
  process.on('exit', c => { b.kill(); if (c) console.log(`--- navegador (saída ${b.exitCode ?? b.signalCode ?? 'nenhuma'})\n${erros}`); });
  // Falha até o navegador anotar a porta e responder; quem chama tenta de novo.
  return async (caminho, pedido) => {
    const porta = fs.readFileSync(path.join(perfil, 'DevToolsActivePort'), 'utf8').split('\n')[0];
    return (await fetch(`http://127.0.0.1:${porta}${caminho}`, pedido)).json();
  };
}
