"""Monta a pasta distribuível: programa, plugins usados e as DLLs de que dependem."""
import pathlib, shutil, sys
import pefile

exe, gst, destino = map(pathlib.Path, sys.argv[1:4])
PLUGINS = """coreelements app audioconvert audioresample audiotestsrc videotestsrc videoconvertscale videorate
opus rtp rtpmanager webrtc nice dtls srtp sctp videoparsersbad openh264
d3d11 nvcodec amfcodec qsv mediafoundation wasapi2 volume replaygain audiomixer jpeg isomp4 audioparsers""".split()

shutil.rmtree(destino, ignore_errors=True)
(destino / "plugins").mkdir(parents=True)
shutil.copy(exe, destino)
fila = [exe]
for p in PLUGINS:
    achados = list((gst / "lib/gstreamer-1.0").glob(f"*gst{p}.dll"))
    if not achados:
        sys.exit(f"plugin ausente no GStreamer: {p}")
    shutil.copy(achados[0], destino / "plugins")
    fila.append(achados[0])

dlls = {d.name.lower(): d for d in (gst / "bin").glob("*.dll")}
copiadas = set()
while fila:
    pe = pefile.PE(str(fila.pop()), fast_load=True)
    pe.parse_data_directories([pefile.DIRECTORY_ENTRY[f"IMAGE_DIRECTORY_ENTRY_{t}"] for t in ("IMPORT", "DELAY_IMPORT")])
    for i in getattr(pe, "DIRECTORY_ENTRY_IMPORT", []) + getattr(pe, "DIRECTORY_ENTRY_DELAY_IMPORT", []):
        n = i.dll.decode().lower()
        if n in dlls and n not in copiadas:
            copiadas.add(n)
            shutil.copy(dlls[n], destino)
            fila.append(dlls[n])

# O runtime do Visual C++ nem sempre está instalado no PC de quem baixa.
for n in ("vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll"):
    if not (destino / n).exists():
        shutil.copy(pathlib.Path(r"C:\Windows\System32") / n, destino)

licencas = gst / "share/licenses"
if licencas.is_dir():
    shutil.copytree(licencas, destino / "licencas")
(destino / "licencas").mkdir(exist_ok=True)
shutil.copy(pathlib.Path(__file__).parents[1] / "marca/fontes/OFL.txt", destino / "licencas/fonte-JetBrainsMono-OFL.txt")
shutil.copy(pathlib.Path(__file__).parents[1] / "LICENSE", destino / "licencas/cyberspace-GPL-3.0.txt")
shutil.copy(pathlib.Path(__file__).with_name("LEIA-ME.txt"), destino)
print(len(copiadas), "DLLs,", sum(f.stat().st_size for f in destino.rglob("*") if f.is_file()) // 2**20, "MB")
