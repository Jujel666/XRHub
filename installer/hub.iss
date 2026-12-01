; Установщик «Хаб» (Inno Setup 6). Збирається скриптом installer\build.ps1 — версія приходить звідти
; (з Cargo.toml), тут її не змінюй.
#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif

[Setup]
AppId={{B7E4C2D1-5A3F-4F6B-9C8E-2D1A7F3E5B90}
AppName=Хаб
AppVersion={#AppVersion}
AppVerName=Хаб {#AppVersion}
AppPublisher=Jujel666
AppCopyright=Copyright (c) 2026 Jujel666. MIT OR Apache-2.0
LicenseFile=LICENSE-SETUP.txt
VersionInfoVersion={#AppVersion}
VersionInfoCompany=Jujel666
VersionInfoDescription=Хаб — установщик
VersionInfoCopyright=Copyright (c) 2026 Jujel666
VersionInfoProductName=Хаб
VersionInfoProductVersion={#AppVersion}
; для поточного користувача, без прав адміністратора
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\Hub
DisableProgramGroupPage=yes
DisableDirPage=auto
OutputDir=..\dist
OutputBaseFilename=hub-setup-{#AppVersion}
SetupIconFile=..\assets\hub.ico
UninstallDisplayIcon={app}\hub.exe
UninstallDisplayName=Хаб
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
CloseApplications=force
RestartApplications=no

[Languages]
Name: "ukrainian"; MessagesFile: "compiler:Languages\Ukrainian.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "shellmenu"; Description: "Меню «Хаб» у Провіднику (правий клік по файлу, папці, робочому столу)"; GroupDescription: "Додатково:"
Name: "autostart"; Description: "Запускати разом з Windows (у треї)"; GroupDescription: "Додатково:"
Name: "desktopicon"; Description: "Ярлик на робочому столі"; GroupDescription: "Додатково:"; Flags: unchecked

[Files]
Source: "stage\hub.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "stage\hub.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "stage\LICENSE-MIT"; DestDir: "{app}"; Flags: ignoreversion
Source: "stage\LICENSE-APACHE"; DestDir: "{app}"; Flags: ignoreversion
Source: "stage\THIRD-PARTY-NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "stage\PRIVACY.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "stage\CHANGELOG.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "stage\README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Хаб"; Filename: "{app}\hub.exe"
Name: "{autodesktop}\Хаб"; Filename: "{app}\hub.exe"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Hub"; ValueData: """{app}\hub.exe"""; Tasks: autostart; Flags: uninsdeletevalue
; автозапуск, увімкнений пізніше в самій програмі, теж прибираємо при видаленні
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "Hub"; Flags: uninsdeletevalue dontcreatekey

[Run]
Filename: "{app}\hub.exe"; Parameters: "--register-shell"; Tasks: shellmenu; Flags: runhidden waituntilterminated
Filename: "{app}\hub.exe"; Description: "Запустити Хаб"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{app}\hub.exe"; Parameters: "--unregister-shell"; Flags: runhidden waituntilterminated; RunOnceId: "Unshell"
Filename: "{sys}\taskkill.exe"; Parameters: "/IM hub.exe /F"; Flags: runhidden; RunOnceId: "KillApp"

[Code]
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  // оновлення поверх запущеного хаба
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/IM hub.exe /F', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Result := '';
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Code: Integer;
begin
  // меню Провідника вимкнули при оновленні — прибрати старе
  if (CurStep = ssPostInstall) and (not WizardIsTaskSelected('shellmenu')) then
    Exec(ExpandConstant('{app}\hub.exe'), '--unregister-shell', '', SW_HIDE, ewWaitUntilTerminated, Code);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if (CurUninstallStep = usPostUninstall) and DirExists(ExpandConstant('{userappdata}\Hub')) then
    // у тихому режимі (/SUPPRESSMSGBOXES) — «Ні»: налаштування лишаються
    if SuppressibleMsgBox('Видалити також налаштування хабу (%APPDATA%\Hub)?', mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES then
      DelTree(ExpandConstant('{userappdata}\Hub'), True, True, True);
end;
