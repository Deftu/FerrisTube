#define AppName "FerrisTube"
#define Program "ferristube.exe"
#define AppKey "{8D72465A-74B7-46D6-93B8-B55E65F392D3}"

[Setup]
AppId={{#AppKey}
; Two at once would mix the files of two versions.
SetupMutex=FerrisTubeSetup
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
VersionInfoVersion={#AppVersion}
AppPublisher=Deftu
AppPublisherURL=https://github.com/Deftu/FerrisTube
LicenseFile={#Contents}\LICENSE
SetupIconFile={#Icon}
UninstallDisplayIcon={app}\{#Program}
; For one user, which needs no administrator. FerrisTube can only change the icon of a user's own shortcuts.
PrivilegesRequired=lowest
DefaultDirName={autopf}\{#AppName}
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
CloseApplications=yes
; Without it, Windows shows the new kind of file only after the next sign-in.
ChangesAssociations=yes
WizardStyle=modern
Compression=lzma2/max
LZMAUseSeparateProcess=yes
SolidCompression=yes
; Always the one of Windows, also after an update that was installed in another one. Nobody gets asked.
ShowLanguageDialog=no
UsePreviousLanguage=no

; All that Inno Setup brings. It can do this since 6.7.
#expr EmitLanguagesSection

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
; The program comes last. Inno Setup doesn't bring replaced files back, so as long as anything can still fail, the old
; version is the one that starts. It sees that nothing has come of the update, and says so.
Source: "{#Contents}\*"; Excludes: "\{#Program}"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs
Source: "{#Marker}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Contents}\{#Program}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#Program}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#Program}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#Program}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent
Filename: "{app}\{#Program}"; Parameters: "{param:START|}"; Flags: nowait; Check: IsUpdate

[Registry]
; FerrisTube writes this itself, for its notifications.
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\Deftu.FerrisTube"; Flags: dontcreatekey uninsdeletekey

; A double click on an extension opens the window that asks before it's installed.
Root: HKCU; Subkey: "Software\Classes\.ferristube"; ValueType: string; ValueData: "FerrisTube.Extension"; Flags: uninsdeletevalue uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\FerrisTube.Extension"; ValueType: string; ValueData: "FerrisTube extension"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\FerrisTube.Extension\DefaultIcon"; ValueType: string; ValueData: "{app}\{#Program},0"
Root: HKCU; Subkey: "Software\Classes\FerrisTube.Extension\shell\open\command"; ValueType: string; ValueData: """{app}\{#Program}"" --link ""%1"""

[UninstallDelete]
; What an update leaves that was stopped in the middle, as by a power cut.
Type: files; Name: "{app}\is-*.tmp"
Type: files; Name: "{app}\licenses\is-*.tmp"
Type: dirifempty; Name: "{app}\licenses"
Type: dirifempty; Name: "{app}"

[UninstallRun]
; Without this, Windows would go on giving links to a program that is gone.
Filename: "{app}\{#Program}"; Parameters: "--forget-links"; RunOnceId: "ForgetLinks"

[Code]
{ FerrisTube starts this with /NOTE and /START when it updates itself: the file that says so, and the argument for the next
  start. }
var
  IsDone: Boolean;

function IsUpdate(): Boolean;
begin
  Result := CompareText(ExtractFileName(ExpandConstant('{param:NOTE|}')), 'being-put-in.json') = 0;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssDone then
    IsDone := True;
end;

procedure DeinitializeSetup();
var
  Folder: String;
  Answer: Integer;
begin
  if IsUpdate and not IsDone then
  begin
    { As long as it's there, FerrisTube doesn't open. }
    DeleteFile(ExpandConstant('{param:NOTE|}'));
    { The constant for the folder isn't known yet if the setup ends early. }
    if RegQueryStringValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{#AppKey}_is1', 'InstallLocation',
      Folder) then
      Exec(AddBackslash(Folder) + '{#Program}', ExpandConstant('{param:START|}'), '', SW_SHOWNORMAL, ewNoWait, Answer);
  end;
end;

{ Windows' Restart Manager, which Inno Setup only uses right before it copies. }
function RmStartSession(var Session: Cardinal; Flags: Cardinal; Key: String): Cardinal;
  external 'RmStartSession@rstrtmgr.dll stdcall delayload';
function RmRegisterResources(Session, FileCount: Cardinal; Files: TArrayOfString; ProgramCount, Programs, ServiceCount,
  Services: Cardinal): Cardinal;
  external 'RmRegisterResources@rstrtmgr.dll stdcall delayload';
function RmShutdown(Session, Flags, Callback: Cardinal): Cardinal;
  external 'RmShutdown@rstrtmgr.dll stdcall delayload';
function RmEndSession(Session: Cardinal): Cardinal;
  external 'RmEndSession@rstrtmgr.dll stdcall delayload';
function GetTickCount(): Cardinal;
  external 'GetTickCount@kernel32.dll stdcall setuponly';

const
  ASK = 0;
  FORCE = 1;
  LOOK_INTERVAL = 300;

var
  LastLook: Cardinal;

procedure CloseProgram(Folder: String; How: Cardinal);
var
  Session: Cardinal;
  Key: String;
  Files: TArrayOfString;
begin
  Key := StringOfChar(' ', 33);
  if RmStartSession(Session, 0, Key) <> 0 then
    Exit;
  SetArrayLength(Files, 1);
  Files[0] := AddBackslash(Folder) + '{#Program}';
  if RmRegisterResources(Session, 1, Files, 0, 0, 0, 0) = 0 then
    RmShutdown(Session, How, 0);
  RmEndSession(Session);
end;

{ Somebody can open FerrisTube while it's being updated. It sees that and ends at once, but on a slow computer Windows takes
  seconds to start it, and nobody can replace its files until then. It hasn't shown anything yet, so nothing gets lost. }
procedure CurInstallProgressChanged(CurProgress, MaxProgress: Integer);
begin
  if IsUpdate and (GetTickCount() - LastLook >= LOOK_INTERVAL) then
  begin
    CloseProgram(ExpandConstant('{app}'), FORCE);
    LastLook := GetTickCount();
  end;
end;

{ Asks an open FerrisTube to quit, as before the computer is shut down, so it saves everything. Otherwise its files would
  stay. }
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
    CloseProgram(ExpandConstant('{app}'), ASK);
end;
