; Установщик «Автокликер» (Inno Setup 6)
#ifndef AppVersion
  #define AppVersion "2.17.0"
#endif

[Setup]
AppId={{6F1C2B7E-4A3D-4C8E-9B21-AC1A0C11C2E5}
AppName=Автокликер
AppVersion={#AppVersion}
AppVerName=Автокликер {#AppVersion}
AppPublisher=serhii1staf
AppPublisherURL=https://github.com/serhii1staf/gvvvvvvvvvvvvvv
AppSupportURL=https://github.com/serhii1staf/gvvvvvvvvvvvvvv/releases
DefaultDirName={autopf}\AutoClicker
DefaultGroupName=Автокликер
DisableProgramGroupPage=yes
DisableDirPage=yes
DisableReadyPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
OutputDir=..\dist
OutputBaseFilename=AutoClicker-Setup
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\AutoClicker.exe
UninstallDisplayName=Автокликер
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=force
RestartApplications=no
VersionInfoVersion={#AppVersion}
VersionInfoDescription=Установщик «Автокликер»
VersionInfoProductName=Автокликер

[Languages]
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"

[Tasks]
Name: "desktopicon"; Description: "Ярлык на рабочем столе"; GroupDescription: "Ярлыки:"

[Files]
Source: "..\target\release\AutoClicker.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Автокликер"; Filename: "{app}\AutoClicker.exe"
Name: "{autodesktop}\Автокликер"; Filename: "{app}\AutoClicker.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\AutoClicker.exe"; Description: "Запустить Автокликер"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
Type: filesandordirs; Name: "{userappdata}\AutoClicker"
