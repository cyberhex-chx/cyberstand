# Mexe no app do Android pelo que está escrito na tela. Usa $pacote.
achar() { # centro do elemento cujo texto casa com $1
  adb exec-out uiautomator dump /dev/tty 2>/dev/null | python3 -I -c '
import re, sys
for n in re.findall(r"<node [^>]*>", sys.stdin.read()):
    if re.search(r"(?:text|content-desc|hint)=\"[^\"]*(?:%s)" % sys.argv[1], n):
        a, b, c, d = map(int, re.search(r"bounds=\"\[(\d+),(\d+)\]\[(\d+),(\d+)\]", n).groups())
        if c > a and d > b: print((a + c) // 2, (b + d) // 2); sys.exit()
sys.exit(1)' "$1"
}
# Só números no nome: o teclado do Android corrige palavras.
entrar() {
  adb shell input tap $(campo); sleep 2
  adb shell input text 4242; adb shell input keyevent ENTER
}
campo() { adb exec-out uiautomator dump /dev/tty 2>/dev/null | grep -oE '<node [^>]*class="android.widget.EditText"[^>]*>' | grep -oE '\[[0-9]+,[0-9]+\]\[[0-9]+,[0-9]+\]' | tr -c '0-9\n' ' ' | awk 'NR==1 {print int(($1+$3)/2), int(($2+$4)/2); ok=1} END {exit !ok}'; }
tocar() { local onde; onde=$(achar "$1") && adb shell input tap $onde; }
