; Inno Setup 6 Script für Screencraft (Windows x64 & ARM64, inkl. gebündeltem FFmpeg)
; Aufruf-Beispiele:
;   ISCC.exe /DMyArch=x64 /DMyExePath=..\target\x86_64-pc-windows-msvc\release\screencraft.exe /DMyFfmpegPath=..\vendor\ffmpeg.exe installer\screencraft.iss
;   ISCC.exe /DMyArch=arm64 /DMyExePath=..\target\aarch64-pc-windows-msvc\release\screencraft.exe /DMyFfmpegPath=..\vendor\ffmpeg.exe installer\screencraft.iss

#define MyAppName "Screencraft"
#define MyAppVersion "0.2.0"
#define MyAppPublisher "lukashold"
#define MyAppURL "https://github.com/lukashold/Screencraft"
#define MyAppExeName "screencraft.exe"
#ifndef MyArch
  #define MyArch "x64"
#endif
#ifndef MyExePath
  #define MyExePath "..\target\release\screencraft.exe"
#endif

[Setup]
AppId={{8F3B5F2A-7E8A-4D2B-9E31-5B9B8E1A0C7D}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}
AppUpdatesURL={#MyAppURL}
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
AllowNoIcons=yes
; Installation ohne Admin-Rechte -> kein unnötiger UAC-"Unbekannter Herausgeber"-Dialog!
PrivilegesRequired=lowest
#if MyArch == "arm64"
ArchitecturesAllowed=arm64
ArchitecturesInstallIn64BitMode=arm64
#else
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
#endif
OutputDir=..\dist
OutputBaseFilename=Screencraft-Setup-{#MyAppVersion}-{#MyArch}
SetupIconFile=..\assets\screencraft.ico
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
UninstallDisplayIcon={app}\{#MyAppExeName}
VersionInfoVersion=0.2.0.0
VersionInfoCompany={#MyAppPublisher}
VersionInfoDescription={#MyAppName} Installer
VersionInfoProductName={#MyAppName}
VersionInfoProductVersion={#MyAppVersion}
#ifdef MySignTool
SignTool={#MySignTool}
SignedUninstaller=yes
#endif

[Languages]
Name: "german"; MessagesFile: "compiler:Languages\German.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "french"; MessagesFile: "compiler:Languages\French.isl"
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#MyExePath}"; DestDir: "{app}"; DestName: "{#MyAppExeName}"; Flags: ignoreversion
#ifdef MyFfmpegPath
Source: "{#MyFfmpegPath}"; DestDir: "{app}"; DestName: "ffmpeg.exe"; Flags: ignoreversion
#endif
Source: "..\assets\screencraft.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\screencraft.ico"
Name: "{group}\{cm:UninstallProgram,{#MyAppName}}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\screencraft.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent
