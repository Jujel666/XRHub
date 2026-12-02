; Установщик «Хаб» (Inno Setup 6). Збирається скриптом installer\build.ps1 — версія і відбиток сертифіката
; приходять звідти (з Cargo.toml і файлу підпису), тут їх не змінюй.
#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef CertThumb
  #define CertThumb ""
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
; для поточного користувача, без прав адміністратора (окрім необов'язкового кроку з сертифікатом)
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
; DLL меню Windows 11 може бути завантажена Провідником — тоді заміниться після перезавантаження
Source: "stage\hub_shell.dll"; DestDir: "{app}"; Flags: ignoreversion restartreplace uninsrestartdelete
Source: "stage\hub-shell.msix"; DestDir: "{app}"; Flags: ignoreversion
Source: "stage\hub-signing.cer"; DestDir: "{app}"; Flags: ignoreversion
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
Root: HKCU; Subkey: "Software\Hub"; Flags: uninsdeletekey

[Run]
Filename: "{app}\hub.exe"; Description: "Запустити Хаб"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{app}\hub.exe"; Parameters: "--unregister-shell"; Flags: runhidden waituntilterminated; RunOnceId: "Unshell"
Filename: "powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -Command ""Get-AppxPackage -Name Jujel666.Hub | Remove-AppxPackage"""; Flags: runhidden waituntilterminated; RunOnceId: "UnMsix"
Filename: "{sys}\taskkill.exe"; Parameters: "/IM hub.exe /F"; Flags: runhidden; RunOnceId: "KillApp"

[Code]
var
  MenuPage: TInputOptionWizardPage;

function IsWin11(): Boolean;
var
  V: TWindowsVersion;
begin
  GetWindowsVersionEx(V);
  Result := (V.Major = 10) and (V.Build >= 22000);
end;

procedure InitializeWizard();
begin
  MenuPage := CreateInputOptionPage(wpSelectTasks,
    'Меню Провідника у Windows 11',
    'Як показувати пункти «Хаб» у контекстному меню',
    '⚠  УВАГА. Нове (коротке) контекстне меню Windows 11 приймає лише програми, підписані сертифікатом. ' +
    'Хаб підписано власним САМОПІДПИСАНИМ сертифікатом автора — його НЕ видав і НЕ перевірив жоден ' +
    'центр сертифікації чи Microsoft (це не комерційний, «неліцензійний» сертифікат). Для повного меню ' +
    'установщик додасть цей сертифікат до сховища Windows «Довірені особи» (з''явиться запит прав ' +
    'адміністратора). Обирай перший варіант, лише якщо довіряєш джерелу цього установщика.',
    True, False);
  MenuPage.Add('Повне меню Windows 11 (самопідписаний сертифікат). Я розумію ризики, беру відповідальність ' +
    'на себе й не матиму претензій до автора щодо наслідків цього вибору.');
  MenuPage.Add('Без меню Windows 11 (рекомендовано). Пункти «Хаб» будуть у «Показати більше параметрів» ' +
    '(Shift+F10); система не змінюється, все інше працює так само.');
  MenuPage.SelectedValueIndex := 1;
end;

function ShouldSkipPage(PageID: Integer): Boolean;
begin
  Result := (PageID = MenuPage.ID) and ((not IsWin11()) or (not WizardIsTaskSelected('shellmenu')));
end;

function PS(const Cmd: String): Integer;
var
  Code: Integer;
begin
  if not Exec('powershell.exe', '-NoProfile -ExecutionPolicy Bypass -Command "' + Cmd + '"', '', SW_HIDE,
              ewWaitUntilTerminated, Code) then
    Code := -1;
  Result := Code;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  // оновлення поверх запущеного хаба; старий пакет меню знімаємо, щоб звільнити DLL
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/IM hub.exe /F', '', SW_HIDE, ewWaitUntilTerminated, Code);
  PS('Get-AppxPackage -Name Jujel666.Hub | Remove-AppxPackage');
  Result := '';
end;

procedure ClassicMenu(Mode: String);
var
  Code: Integer;
begin
  Exec(ExpandConstant('{app}\hub.exe'), '--register-shell', '', SW_HIDE, ewWaitUntilTerminated, Code);
  RegWriteStringValue(HKCU, 'Software\Hub', 'ShellMenu', Mode);
end;

function InstallWin11Menu(): Boolean;
var
  Code: Integer;
begin
  Result := False;
  // довіра до сертифіката (LocalMachine\TrustedPeople) — лише з підтвердженням адміністратора (UAC)
  if not ShellExec('runas', ExpandConstant('{sys}\certutil.exe'),
                   '-f -addstore TrustedPeople "' + ExpandConstant('{app}\hub-signing.cer') + '"',
                   '', SW_HIDE, ewWaitUntilTerminated, Code) or (Code <> 0) then
    Exit;
  if PS('Add-AppxPackage -Path ''' + ExpandConstant('{app}\hub-shell.msix') + ''' -ExternalLocation ''' +
        ExpandConstant('{app}') + '''') <> 0 then
    Exit;
  Result := True;
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Code: Integer;
begin
  if CurStep <> ssPostInstall then
    Exit;
  if not WizardIsTaskSelected('shellmenu') then
  begin
    Exec(ExpandConstant('{app}\hub.exe'), '--unregister-shell', '', SW_HIDE, ewWaitUntilTerminated, Code);
    RegWriteStringValue(HKCU, 'Software\Hub', 'ShellMenu', 'none');
  end
  else if IsWin11() and (MenuPage.SelectedValueIndex = 0) then
  begin
    if InstallWin11Menu() then
    begin
      // класичні пункти не потрібні — інакше «Хаб» двічі в «Показати більше параметрів»
      Exec(ExpandConstant('{app}\hub.exe'), '--unregister-shell', '', SW_HIDE, ewWaitUntilTerminated, Code);
      RegWriteStringValue(HKCU, 'Software\Hub', 'ShellMenu', 'win11');
    end
    else
    begin
      ClassicMenu('classic');
      SuppressibleMsgBox('Меню Windows 11 не встановлено (немає дозволу адміністратора або Windows відхилила пакет). ' +
        'Пункти «Хаб» додано в «Показати більше параметрів».', mbInformation, MB_OK, IDOK);
    end;
  end
  else
    ClassicMenu('classic');
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Mode: String;
  Code: Integer;
begin
  if CurUninstallStep = usUninstall then
  begin
    if RegQueryStringValue(HKCU, 'Software\Hub', 'ShellMenu', Mode) and (Mode = 'win11') and ('{#CertThumb}' <> '') then
      if SuppressibleMsgBox('Прибрати сертифікат хабу зі сховища «Довірені особи»? (потрібні права адміністратора)',
                            mbConfirmation, MB_YESNO, IDNO) = IDYES then
        ShellExec('runas', ExpandConstant('{sys}\certutil.exe'), '-delstore TrustedPeople {#CertThumb}', '',
                  SW_HIDE, ewWaitUntilTerminated, Code);
  end;
  if (CurUninstallStep = usPostUninstall) and DirExists(ExpandConstant('{userappdata}\Hub')) then
    // у тихому режимі (/SUPPRESSMSGBOXES) — «Ні»: налаштування лишаються
    if SuppressibleMsgBox('Видалити також налаштування хабу (%APPDATA%\Hub)?', mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES then
      DelTree(ExpandConstant('{userappdata}\Hub'), True, True, True);
end;
