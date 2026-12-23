#ifndef AppVersion
  #define AppVersion "0.3.1"
#endif
#define AppName "Vidu"
#define AppPublisher "Vidu Contributors"
#define AppURL "https://github.com/Zhivar84/vidu"
#define AppExeName "vidu-desktop.exe"

[Setup]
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
Name: "assoc"; Description: "Register Vidu for common video & audio files (Open With)"; GroupDescription: "File Associations:"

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
Root: HKA; Subkey: "Software\Classes\Applications\{#AppExeName}\shell\open\command"; ValueType: string; ValueData: """{app}\{#AppExeName}"" ""%1"""; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.mkv\OpenWithList\{#AppExeName}"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.mp4\OpenWithList\{#AppExeName}"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.webm\OpenWithList\{#AppExeName}"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.avi\OpenWithList\{#AppExeName}"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.mov\OpenWithList\{#AppExeName}"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.flac\OpenWithList\{#AppExeName}"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.mp3\OpenWithList\{#AppExeName}"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.opus\OpenWithList\{#AppExeName}"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.m4a\OpenWithList\{#AppExeName}"; Flags: uninsdeletekey; Tasks: assoc

[Run]
Filename: "{app}\{#AppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(AppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent
