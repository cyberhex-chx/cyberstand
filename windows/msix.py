"""Monta o pacote MSIX da Microsoft Store a partir da pasta já empacotada.

uso: python msix.py <pasta do programa> <versão> <saida.msix>

A Store assina o pacote; aqui ele sai sem assinatura. O nome e o editor de
`loja.json` são provisórios: os de verdade aparecem no Partner Center, em
"Identidade do produto", depois de reservar o nome.
"""
import json, pathlib, shutil, subprocess, sys
from xml.sax.saxutils import quoteattr, escape
from PIL import Image

aqui = pathlib.Path(__file__).parent
programa, versao, saida = pathlib.Path(sys.argv[1]), sys.argv[2], pathlib.Path(sys.argv[3])
loja = json.loads((aqui / "loja.json").read_text(encoding="utf-8"))
pasta = saida.with_suffix("")
shutil.rmtree(pasta, ignore_errors=True)
shutil.copytree(programa, pasta)

(pasta / "imagens").mkdir()
mago = Image.open(aqui.parent / "linux/cyberstand.png").convert("RGBA")
for nome, lado, desenho in [("loja", 50, 50), ("150", 150, 100), ("44", 44, 44)]:
    quadro = Image.new("RGBA", (lado, lado))
    canto = (lado - desenho) // 2
    quadro.paste(mago.resize((desenho, desenho), Image.LANCZOS), (canto, canto))
    quadro.save(pasta / f"imagens/{nome}.png")

(pasta / "AppxManifest.xml").write_text(f"""<?xml version="1.0" encoding="utf-8"?>
<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"
  xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10"
  xmlns:uap3="http://schemas.microsoft.com/appx/manifest/uap/windows10/3"
  xmlns:desktop="http://schemas.microsoft.com/appx/manifest/desktop/windows10"
  xmlns:rescap="http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities"
  IgnorableNamespaces="uap uap3 desktop rescap">
  <Identity Name={quoteattr(loja["nome"])} Publisher={quoteattr(loja["editor"])} Version="{versao}.0" ProcessorArchitecture="x64"/>
  <Properties>
    <DisplayName>cyberspace.</DisplayName>
    <PublisherDisplayName>{escape(loja["editor_visivel"])}</PublisherDisplayName>
    <Logo>imagens\\loja.png</Logo>
  </Properties>
  <Resources><Resource Language="pt-BR"/></Resources>
  <Dependencies><TargetDeviceFamily Name="Windows.Desktop" MinVersion="10.0.19041.0" MaxVersionTested="10.0.26100.0"/></Dependencies>
  <Capabilities>
    <Capability Name="internetClient"/>
    <rescap:Capability Name="runFullTrust"/>
    <DeviceCapability Name="microphone"/>
    <DeviceCapability Name="webcam"/>
  </Capabilities>
  <Applications>
    <Application Id="App" Executable="cyberstand.exe" EntryPoint="Windows.FullTrustApplication">
      <uap:VisualElements DisplayName="cyberspace." Description="Transmita uma janela ou jogo, só com o som dele, direto para os amigos."
        BackgroundColor="transparent" Square150x150Logo="imagens\\150.png" Square44x44Logo="imagens\\44.png"/>
      <Extensions>
        <uap3:Extension Category="windows.protocol">
          <uap3:Protocol Name="cyberstand" Parameters="&quot;%1&quot;"><uap:DisplayName>cyberspace.</uap:DisplayName></uap3:Protocol>
        </uap3:Extension>
        <uap3:Extension Category="windows.protocol">
          <uap3:Protocol Name="cyberspace" Parameters="&quot;%1&quot;"><uap:DisplayName>cyberspace.</uap:DisplayName></uap3:Protocol>
        </uap3:Extension>
        <uap3:Extension Category="windows.appExecutionAlias" Executable="cyberstand.exe" EntryPoint="Windows.FullTrustApplication">
          <uap3:AppExecutionAlias><desktop:ExecutionAlias Alias="cyberstand.exe"/></uap3:AppExecutionAlias>
        </uap3:Extension>
      </Extensions>
    </Application>
  </Applications>
</Package>
""", encoding="utf-8")

ferramentas = sorted(pathlib.Path(r"C:\Program Files (x86)\Windows Kits\10\bin").glob("10.*/x64/makeappx.exe"))
if not ferramentas:
    sys.exit("falta o makeappx, do SDK do Windows")
subprocess.run([ferramentas[-1], "pack", "/o", "/d", pasta, "/p", saida], check=True, stdout=subprocess.DEVNULL)
shutil.rmtree(pasta)
print(saida, saida.stat().st_size // 2**20, "MB")
