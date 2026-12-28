#ifndef MyAppVersion
  #define MyAppVersion "1.6.21"
#endif
#ifndef MyBuildNumber
  #define MyBuildNumber "0"
#endif
#ifndef MyOutputBaseFilename
  #define MyOutputBaseFilename "Windows-RDP-Manager-v" + MyAppVersion + "-build" + MyBuildNumber + "-win-x64-setup"
#endif

#define MyAppName "Windows RDP Manager"
#define MyAppPublisher "Vagner Luz do Carmo"
#define MyAppURL "https://github.com/vluzrmos/windows-rdp-manager"
#define MyAppExeName "Windows RDP Manager.exe"
#define MyAppUserModelId "br.com.vluzrmos.windowsrdpmanager"
; O Explorer guarda os ícones pelo caminho do arquivo: ícone novo precisa de nome novo.
#define MyAppIconName "icon-" + Copy(GetSHA1OfFile(AddBackslash(SourcePath) + "icon.ico"), 1, 8) + ".ico"

[Setup]
AppId=br.com.vluzrmos.windowsrdpmanager
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}/issues
AppUpdatesURL={#MyAppURL}/releases
DefaultDirName={localappdata}\Programs\windows-rdp-manager
DefaultGroupName={#MyAppName}
UsePreviousAppDir=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
DisableWelcomePage=yes
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
DisableFinishedPage=yes
ShowLanguageDialog=no
SetupIconFile=icon.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
UninstallDisplayName={#MyAppName} {#MyAppVersion}
OutputDir=..\release
OutputBaseFilename={#MyOutputBaseFilename}
Compression=lzma2/normal
SolidCompression=no
WizardStyle=modern
; Faz o Explorer reler os ícones no fim da instalação
ChangesAssociations=yes
CloseApplications=force
CloseApplicationsFilter=*.exe
RestartApplications=no
VersionInfoVersion={#MyAppVersion}.{#MyBuildNumber}
VersionInfoCompany={#MyAppPublisher}
VersionInfoDescription=Instalador do {#MyAppName}
VersionInfoProductName={#MyAppName}
VersionInfoProductVersion={#MyAppVersion}
VersionInfoCopyright=Copyright (c) 2025-2026 {#MyAppPublisher} (MIT)

[Languages]
Name: "brazilianportuguese"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Files]
Source: "..\target\release\windows-rdp-manager.exe"; DestDir: "{app}"; DestName: "{#MyAppExeName}"; Flags: ignoreversion
; Os ícones de versões anteriores ficam até a desinstalação, pois um atalho fixado pode usá-los
Source: "icon.ico"; DestDir: "{app}"; DestName: "{#MyAppIconName}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\{#MyAppIconName}"; AppUserModelID: "{#MyAppUserModelId}"
Name: "{userdesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\{#MyAppIconName}"; AppUserModelID: "{#MyAppUserModelId}"

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Uninstall\br.com.vluzrmos.windowsrdpmanager_is1"; ValueType: string; ValueName: "BuildNumber"; ValueData: "{#MyBuildNumber}"; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueName: "{#MyAppName}"; Flags: dontcreatekey uninsdeletevalue

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "Abrir {#MyAppName}"; Flags: nowait skipifsilent

[Code]
const
  OUR_UNINSTALL_KEY = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\br.com.vluzrmos.windowsrdpmanager_is1';
  LEGACY_UNINSTALL_KEY = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\b4962ed0-59ee-57fe-9e86-3c2c45cdd588';
  LEGACY_APP_REG_KEY = 'Software\b4962ed0-59ee-57fe-9e86-3c2c45cdd588';
  RUN_KEY = 'Software\Microsoft\Windows\CurrentVersion\Run';
  LEGACY_RUN_VALUE = 'electron.app.Windows RDP Manager';
  OUR_RUN_VALUE = 'Windows RDP Manager';
  CN_COMMAND = $BD11;

var
  HadLegacyAutostart: Boolean;

function CompareVersion(V1, V2: string): Integer;
var
  P, N1, N2: Integer;
begin
  Result := 0;
  while (Result = 0) and ((V1 <> '') or (V2 <> '')) do
  begin
    P := Pos('.', V1);
    if P > 0 then
    begin
      N1 := StrToIntDef(Copy(V1, 1, P - 1), 0);
      Delete(V1, 1, P);
    end
    else if V1 <> '' then
    begin
      N1 := StrToIntDef(V1, 0);
      V1 := '';
    end
    else
      N1 := 0;

    P := Pos('.', V2);
    if P > 0 then
    begin
      N2 := StrToIntDef(Copy(V2, 1, P - 1), 0);
      Delete(V2, 1, P);
    end
    else if V2 <> '' then
    begin
      N2 := StrToIntDef(V2, 0);
      V2 := '';
    end
    else
      N2 := 0;

    if N1 < N2 then
      Result := -1
    else if N1 > N2 then
      Result := 1;
  end;
end;

function HasCmdLineSwitch(const SwitchName: string): Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
  begin
    if CompareText(ParamStr(I), SwitchName) = 0 then
    begin
      Result := True;
      Exit;
    end;
  end;
end;

function ExtractExecutablePath(const CmdLine: string): string;
var
  S: string;
  P: Integer;
begin
  S := Trim(CmdLine);
  if S = '' then
  begin
    Result := '';
    Exit;
  end;

  if S[1] = '"' then
  begin
    Delete(S, 1, 1);
    P := Pos('"', S);
    if P > 0 then
      Result := Copy(S, 1, P - 1)
    else
      Result := S;
  end
  else
  begin
    if FileExists(S) then
      Result := S
    else
    begin
      P := Pos(' ', S);
      if P > 0 then
        Result := Copy(S, 1, P - 1)
      else
        Result := S;
    end;
  end;
end;

function InitializeSetup(): Boolean;
var
  InstalledDir, InstalledExe, InstalledVer, InstalledBuildStr: string;
  InstalledBuild, TargetBuild, Cmp, ErrorCode: Integer;
begin
  Result := True;

  if HasCmdLineSwitch('/FORCE') or HasCmdLineSwitch('/REINSTALL') then
    Exit;

  InstalledDir := '';
  if (not RegQueryStringValue(HKCU, OUR_UNINSTALL_KEY, 'InstallLocation', InstalledDir)) or (Trim(InstalledDir) = '') then
    InstalledDir := ExpandConstant('{localappdata}\Programs\windows-rdp-manager');

  InstalledExe := AddBackslash(InstalledDir) + '{#MyAppExeName}';

  if FileExists(InstalledExe) and
     RegQueryStringValue(HKCU, OUR_UNINSTALL_KEY, 'DisplayVersion', InstalledVer) then
  begin
    InstalledBuildStr := '0';
    RegQueryStringValue(HKCU, OUR_UNINSTALL_KEY, 'BuildNumber', InstalledBuildStr);
    InstalledBuild := StrToIntDef(InstalledBuildStr, 0);
    TargetBuild := StrToIntDef('{#MyBuildNumber}', 0);

    Cmp := CompareVersion(InstalledVer, '{#MyAppVersion}');
    if (Cmp > 0) or ((Cmp = 0) and (InstalledBuild >= TargetBuild)) then
    begin
      ShellExec('', InstalledExe, '', '', SW_SHOWNORMAL, ewNoWait, ErrorCode);
      Result := False;
    end;
  end;
end;

procedure CurPageChanged(CurPageID: Integer);
begin
  if CurPageID = wpReady then
  begin
    PostMessage(WizardForm.NextButton.Handle, CN_COMMAND, 0, 0);
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): string;
var
  LegacyCmd, LegacyExe, LegacyDir, SelfExeName: string;
  ResultCode: Integer;
begin
  HadLegacyAutostart := RegValueExists(HKCU, RUN_KEY, LEGACY_RUN_VALUE);

  { Encerra instâncias em execução para evitar bloqueio de arquivos na atualização }
  SelfExeName := ExtractFileName(ExpandConstant('{srcexe}'));
  if CompareText(SelfExeName, '{#MyAppExeName}') <> 0 then
    Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM "{#MyAppExeName}"', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  if CompareText(SelfExeName, 'windows-rdp-manager.exe') <> 0 then
    Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM "windows-rdp-manager.exe"', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM "RdpHost.exe"', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);

  { Remove instalação legada v1 (Electron / NSIS) preservando %APPDATA%\windows-rdp-manager }
  LegacyCmd := '';
  if not RegQueryStringValue(HKCU, LEGACY_UNINSTALL_KEY, 'UninstallString', LegacyCmd) then
    RegQueryStringValue(HKCU, LEGACY_UNINSTALL_KEY, 'QuietUninstallString', LegacyCmd);

  if LegacyCmd <> '' then
  begin
    LegacyExe := ExtractExecutablePath(LegacyCmd);
    if (LegacyExe <> '') and FileExists(LegacyExe) then
    begin
      LegacyDir := ExtractFileDir(LegacyExe);
      { _?= força o desinstalador NSIS a executar de forma síncrona no diretório }
      Exec(LegacyExe, '/currentuser /S _?=' + LegacyDir, '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
      DeleteFile(LegacyExe);
    end;
    RegDeleteKeyIncludingSubkeys(HKCU, LEGACY_UNINSTALL_KEY);
    RegDeleteKeyIncludingSubkeys(HKCU, LEGACY_APP_REG_KEY);
  end;

  Result := '';
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  AppExe: string;
begin
  if CurStep = ssPostInstall then
  begin
    AppExe := ExpandConstant('{app}\{#MyAppExeName}');
    if HadLegacyAutostart or RegValueExists(HKCU, RUN_KEY, OUR_RUN_VALUE) then
    begin
      RegWriteStringValue(HKCU, RUN_KEY, OUR_RUN_VALUE, '"' + AppExe + '" --hidden');
    end;
    if RegValueExists(HKCU, RUN_KEY, LEGACY_RUN_VALUE) then
    begin
      RegDeleteValue(HKCU, RUN_KEY, LEGACY_RUN_VALUE);
    end;
  end;
end;
