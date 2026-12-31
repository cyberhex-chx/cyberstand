; Instalador do Windows. Só para o usuário atual, então não pede administrador.
; AppId, pasta, programa e nome do arquivo são os da 1.x: é o que a faz se atualizar.
#ifndef Versao
  #define Versao "0.0.0"
#endif
[Setup]
AppId={{B4D2F0B5-6B0E-4C35-9C0B-6A5C1E7D93F2}
AppName=cyberspace.
AppVersion={#Versao}
AppPublisher=cyberhex.
AppPublisherURL=https://github.com/cyberhex-chx/cyberstand
DefaultDirName={localappdata}\Programs\cyberstand
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.19041
SourceDir=..
OutputDir=.
OutputBaseFilename=cyberstand-windows-x64
SetupIconFile=windows\cyberstand.ico
UninstallDisplayIcon={app}\cyberstand.exe
UninstallDisplayName=cyberspace.
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
CloseApplications=yes
[Languages]
Name: "ptbr"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"
[Tasks]
Name: "atalho"; Description: "Criar atalho na área de trabalho"
[InstallDelete]
; Plugins de uma versão anterior não podem se misturar com os novos.
Type: filesandordirs; Name: "{app}\plugins"
; Os atalhos com o nome da 1.x; os novos entram no lugar.
Type: files; Name: "{autoprograms}\cyberstand.lnk"
Type: files; Name: "{autodesktop}\cyberstand.lnk"
[Files]
Source: "pacote\cyberstand\*"; DestDir: "{app}"; Flags: recursesubdirs ignoreversion
[Icons]
Name: "{autoprograms}\cyberspace"; Filename: "{app}\cyberstand.exe"
Name: "{autodesktop}\cyberspace"; Filename: "{app}\cyberstand.exe"; Tasks: atalho
[Registry]
; O navegador entrega os links cyberstand:// e cyberspace:// ao app.
Root: HKCU; Subkey: "Software\Classes\cyberstand"; ValueType: string; ValueData: "URL:cyberstand"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\cyberstand"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\cyberstand\DefaultIcon"; ValueType: string; ValueData: "{app}\cyberstand.exe,0"
Root: HKCU; Subkey: "Software\Classes\cyberstand\shell\open\command"; ValueType: string; ValueData: """{app}\cyberstand.exe"" ""%1"""
Root: HKCU; Subkey: "Software\Classes\cyberspace"; ValueType: string; ValueData: "URL:cyberspace"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\cyberspace"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\cyberspace\DefaultIcon"; ValueType: string; ValueData: "{app}\cyberstand.exe,0"
Root: HKCU; Subkey: "Software\Classes\cyberspace\shell\open\command"; ValueType: string; ValueData: """{app}\cyberstand.exe"" ""%1"""
[Run]
Filename: "{app}\cyberstand.exe"; Description: "Abrir o cyberspace."; Flags: nowait postinstall skipifsilent
; O próprio app chama o instalador ao se atualizar e pede para ser reaberto.
Filename: "{app}\cyberstand.exe"; Flags: nowait; Check: Reabrir
[Code]
function Reabrir: Boolean;
begin
  Result := ExpandConstant('{param:ABRIR|0}') = '1';
end;
