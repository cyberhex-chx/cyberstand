# Instala a 1.5.2 publicada, deixa que ela se atualize para esta, atualiza esta de
# verdade e desinstala.
. testes/windows/comum.sh
unset CYBERSTAND_CONFIG
export MSYS2_ARG_CONV_EXCL='*'
f=cyberstand-windows-x64.exe
d="$(cygpath "$LOCALAPPDATA")/Programs/cyberstand"
ajustes_de() { echo "$(cygpath "$APPDATA")/$1/config.json"; }
atalhos="$(cygpath "$APPDATA")/Microsoft/Windows/Start Menu/Programs"
mesa=$(cygpath "$(powershell -Command "[Environment]::GetFolderPath('Desktop')" | tr -d '\r')")
versao() { "$d/cyberstand.exe" --versao | tr -d '\r'; }
e_a_versao() { [ "$(versao)" = "$1" ]; }
instalando() { tasklist | grep -iE 'cyber(stand|space)-[0-9w]'; }

# A última com o nome antigo, com o atalho na área de trabalho.
a_1_5 $f 432bb21f35cfa0122c2b650a97df4ab95fb7ff400878c7a6955272540d5a3b6b
./velho-$f /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /TASKS=atalho
e_a_versao 1.5.2
test -e "$atalhos/cyberstand.lnk"; test -e "$mesa/cyberstand.lnk"
mkdir -p "$(dirname "$(ajustes_de cyberstand)")"
echo '{"nome":"Ana","segredo":"k7m2p-9x01t","kbps":2345}' > "$(ajustes_de cyberstand)"

mkdir release; cp $f release/; cp $f release/cyberspace-windows-x64.exe
anunciar release "$(versao_daqui)" $f cyberspace-windows-x64.exe
servir python release
"$d/cyberstand.exe" --atualizar | cat
ate 90 "1.5.2 atualizada" e_a_versao "$(versao_daqui)"
ate 60 "instalador encerrado" nao instalando
test -e "$atalhos/cyberspace.lnk"; test -e "$mesa/cyberspace.lnk"
test ! -e "$atalhos/cyberstand.lnk"; test ! -e "$mesa/cyberstand.lnk"
for e in cyberstand cyberspace; do
  reg query "HKCU\\Software\\Classes\\$e\\shell\\open\\command" | grep -F 'cyberstand.exe" "%1"'
done
# A mesma sala, sem apagar os ajustes da 1.5.
"$d/cyberstand.exe" --transmitir teste > da15.log 2>&1 & app=$!
ate 40 "a mesma sala depois de atualizar" grep -q '#k7m2p-9x01t' da15.log
kill $app
grep '"kbps": 2345' "$(ajustes_de cyberspace)"
grep 2345 "$(ajustes_de cyberstand)"

# Desta para uma mais nova: este mesmo instalador faz o papel dela.
anunciar release 99.0.0 $f cyberspace-windows-x64.exe
rm "$d/LEIA-ME.txt"
"$d/cyberstand.exe" --atualizar | cat
ate 60 "atualização instalada" test -e "$d/LEIA-ME.txt"
ate 60 "instalador encerrado" nao instalando
e_a_versao "$(versao_daqui)"
"$d/unins000.exe" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART
sumiu() { [ ! -e "$d/cyberstand.exe" ] && ! reg query 'HKCU\Software\Classes\cyberstand' && ! reg query 'HKCU\Software\Classes\cyberspace' && [ ! -e "$atalhos/cyberspace.lnk" ]; }
ate 60 "desinstalado" sumiu
