; Per-user installer for the launcher (Inno Setup 6). No admin rights, like the apps it installs.
;
; Build:  iscc /DAppVersion=0.3.0 /DAppNumVersion=0.3.0 /DSourceExe=..\target\release\app-suite-launcher.exe installer\launcher.iss
; Output: dist\app-suite-launcher-<version>-win-x64-setup.exe
;
; Program files go to %LOCALAPPDATA%\Programs\App Suite Launcher\. The launcher's own data
; (state.json, cache, installed apps) stays in %LOCALAPPDATA%\AppSuite\ — see crates/native/src/paths.rs —
; so reinstalling or updating never touches it. Uninstall asks before deleting that data.

#ifndef AppVersion
  #error Pass /DAppVersion=X.Y.Z
#endif
; Windows file versions are numbers only: 0.3.0-beta.1 → 0.3.0.
#ifndef AppNumVersion
  #define AppNumVersion AppVersion
#endif
#ifndef SourceExe
  #define SourceExe "..\target\release\app-suite-launcher.exe"
#endif

#define AppName "App Suite Launcher"
#define AppExe "app-suite-launcher.exe"

[Setup]
; Never change AppId: Windows uses it to recognise upgrades and the uninstall entry.
AppId={{6F3C2B8E-4A1D-4E5B-9C7A-2D8F1E0B6A34}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=SpyridonLaz
AppPublisherURL=https://github.com/SpyridonLaz/app-suite-launcher
VersionInfoVersion={#AppNumVersion}
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=
DefaultDirName={userpf}\{#AppName}
DisableDirPage=yes
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir=..\dist
OutputBaseFilename=app-suite-launcher-{#AppVersion}-win-x64-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
SetupIconFile=..\assets\icon\launcher.ico
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
; Close a running launcher before replacing its exe. Interactive installs offer to open it at the end;
; silent ones leave it closed (the launcher's own updates don't use the installer).
; The launcher keeps running in the tray: close it without asking. An app install it was running
; stops, and is redone from scratch the next time (installs are atomic).
CloseApplications=force
RestartApplications=yes

[Tasks]
Name: desktopicon; Description: "Create a &desktop shortcut"; GroupDescription: "Shortcuts:"; Flags: unchecked

[Files]
Source: "{#SourceExe}"; DestDir: "{app}"; DestName: "{#AppExe}"; Flags: ignoreversion
Source: "..\NOTICE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\crates\ui\assets\fonts\OFL-*.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{userdesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[UninstallDelete]
; Leftovers of the launcher's in-place self-update (crates/native/src/self_update.rs).
Type: files; Name: "{app}\{#AppExe}.old"
Type: files; Name: "{app}\{#AppExe}.new"

[Run]
Filename: "{app}\{#AppExe}"; Description: "Open {#AppName}"; Flags: nowait postinstall skipifsilent

[Code]
// Closing the launcher's window keeps it running in the tray, so it is usually still running when
// Uninstall starts: stop it, or its exe can't be removed and its data folder is still in use.
function InitializeUninstall(): Boolean;
var
  ResultCode: Integer;
begin
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM {#AppExe}', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  // Let Windows release the exe and the files it had open.
  Sleep(500);
  Result := True;
end;

// Uninstall: ask whether to also delete the launcher's data and every app it installed.
// Silent uninstall keeps the data (an update or scripted removal must never wipe apps).
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  DataDir: String;
begin
  if CurUninstallStep <> usPostUninstall then
    Exit;
  DataDir := ExpandConstant('{localappdata}\AppSuite');
  // Only offer it when the folder is the launcher's own (it holds state.json or apps\).
  if not (FileExists(DataDir + '\state.json') or DirExists(DataDir + '\apps')) then
    Exit;
  if UninstallSilent then
    Exit;
  if MsgBox('Also delete the apps installed by {#AppName}, and its list of installed apps?' + #13#10#13#10 +
            DataDir + #13#10#13#10 + 'Choose No to keep them for a later reinstall.',
            mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
    DelTree(DataDir, True, True, True);
end;
