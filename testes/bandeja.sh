# Abre a janela do app numa tela virtual, acha o ícone na bandeja e o fecha por ela.
# uso: dbus-run-session xvfb-run testes/bandeja.sh <programa>
set -euo pipefail
. testes/esperar.sh
"$1" > bandeja.log 2>&1 &
app=$!
nome() { gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus --method org.freedesktop.DBus.ListNames | grep -o 'org.kde.StatusNotifierItem-[0-9-]*' | head -1 | grep .; }
ate 30 "ícone na bandeja" nome
n=$(nome)
pedir() { gdbus call --session --dest "$n" --object-path "$@"; }
pedir /StatusNotifierItem --method org.freedesktop.DBus.Properties.Get org.kde.StatusNotifierItem ToolTip | grep 'não está transmitindo'
menu=$(pedir /MenuBar --method com.canonical.dbusmenu.GetLayout 0 -- -1 '[]')
sair=$(grep -oP '\((?:int32 )?\K\d+(?=, \{[^}]*Sair)' <<< "$menu" | tail -1)
[ -n "$sair" ] || { echo "sem Sair no menu: $menu"; exit 1; }
# Espera a janela existir, para o pedido passar por ela.
ate 20 "janela aberta" grep 'placa:' bandeja.log
# O comando que os atalhos do Hyprland chamam chega à cópia aberta.
"$1" --atalho clipe
ate 5 "atalho recebido" grep 'atalho: clipe' bandeja.log
nao() { if "$@"; then echo "não devia dar certo: $*"; exit 1; fi; }
nao "$1" --atalho nada
inicio=$SECONDS
pedir /MenuBar --method com.canonical.dbusmenu.Event "$sair" clicked '<0>' 0 > /dev/null
fechou() { ! kill -0 $app 2> /dev/null; }
ate 15 "app fechado" fechou
wait $app
echo "fechou em $((SECONDS - inicio)) s"
# Fechar à força é só para janelas que não respondem.
nao grep 'não fechou sozinha' bandeja.log
# Com o app fechado, o atalho diz que não há a quem pedir.
nao "$1" --atalho clipe
