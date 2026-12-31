#define UsbFile "USBip-0.9.8.1-x64.exe"
[Setup]
AppName=C1 Studio
AppVersion=1.0 HR8 USB Beta
InfoBeforeFile=SetupNotes.txt
Uninstallable=not ExtractOnly
CreateUninstallRegKey=not ExtractOnly
CloseApplications=no
VersionInfoVersion=1.0.0.0
AppId=Kadmeia.C1Studio
DefaultDirName={localappdata}\Programs\C1 Studio
PrivilegesRequired=lowest
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
OutputDir=..\..\dist
OutputBaseFilename=C1-Studio-USB-HR8-x64
SetupIconFile=..\Studio.ico
UninstallDisplayIcon={app}\C1Studio.exe
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
[Languages]
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"
[Files]
Source: "..\..\target\{#UsbFile}"; Flags: dontcopy nocompression
Source: "USBip-LICENSE.txt"; DestDir: "{app}"
Source: "..\..\target\usb\C1Studio.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\stage\Applications\C1 Studio.app\Contents\Resources\ThirdParty.txt"; DestDir: "{app}"
Source: "..\obs\target\release\c1_obs.dll"; DestDir: "{localappdata}\Programs\OBS-Studio-C1\plugins\c1-studio"; DestName: "c1-studio.dll"; Flags: ignoreversion; Check: NeedsPlugin
[Icons]
Name: "{userprograms}\C1 Studio"; Filename: "{app}\C1Studio.exe"; Check: not ExtractOnly
[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "C1 Studio"; ValueData: """{app}\C1Studio.exe"" --silent"; Flags: uninsdeletevalue; Check: not ExtractOnly
[Tasks]
Name: "mic"; Description: "Использовать C1 Studio как микрофон по умолчанию для Windows и звонков"
[Run]
Filename: "{app}\C1Studio.exe"; Parameters: "--set-microphone"; Tasks: mic; Flags: nowait skipifsilent; Check: not ExtractOnly
Filename: "{app}\C1Studio.exe"; Tasks: not mic; Flags: nowait skipifsilent; Check: not ExtractOnly
[Code]
var RebootNeeded: Boolean;
function ExtractOnly: Boolean;
begin
  Result := ExpandConstant('{param:C1EXTRACT|0}') = '1';
end;
function HasTransport: Boolean;
begin
  Result := FileExists(ExpandConstant('{pf64}\USBip\usbip.exe')) and
    RegKeyExists(HKLM64, 'SYSTEM\CurrentControlSet\Services\usbip2_ude') and
    RegKeyExists(HKLM64, 'SYSTEM\CurrentControlSet\Services\usbip2_filter');
end;
function NeedsPlugin: Boolean;
var PluginPath: String;
begin
  Result := (not ExtractOnly) and FileExists(ExpandConstant('{localappdata}\Programs\OBS-Studio-C1\bin\64bit\obs64.exe'));
  PluginPath := ExpandConstant('{localappdata}\Programs\OBS-Studio-C1\plugins\c1-studio\c1-studio.dll');
  if Result and FileExists(PluginPath) then
    Result := CompareText(GetSHA256OfFile(PluginPath), '{#GetSHA256OfFile(SourcePath + "\..\obs\target\release\c1_obs.dll")}') <> 0;
end;
function OpenForUpdate(Name: String; Access, Share, Security, Disposition, Flags, Template: LongWord): Integer;
  external 'CreateFileW@kernel32.dll stdcall';
function ReleaseFile(H: Integer): Boolean;
  external 'CloseHandle@kernel32.dll stdcall';
function PluginBusy: Boolean;
var Path: String; H: Integer;
begin
  Result := False;
  Path := ExpandConstant('{localappdata}\Programs\OBS-Studio-C1\plugins\c1-studio\c1-studio.dll');
  if not NeedsPlugin or not FileExists(Path) then exit;
  H := OpenForUpdate(Path, $40000000, 0, 0, 3, 0, 0);
  Result := H = -1;
  if not Result then ReleaseFile(H);
end;
function PrepareToInstall(var NeedsRestart: Boolean): String;
var Status: Integer;
begin
  Result := '';
  if ExtractOnly then exit;
  if CheckForMutexes('Local\C1Studio3') then begin
    Result := 'Завершите запись и закройте C1 Studio через меню в трее.';
    exit;
  end;
  if PluginBusy then begin
    Result := 'Не удаётся обновить плагин. Закройте OBS и проверьте доступ к папке плагинов.';
    exit;
  end;
  if HasTransport then exit;
  if MsgBox('Для микрофона C1 требуется USBip. При установке USB-устройства могут временно отключиться. Сохраните работу. Компьютер можно будет перезагрузить вручную. Продолжить?', mbConfirmation, MB_YESNO) <> IDYES then begin
    Result := 'Установка USBip отменена.';
    exit;
  end;
  ExtractTemporaryFile('{#UsbFile}');
  if CompareText(GetSHA256OfFile(ExpandConstant('{tmp}\{#UsbFile}')), '38cad6d4432b52d5bb9409d9ad03b72fdffc4ada4cd3a48fbeca1a2752a8518a') <> 0 then begin
    Result := 'Нарушена целостность пакета USBip.';
    exit;
  end;
  if not ShellExec('runas',ExpandConstant('{tmp}\{#UsbFile}'),'/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /NOCLOSEAPPLICATIONS /TYPE=compact /RESTARTEXITCODE=3010','',SW_SHOW,ewWaitUntilTerminated,Status) then begin
    Result := 'Требуется разрешение администратора для установки USBip.';
    exit;
  end;
  RebootNeeded := Status=3010;
  if ((Status<>0) and not RebootNeeded) or not HasTransport then
    Result := 'Не удалось установить USBip. Код ' + IntToStr(Status);
end;
procedure CurStepChanged(Step: TSetupStep);
begin
  if (Step=ssDone) and RebootNeeded then
    MsgBox('Для завершения установки USBip перезагрузите компьютер вручную.',mbInformation,MB_OK);
end;
