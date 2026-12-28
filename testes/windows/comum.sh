. testes/esperar.sh
app=pacote/cyberstand/cyberstand.exe
edge="/c/Program Files (x86)/Microsoft/Edge/Application/msedge.exe"
export CYBERSTAND_CONFIG=$RUNNER_TEMP/a.json
ajustes "$CYBERSTAND_CONFIG" Ana
# Imitação do Discord: só o nome do processo importa.
abrir_discord() {
  cp /c/Windows/System32/PING.EXE Discord.exe
  ./Discord.exe -n 120 127.0.0.1 > /dev/null &
  ate 10 "Discord aberto" pid_do_discord
}
pid_do_discord() { tasklist //FI "IMAGENAME eq Discord.exe" //FO CSV //NH | tr -d '"\r' | grep '^Discord' | cut -d, -f2 | grep .; }
