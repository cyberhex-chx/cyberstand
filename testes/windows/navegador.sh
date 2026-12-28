# Transmite do pacote e assiste no Edge, com som. Esta máquina não tem o
# GStreamer instalado: o pacote precisa bastar sozinho.
. testes/windows/comum.sh
[ ! -e /c/gst ]
$app --transmitir teste > t.log 2>&1 &
ate 30 "no ar" no_ar t.log
node testes/navegador.mjs "$edge" "$(link t.log)"
# A câmera usa outros plugins. Aqui não há nenhuma, então vai uma simulada.
export CYBERSTAND_CONFIG=$RUNNER_TEMP/cam.json
ajustes "$CYBERSTAND_CONFIG" Cam
$app --transmitir camera:teste > cam.log 2>&1 &
ate 30 "câmera no ar" no_ar cam.log
node testes/navegador.mjs "$edge" "$(link cam.log)" --sem-som
