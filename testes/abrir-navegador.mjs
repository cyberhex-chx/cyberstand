// Abre um navegador Chromium sem janela para os testes, numa porta que ele mesmo
// escolhe: com porta fixa, um que ainda não saiu do teste anterior atrapalharia.
import {spawn} from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

export function abrirNavegador(programa, perfil, opcoes = []) {
  const b = spawn(programa, ['--headless=new', '--no-first-run', ...opcoes, `--user-data-dir=${perfil}`, '--remote-debugging-port=0', 'about:blank'], {stdio: ['ignore', 'ignore', 'pipe']});
  let erros = '';
  b.stderr.on('data', d => erros = (erros + d).slice(-4000));
  process.on('exit', c => { b.kill(); if (c) console.log(`--- navegador (saída ${b.exitCode ?? b.signalCode ?? 'nenhuma'})\n${erros}`); });
  // Numa máquina recém-ligada, só ler o Chrome do disco já passou de 20 s. Abrir o
  // navegador não é o que se testa, então a espera por ele é folgada e à parte.
  const comeco = Date.now(), pronto = (async () => {
    for (;;) {
      try {
        const porta = fs.readFileSync(path.join(perfil, 'DevToolsActivePort'), 'utf8').split('\n')[0];
        await fetch(`http://127.0.0.1:${porta}/json/version`);
        console.log(`navegador pronto: ${((Date.now() - comeco) / 1000).toFixed(1)} s`);
        return porta;
      } catch {}
      if (b.exitCode !== null || Date.now() - comeco > 60000) throw new Error('o navegador não abriu');
      await new Promise(r => setTimeout(r, 100));
    }
  })();
  pronto.catch(() => {});
  return async (caminho, pedido) => (await fetch(`http://127.0.0.1:${await pronto}${caminho}`, pedido)).json();
}
