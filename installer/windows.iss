; Build with Inno Setup 6.7.4. Pass /DPayloadDir=<unpacked DeskKite folder>.
#ifndef PayloadDir
  #error Specify the directory containing DeskKite.exe with /DPayloadDir
#endif
#if !FileExists(PayloadDir + "\WindowInjection.dll") || !FileExists(PayloadDir + "\WindowInjection.LICENSE.txt")
  #error Missing Windows privacy component or license. Run the DeskKite x64 build before packaging.
#endif
#define ProductVersion "1.5.6"
#define ReleaseDate "20261208"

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
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "chinesesimplified"; MessagesFile: "ChineseSimplified.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#PayloadDir}\*"; DestDir: "{app}"; Flags: ignoreversion overwritereadonly recursesubdirs createallsubdirs

[Icons]
Name: "{group}\DeskKite"; Filename: "{app}\DeskKite.exe"; WorkingDir: "{app}"
Name: "{autodesktop}\DeskKite"; Filename: "{app}\DeskKite.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\DeskKite.exe"; Description: "{cm:LaunchProgram,DeskKite}"; Flags: postinstall nowait skipifsilent unchecked runasoriginaluser

[Code]
var
  RestartDeskKite: Boolean;

function RunServiceCommand(Action: String): Boolean;
var
  Code: Integer;
begin
  Result := Exec(ExpandConstant('{sys}\net.exe'), Action + ' DeskKite',
                 '', SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ImagePath: String;
  Locator, Services, Service: Variant;
begin
  Result := '';
  if RestartDeskKite then Exit;
  if not RegQueryStringValue(HKLM, 'SYSTEM\CurrentControlSet\Services\DeskKite',
                             'ImagePath', ImagePath) then Exit;
  if CompareText(ImagePath, '"' + ExpandConstant('{app}\DeskKite.exe') + '" --service') <> 0 then Exit;
  if not IsAdminInstallMode then begin
    Result := 'DeskKite 服务已安装。请重新运行安装程序并选择为所有用户安装。';
    Exit;
  end;
  try
    Locator := CreateOleObject('WbemScripting.SWbemLocator');
    Services := Locator.ConnectServer('.', 'root\cimv2');
    Service := Services.Get('Win32_Service.Name="DeskKite"');
    if Service.State = 'Stopped' then Exit;
    if (Service.State = 'Running') and RunServiceCommand('stop') then begin
      RestartDeskKite := True;
      Exit;
    end;
  except
    Log(GetExceptionMessage);
  end;
  Result := '无法停止 DeskKite 服务，请结束远控并在本机停止服务后重试。';
end;

procedure RestoreDeskKite;
begin
  if RestartDeskKite then begin
    RestartDeskKite := False;
    if not RunServiceCommand('start') then
      MsgBox('请在 Windows 服务中检查并启动 DeskKite。', mbError, MB_OK);
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then RestoreDeskKite;
end;

procedure DeinitializeSetup;
begin
  RestoreDeskKite;
end;
