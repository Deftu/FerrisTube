#define AppName "FerrisTube"
#define Program "ferristube.exe"

[Setup]
AppId={{8D72465A-74B7-46D6-93B8-B55E65F392D3}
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

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[InstallDelete]
; An update can come with another version of FFmpeg, whose files have other names.
Type: files; Name: "{app}\*.dll"

[Files]
Source: "{#Contents}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#Program}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#Program}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#Program}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent

[Registry]
; FerrisTube writes this itself, for its notifications.
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\Deftu.FerrisTube"; Flags: dontcreatekey uninsdeletekey

; A double click on an extension opens the window that asks before it's installed.
Root: HKCU; Subkey: "Software\Classes\.ferristube"; ValueType: string; ValueData: "FerrisTube.Extension"; Flags: uninsdeletevalue uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\FerrisTube.Extension"; ValueType: string; ValueData: "FerrisTube extension"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\FerrisTube.Extension\DefaultIcon"; ValueType: string; ValueData: "{app}\{#Program},0"
Root: HKCU; Subkey: "Software\Classes\FerrisTube.Extension\shell\open\command"; ValueType: string; ValueData: """{app}\{#Program}"" --link ""%1"""

[UninstallRun]
; Without this, Windows would go on giving links to a program that is gone.
Filename: "{app}\{#Program}"; Parameters: "--forget-links"; RunOnceId: "ForgetLinks"
