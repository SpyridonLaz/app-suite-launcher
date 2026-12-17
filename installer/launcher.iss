; Per-machine installer for the launcher (Inno Setup 6). Asks for administrator rights (UAC) and
; installs to Program Files, like normal software. The launcher's self-update downloads this setup and
; runs it (with /RELAUNCH=1 to start the new version afterwards).
;
; Build:  iscc /DAppVersion=0.3.0 /DAppNumVersion=0.3.0 /DSourceExe=..\target\release\app-suite-launcher.exe installer\launcher.iss
; Output: dist\app-suite-launcher-<version>-win-x64-setup.exe
;
; Program files go to %ProgramFiles%\App Suite Launcher\. A per-user install from 0.9.x or earlier
; is removed first (see [Code]). The launcher's own data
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

#define AppName "Forge Launcher"
; The install folder keeps the old product name: self_update.rs (installed_exe) looks for the exe there,
; and moving it would leave launchers already installed pointing at the old folder.
#define InstallFolder "App Suite Launcher"
#define AppExe "app-suite-launcher.exe"

[Setup]
; Never change AppId: Windows uses it to recognise upgrades and the uninstall entry.
AppId={{6F3C2B8E-4A1D-4E5B-9C7A-2D8F1E0B6A34}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=SpyridonLaz
AppPublisherURL=https://github.com/SpyridonLaz/forge-launcher
VersionInfoVersion={#AppNumVersion}
PrivilegesRequired=admin
DefaultDirName={autopf}\{#InstallFolder}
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
; a silent one started by the launcher's self-update (/RELAUNCH=1) opens the new version itself.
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
Name: "{commonprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{commondesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[InstallDelete]
; Shortcuts from before the rename to Forge Launcher (0.9.x and earlier were called App Suite Launcher).
Type: files; Name: "{commonprograms}\App Suite Launcher.lnk"
Type: files; Name: "{commondesktop}\App Suite Launcher.lnk"

[UninstallDelete]
; Leftovers of the older in-place self-update (crates/native/src/self_update.rs).
Type: files; Name: "{app}\{#AppExe}.old"
Type: files; Name: "{app}\{#AppExe}.new"
; A Start menu shortcut the launcher made for itself when it ran without this installer's
; (crates/native/src/shortcuts.rs). The user's own Start menu: the one who runs the uninstaller.
Type: files; Name: "{userprograms}\{#AppName}.lnk"

[Run]
Filename: "{app}\{#AppExe}"; Description: "Open {#AppName}"; Flags: nowait postinstall skipifsilent
; Self-update: the launcher runs this setup silently with /RELAUNCH=1 and expects the new version back.
; runasoriginaluser: start it as the signed-in user, not as the administrator that approved UAC.
Filename: "{app}\{#AppExe}"; Flags: nowait runasoriginaluser skipifnotsilent; Check: Relaunch

[Code]
function Relaunch(): Boolean;
begin
  Result := ExpandConstant('{param:RELAUNCH|0}') = '1';
end;

// 0.9.x and earlier installed per user (no admin). Remove that copy first so there is only one
// launcher: same AppId, so Windows would otherwise list two. The launcher's data is kept (silent
// uninstall never deletes it).
function InitializeSetup(): Boolean;
var
  Key, Cmd: String;
  ResultCode: Integer;
begin
  Result := True;
  Key := 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{6F3C2B8E-4A1D-4E5B-9C7A-2D8F1E0B6A34}_is1';
  if RegQueryStringValue(HKCU, Key, 'UninstallString', Cmd) then
  begin
    Cmd := RemoveQuotes(Cmd);
    // The registry value is writable by any program running as the user, so it is only trusted when
    // it points at an Inno uninstaller inside the user's own local app data, and it runs without admin.
    if (Pos(Lowercase(ExpandConstant('{localappdata}') + '\'), Lowercase(Cmd)) = 1) and
       (Pos('unins', Lowercase(ExtractFileName(Cmd))) = 1) and
       (Pos('..', Cmd) = 0) and FileExists(Cmd) then
      ExecAsOriginalUser(Cmd, '/VERYSILENT /NORESTART /SUPPRESSMSGBOXES', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  end;
end;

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
  if MsgBox('Also delete the apps this launcher unpacked, and its list of installed apps?' + #13#10 +
            '(Apps that came with their own installer stay; remove those in Windows'' installed apps.)' + #13#10#13#10 +
            DataDir + #13#10#13#10 + 'Choose No to keep them for a later reinstall.',
            mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
  begin
    DelTree(DataDir, True, True, True);
    // The Start menu shortcuts of the apps just deleted (crates/native/src/shortcuts.rs).
    DelTree(ExpandConstant('{userprograms}\Forge Apps'), True, True, True);
  end;
end;
