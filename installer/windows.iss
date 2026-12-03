; Build with Inno Setup 6.7.4. Pass /DPayloadDir=<unpacked DeskKite folder>.
#ifndef PayloadDir
  #error Specify the directory containing DeskKite.exe with /DPayloadDir
#endif
#define ProductVersion "1.5.4"
#define ReleaseDate "20261203"

[Setup]
AppId={{7C35EEC7-C449-41FC-9186-7C7134495A2D}
AppName=DeskKite
AppVersion={#ProductVersion}
AppPublisher=DeskKite
AppPublisherURL=https://github.com/syczk301/DeskKite
AppSupportURL=https://github.com/syczk301/DeskKite/issues
DefaultDirName={autopf}\DeskKite
DisableDirPage=no
DefaultGroupName=DeskKite
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog commandline
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayIcon={app}\DeskKite.exe
SetupIconFile=..\deskkite\flutter\windows\runner\resources\app_icon.ico
OutputBaseFilename=DeskKite-{#ProductVersion}-{#ReleaseDate}-windows-x64-setup
VersionInfoVersion={#ProductVersion}.0
VersionInfoDescription=DeskKite Setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=no
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "chinesesimplified"; MessagesFile: "ChineseSimplified.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#PayloadDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\DeskKite"; Filename: "{app}\DeskKite.exe"; WorkingDir: "{app}"
Name: "{autodesktop}\DeskKite"; Filename: "{app}\DeskKite.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\DeskKite.exe"; Description: "{cm:LaunchProgram,DeskKite}"; Flags: postinstall nowait skipifsilent unchecked runasoriginaluser
