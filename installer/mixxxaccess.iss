; Mixxx Access installer (Inno Setup 6).
; Built by tools\build-release.ps1, which passes AppVersion, SourceDir and
; OutputDir. SourceDir is the assembled release folder (dist\MixxxAccess).

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef SourceDir
  #define SourceDir "..\dist\MixxxAccess"
#endif
#ifndef OutputDir
  #define OutputDir "..\dist"
#endif

#define AppName "Mixxx Access"
#define AppExe "mixxxaccess.exe"
#define MyAppPublisher "Hermis Kasperavičius"
#define MyAppURL "http://hermisk.lt"

[Setup]
; Never change AppId: it identifies the installation for updates/uninstall.
AppId={{6F0C2A3E-8B41-4D7A-9E15-3C2B7A9D4E61}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}
AppUpdatesURL={#MyAppURL}
AppCopyright=Copyright (C) 2026 {#MyAppPublisher}
VersionInfoCompany={#MyAppPublisher}
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
; Per machine by default; "Install for me only" is offered and needs no admin.
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
; Same name as INSTANCE_MUTEX in app/src/main.rs: setup asks to close a
; running Mixxx Access (whose plugin is loaded in Mixxx) before replacing files.
AppMutex=MixxxAccessRunning
OutputDir={#OutputDir}
OutputBaseFilename=MixxxAccess-{#AppVersion}-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
UninstallDisplayName={#AppName}
UninstallDisplayIcon={app}\{#AppExe}

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\{#AppName}\{#AppName}"; Filename: "{app}\{#AppExe}"; Comment: "Start Mixxx with screen reader support"
Name: "{autoprograms}\{#AppName}\{#AppName} README"; Filename: "{app}\README.txt"
Name: "{autoprograms}\{#AppName}\{#AppName} settings"; Filename: "{app}\{#AppExe}"; Parameters: "--open-settings"; Comment: "Change the Mixxx Access keys"
Name: "{autoprograms}\{#AppName}\Uninstall {#AppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Run]
Filename: "{app}\README.txt"; Description: "Read the README"; Flags: postinstall shellexec skipifsilent unchecked
Filename: "{app}\{#AppExe}"; Description: "Start {#AppName} now"; Flags: postinstall nowait skipifsilent runasoriginaluser

[Registry]
; Where Mixxx is (found by setup or chosen by the user). Mixxx Access reads it
; (app/src/registry.rs); HKA is HKLM for all users, HKCU for "just me".
Root: HKA; Subkey: "Software\Mixxx Access"; ValueType: string; ValueName: "MixxxPath"; ValueData: "{code:MixxxPathValue}"; Flags: uninsdeletekey

[InstallDelete]
; Versions before 1.3 had a key list; the key editor shows the keys now.
Type: files; Name: "{app}\KEYS.txt"
Type: files; Name: "{autoprograms}\{#AppName}\{#AppName} keys.lnk"

[UninstallDelete]
; Left by versions before 1.0.
Type: files; Name: "{app}\setup.toml"

[Code]
const
  UninstallKey = 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall';

var
  MixxxPage: TInputFileWizardPage;

{ Mixxx's own installer registers its folder under the uninstall keys. }
function FindMixxxIn(RootKey: Integer; var Path: String): Boolean;
var
  Names: TArrayOfString;
  I: Integer;
  Name, Location: String;
begin
  Result := False;
  if not RegGetSubkeyNames(RootKey, UninstallKey, Names) then
    Exit;
  for I := 0 to GetArrayLength(Names) - 1 do
  begin
    if RegQueryStringValue(RootKey, UninstallKey + '\' + Names[I], 'DisplayName', Name) and
       (CompareText(Name, 'Mixxx') = 0) and
       RegQueryStringValue(RootKey, UninstallKey + '\' + Names[I], 'InstallLocation', Location) and
       FileExists(AddBackslash(Location) + 'mixxx.exe') then
    begin
      Path := AddBackslash(Location) + 'mixxx.exe';
      Result := True;
      Exit;
    end;
  end;
end;

function DetectMixxx: String;
begin
  Result := '';
  if FindMixxxIn(HKLM64, Result) or FindMixxxIn(HKLM32, Result) or FindMixxxIn(HKCU, Result) then
    Exit;
  if FileExists(ExpandConstant('{commonpf64}\Mixxx\mixxx.exe')) then
    Result := ExpandConstant('{commonpf64}\Mixxx\mixxx.exe')
  else if FileExists(ExpandConstant('{localappdata}\Programs\Mixxx\mixxx.exe')) then
    Result := ExpandConstant('{localappdata}\Programs\Mixxx\mixxx.exe');
end;

procedure InitializeWizard;
begin
  MixxxPage := CreateInputFilePage(wpSelectDir,
    'Mixxx location',
    'Where is Mixxx installed?',
    'Mixxx Access starts Mixxx for you, but setup could not find Mixxx. ' +
    'Enter or browse to mixxx.exe.');
  MixxxPage.Add('Mixxx program (mixxx.exe):', 'Mixxx program|mixxx.exe|Programs|*.exe', '.exe');
  MixxxPage.Values[0] := DetectMixxx;
end;

{ The Mixxx page is only needed when Mixxx wasn't found automatically. }
function ShouldSkipPage(PageID: Integer): Boolean;
begin
  Result := (PageID = MixxxPage.ID) and FileExists(MixxxPage.Values[0]);
end;

function NextButtonClick(CurPageID: Integer): Boolean;
begin
  Result := True;
  if (CurPageID = MixxxPage.ID) and not FileExists(MixxxPage.Values[0]) then
    Result := MsgBox('mixxx.exe was not found at this location.' + #13#10#13#10 +
      'Mixxx Access needs Mixxx 2.5 (https://mixxx.org/download/). ' +
      'You can continue and set the location later in the settings file.' + #13#10#13#10 +
      'Continue anyway?', mbConfirmation, MB_YESNO) = IDYES;
end;

{ Value for the [Registry] entry: the Mixxx that setup found or the user chose. }
function MixxxPathValue(Param: String): String;
begin
  Result := MixxxPage.Values[0];
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  { Versions before 1.0 kept the Mixxx location in this file. }
  if CurStep = ssPostInstall then
    DeleteFile(ExpandConstant('{app}\setup.toml'));
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  SettingsDir, LogsDir: String;
begin
  if (CurUninstallStep <> usPostUninstall) or UninstallSilent then
    Exit;
  SettingsDir := ExpandConstant('{userappdata}\MixxxAccess');
  LogsDir := ExpandConstant('{localappdata}\MixxxAccess');
  if not DirExists(SettingsDir) and not DirExists(LogsDir) then
    Exit;
  if MsgBox('Also remove your Mixxx Access settings and logs?' + #13#10#13#10 +
    SettingsDir + #13#10 + LogsDir + #13#10#13#10 +
    'Choose No to keep them for a later reinstall. Mixxx and your music library are not affected.',
    mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
  begin
    DelTree(SettingsDir, True, True, True);
    DelTree(LogsDir, True, True, True);
  end;
end;
