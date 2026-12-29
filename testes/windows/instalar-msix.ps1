# Assina com um certificado que só existe nesta máquina, e instala.
$ErrorActionPreference = 'Stop'
$editor = (Get-Content windows/loja.json -Raw | ConvertFrom-Json).editor
$c = New-SelfSignedCertificate -Type Custom -Subject $editor -KeyUsage DigitalSignature -CertStoreLocation Cert:\CurrentUser\My -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}')
Export-Certificate -Cert $c -FilePath teste.cer | Out-Null
Import-Certificate -FilePath teste.cer -CertStoreLocation Cert:\LocalMachine\TrustedPeople | Out-Null
$f = (Get-ChildItem 'C:\Program Files (x86)\Windows Kits\10\bin\10.*\x64\signtool.exe' | Sort-Object FullName)[-1].FullName
& $f sign /fd SHA256 /sha1 $c.Thumbprint cyberstand-loja.msix
if ($LASTEXITCODE) { exit 1 }
Add-AppxPackage -Path cyberstand-loja.msix
Get-AppxPackage *cyberstand* | Format-List PackageFullName, Status
