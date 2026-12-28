# Transmite do pacote e assiste no Edge, com som. Esta máquina não tem o
# GStreamer instalado: o pacote precisa bastar sozinho.
. testes/windows/comum.sh
[ ! -e /c/gst ]
$app --transmitir teste > t.log 2>&1 &
ate 30 "no ar" no_ar t.log
node testes/navegador.mjs "$edge" "$(link t.log)"
