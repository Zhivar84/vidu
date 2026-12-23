#ifndef AppVersion
  #define AppVersion "0.3.3"
#endif
#define AppName "Vidu"
#define AppPublisher "Vidu Contributors"
#define AppURL "https://github.com/Zhivar84/vidu"
#define AppExeName "vidu-desktop.exe"

[Setup]
SetupIconFile=..\..\assets\icons\icon.ico
AppId={{8F61A9D4-75E2-4C5E-B683-2A699E4E0210}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher={#AppPublisher}
AppPublisherURL={#AppURL}
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
OutputDir=..\..\dist
OutputBaseFilename=Vidu-{#AppVersion}-Setup-x64
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
PrivilegesRequired=lowest
ChangesAssociations=yes
UninstallDisplayIcon={app}\{#AppExeName}

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "assoc"; Description: "Show Vidu in Open With and Windows Default Apps"; GroupDescription: "File Associations:"

[InstallDelete]
; Clean up legacy v0.2.x libmpv-2.dll on upgrade so native v0.3.0 never loads old binaries.
Type: files; Name: "{app}\libmpv-2.dll"
Type: files; Name: "{app}\vidu.portable"

[Files]
Source: "..\..\dist\vidu-native-stage\vidu-desktop.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\dist\vidu-native-stage\avutil-60.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\dist\vidu-native-stage\swresample-6.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\dist\vidu-native-stage\swscale-9.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\dist\vidu-native-stage\avcodec-62.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\dist\vidu-native-stage\avformat-62.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\dist\vidu-native-stage\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\dist\vidu-native-stage\THIRD_PARTY_NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExeName}"
Name: "{group}\{cm:UninstallProgram,{#AppName}}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExeName}"; Tasks: desktopicon

[Registry]
; Register per user. Windows owns the user's choice of default player.
Root: HKCU; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "Vidu"; ValueData: "Software\Vidu\Capabilities"; Flags: uninsdeletevalue; Tasks: assoc
Root: HKCU; Subkey: "Software\Vidu\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "Vidu"; Flags: uninsdeletekey; Tasks: assoc
Root: HKCU; Subkey: "Software\Vidu\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "Play video, music and playlists with Vidu"; Tasks: assoc
Root: HKCU; Subkey: "Software\Vidu\Capabilities"; ValueType: string; ValueName: "ApplicationIcon"; ValueData: """{app}\{#AppExeName}"",0"; Tasks: assoc
Root: HKCU; Subkey: "Software\Classes\Applications\{#AppExeName}"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "Vidu"; Flags: uninsdeletekey; Tasks: assoc
Root: HKCU; Subkey: "Software\Classes\Applications\{#AppExeName}\shell\open\command"; ValueType: string; ValueData: """{app}\{#AppExeName}"" ""%1"""; Tasks: assoc
Root: HKCU; Subkey: "Software\Classes\Vidu.Media"; ValueType: string; ValueData: "Vidu Media"; Flags: uninsdeletekey; Tasks: assoc
Root: HKCU; Subkey: "Software\Classes\Vidu.Media\DefaultIcon"; ValueType: string; ValueData: """{app}\{#AppExeName}"",0"; Tasks: assoc
Root: HKCU; Subkey: "Software\Classes\Vidu.Media\shell\open\command"; ValueType: string; ValueData: """{app}\{#AppExeName}"" ""%1"""; Tasks: assoc
#include "associations.iss"

[Run]
Filename: "ms-settings:defaultapps?registeredAppUser=Vidu"; Description: "Choose which files open with Vidu in Windows Default Apps"; Flags: shellexec nowait postinstall unchecked skipifsilent; Tasks: assoc
Filename: "{app}\{#AppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(AppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent

Filename: "{app}\{#AppExeName}"; Flags: nowait; Check: RestartVidu

[Code]
function RestartVidu: Boolean;
begin
  Result := WizardSilent and (ExpandConstant('{param:VIDURELAUNCH|0}') = '1');
end;

// Registration can be enabled in the player after Setup was run without assoc.
procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Command: String;
begin
  if Step = usUninstall then
  begin
    if RegQueryStringValue(HKCU, 'Software\Classes\Vidu.Media\shell\open\command', '', Command) and
       (CompareText(Command, ExpandConstant('"{app}\{#AppExeName}" "%1"')) = 0) then
    begin
      RegDeleteValue(HKCU, 'Software\RegisteredApplications', 'Vidu');
      RegDeleteKeyIncludingSubkeys(HKCU, 'Software\Vidu\Capabilities');
      RegDeleteKeyIncludingSubkeys(HKCU, 'Software\Classes\Vidu.Media');
    end;
  end;
end;
