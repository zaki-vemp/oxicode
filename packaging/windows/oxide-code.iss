; Inno Setup script for the OxideCode Windows installer.
; Built by .github/workflows/release.yml:
;   iscc /DAppVersion=0.1.0 /DSourceDir=<repo> packaging\windows\oxide-code.iss

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef SourceDir
  #define SourceDir "..\.."
#endif

[Setup]
AppId={{6E3C2B9A-4F1D-4C7E-9A52-0D8E7B3F1A64}
AppName=OxideCode
AppVersion={#AppVersion}
AppVerName=OxideCode {#AppVersion}
AppPublisher=OxideCode contributors
AppPublisherURL=https://github.com/zaki-vemp/oxicode
AppSupportURL=https://github.com/zaki-vemp/oxicode/issues
DefaultDirName={autopf}\OxideCode
DefaultGroupName=OxideCode
DisableProgramGroupPage=yes
; Per-user install by default; the dialog offers an all-users install.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
LicenseFile={#SourceDir}\LICENSE
SetupIconFile={#SourceDir}\packaging\oxide-code.ico
UninstallDisplayIcon={app}\oxide-code.ico
OutputDir={#SourceDir}\dist
OutputBaseFilename=OxideCode-{#AppVersion}-windows-x64-setup
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ChangesEnvironment=yes

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "addtopath"; Description: "Add oxide-code to PATH (open folders from a terminal)"; GroupDescription: "Other:"; Flags: unchecked
Name: "contextmenu"; Description: "Add ""Open with OxideCode"" to folder right-click menus"; GroupDescription: "Other:"

[Files]
Source: "{#SourceDir}\target\release\oxide-code.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\packaging\oxide-code.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\README.md"; DestDir: "{app}"; Flags: ignoreversion isreadme
Source: "{#SourceDir}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\THIRD_PARTY_NOTICES.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\src\assets\codicon-LICENSE.txt"; DestDir: "{app}\licenses"; DestName: "codicons.txt"; Flags: ignoreversion
Source: "{#SourceDir}\src\assets\seti-LICENSE.txt"; DestDir: "{app}\licenses"; DestName: "seti.txt"; Flags: ignoreversion
Source: "{#SourceDir}\src\assets\vscode-themes\LICENSE.txt"; DestDir: "{app}\licenses"; DestName: "vscode-themes.txt"; Flags: ignoreversion
Source: "{#SourceDir}\vendor\egui_term\LICENSE"; DestDir: "{app}\licenses"; DestName: "egui-term.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\OxideCode"; Filename: "{app}\oxide-code.exe"; IconFilename: "{app}\oxide-code.ico"
Name: "{autodesktop}\OxideCode"; Filename: "{app}\oxide-code.exe"; IconFilename: "{app}\oxide-code.ico"; Tasks: desktopicon

[Registry]
; "Open with OxideCode" on folders and folder backgrounds (current user).
Root: HKCU; Subkey: "Software\Classes\Directory\shell\OxideCode"; ValueType: string; ValueName: ""; ValueData: "Open with OxideCode"; Tasks: contextmenu; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Directory\shell\OxideCode"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\oxide-code.ico"; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\Directory\shell\OxideCode\command"; ValueType: string; ValueName: ""; ValueData: """{app}\oxide-code.exe"" ""%1"""; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\Directory\Background\shell\OxideCode"; ValueType: string; ValueName: ""; ValueData: "Open with OxideCode"; Tasks: contextmenu; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Directory\Background\shell\OxideCode"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\oxide-code.ico"; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\Directory\Background\shell\OxideCode\command"; ValueType: string; ValueName: ""; ValueData: """{app}\oxide-code.exe"" ""%V"""; Tasks: contextmenu
; PATH entry for the current user.
Root: HKCU; Subkey: "Environment"; ValueType: expandsz; ValueName: "Path"; ValueData: "{olddata};{app}"; Tasks: addtopath; Check: NeedsAddPath(ExpandConstant('{app}'))

[Run]
Filename: "{app}\oxide-code.exe"; Description: "{cm:LaunchProgram,OxideCode}"; Flags: nowait postinstall skipifsilent

[Code]
function NeedsAddPath(Dir: string): Boolean;
var
  Current: string;
begin
  if not RegQueryStringValue(HKCU, 'Environment', 'Path', Current) then
  begin
    Result := True;
    exit;
  end;
  Result := Pos(';' + Uppercase(Dir) + ';', ';' + Uppercase(Current) + ';') = 0;
end;
