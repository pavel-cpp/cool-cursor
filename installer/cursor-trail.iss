; Build: cargo build --release, then ISCC.exe installer\cursor-trail.iss
#define AppName "Cursor Trail"
#define AppVersion "1.0.0"
#define AppExe "cursor-trail.exe"
#define RunKey "Software\Microsoft\Windows\CurrentVersion\Run"
; Same value name as in src\tray.rs
#define RunValue "CursorTrail"

[Setup]
AppId={{6F0C2B8E-3D1A-4E57-9C4B-A1F27D5E8B30}
AppName={#AppName}
AppVersion={#AppVersion}
DefaultDirName={autopf}\{#AppName}
DisableProgramGroupPage=yes
; Per-user install: no administrator prompt.
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Setup and uninstall ask to close a running copy.
AppMutex=CursorTrail.SingleInstance
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\{#AppExe}
LicenseFile=..\LICENSE
OutputDir=..\dist
OutputBaseFilename=cursor-trail-setup-{#AppVersion}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Languages]
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
ru.Autostart=Запускать при входе в Windows
en.Autostart=Start when I sign in to Windows

[Tasks]
Name: "autostart"; Description: "{cm:Autostart}"

[Files]
Source: "..\target\release\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"
Source: "..\LICENSE-MIT-glycin"; DestDir: "{app}"

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"

[Registry]
Root: HKCU; Subkey: "{#RunKey}"; ValueType: string; ValueName: "{#RunValue}"; ValueData: """{app}\{#AppExe}"""; Tasks: autostart

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent

[Code]
// Autostart may have been switched on from the tray, so remove it regardless of the task.
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
    RegDeleteValue(HKEY_CURRENT_USER, '{#RunKey}', '{#RunValue}');
end;
