; Скрипт установщика (Inno Setup). Версию передаёт сборка: ISCC /DAppVersion=1.5.0
#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif

[Setup]
AppId={{6F3B5C1A-8E4D-4B7A-9C2E-5D1A7F0B3E42}
AppName=Zapret App
AppVersion={#AppVersion}
AppPublisher=SpaceX-bit
AppPublisherURL=https://github.com/SpaceX-bit/Zapret-app
DefaultDirName={autopf}\Zapret App
DefaultGroupName=Zapret App
DisableProgramGroupPage=yes
UninstallDisplayIcon={app}\zapret-app.exe
SetupIconFile=app.ico
OutputDir=dist
OutputBaseFilename=zapret-app-setup
Compression=lzma2
SolidCompression=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
WizardStyle=modern
CloseApplications=yes

[Languages]
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"

[Tasks]
Name: "desktopicon"; Description: "Создать ярлык на рабочем столе"; GroupDescription: "Ярлыки:"

[Files]
Source: "target\release\zapret-app.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autodesktop}\Zapret App"; Filename: "{app}\zapret-app.exe"; Tasks: desktopicon
Name: "{group}\Zapret App"; Filename: "{app}\zapret-app.exe"
Name: "{group}\Удалить Zapret App"; Filename: "{uninstallexe}"

[Run]
Filename: "{app}\zapret-app.exe"; Description: "Запустить Zapret App"; Flags: nowait postinstall skipifsilent runascurrentuser

[UninstallRun]
Filename: "taskkill.exe"; Parameters: "/f /im winws.exe"; Flags: runhidden; RunOnceId: "KillWinws"
Filename: "taskkill.exe"; Parameters: "/f /im zapret-app.exe"; Flags: runhidden; RunOnceId: "KillApp"
Filename: "schtasks.exe"; Parameters: "/delete /tn ""ZapretApp"" /f"; Flags: runhidden; RunOnceId: "DelTask"
