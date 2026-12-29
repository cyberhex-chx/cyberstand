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
# Só o som de uma aba, com o do resto do navegador de fora.
export CYBERSTAND_CONFIG=$RUNNER_TEMP/aba.json
ajustes "$CYBERSTAND_CONFIG" Aba
sed -i 's/{/{"som_da_aba":true,/' "$CYBERSTAND_CONFIG"
$app --transmitir teste > aba.log 2>&1 &
ate 30 "aba no ar" no_ar aba.log
node testes/aba.mjs "$edge" "$(link aba.log)" "$(sed -n 's/^aba: //p' aba.log | tr -d '\r')"
# Microfone, pausa e câmera no canto.
export CYBERSTAND_CONFIG=$RUNNER_TEMP/mesa.json
ajustes "$CYBERSTAND_CONFIG" Mesa
node testes/mesa.mjs "$edge" "$app"
