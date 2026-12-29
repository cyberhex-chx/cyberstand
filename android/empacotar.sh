# Monta o .apk só com as ferramentas do SDK do Android. uso: bash android/empacotar.sh <saida.apk>
# A chave vem de CHAVE_ANDROID (arquivo .p12) e SENHA_ANDROID. O Android só
# atualiza um app se a chave for a mesma de antes.
set -e
saida=$(realpath -m "$1"); cd "$(dirname "$0")"
sdk=${ANDROID_HOME:-$HOME/Android/Sdk}
bt=$(ls -d "$sdk"/build-tools/[0-9]*.0.0 | sort -V | tail -1)
jar=$(ls "$sdk"/platforms/android-3[5-9]*/android.jar | sort -V | tail -1)
versao=$(sed -n 's/^version = "\(.*\)"/\1/p' ../Cargo.toml | head -1)
IFS=. read -r a b c <<< "$versao"
o=$(mktemp -d); trap 'rm -r "$o"' EXIT
cp -r AndroidManifest.xml res src "$o"; cd "$o"
# Só nos testes: outra página, servida pelo computador.
if [ -n "$PAGINA" ]; then
  sed -i "s|PAGINA = \".*\"|PAGINA = \"$PAGINA\"|" src/Principal.java
  sed -i 's|<application |<application android:usesCleartextTraffic="true" |' AndroidManifest.xml
fi
"$bt/aapt2" compile --dir res -o "$o/res.zip"
"$bt/aapt2" link -I "$jar" --manifest AndroidManifest.xml --java "$o/gen" --min-sdk-version 30 --target-sdk-version 35 \
  --version-code $((a * 10000 + b * 100 + c)) --version-name "$versao" -o "$o/base.apk" "$o/res.zip"
javac -nowarn --release 17 -cp "$jar" -d "$o/classes" src/*.java $(find "$o/gen" -name '*.java')
"$bt/d8" --release --min-api 30 --lib "$jar" --output "$o" $(find "$o/classes" -name '*.class')
(cd "$o" && zip -qj base.apk classes.dex)
"$bt/zipalign" -f 4 "$o/base.apk" "$o/pronto.apk"
"$bt/apksigner" sign --ks "$CHAVE_ANDROID" --ks-pass env:SENHA_ANDROID --out "$saida" "$o/pronto.apk"
"$bt/apksigner" verify --print-certs "$saida" | head -2
