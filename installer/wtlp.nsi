; wtlp NSIS Installer Script (build with: makensis installer\wtlp.nsi)
; Installs wtlp.exe + wtlp-service.exe, registers/starts the Windows Service,
; adds install dir to system PATH, handles upgrades, and runs `wtlp revert` on uninstall.

!include "MUI2.nsh"

Name "wtlp Power Manager"
OutFile "..\target\release\wtlp-setup.exe"
InstallDir "$PROGRAMFILES64\wtlp"
RequestExecutionLevel admin
Unicode true

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Section "Install"
  SetOutPath "$INSTDIR"

  ; Clean upgrade: stop existing service if present.
  nsExec::ExecToLog 'sc.exe stop wtlp'
  Sleep 1000

  File "..\target\release\wtlp.exe"
  File "..\target\release\wtlp-service.exe"
  File "..\config.example.toml"

  ; Ensure ProgramData config directory exists without overwriting user config.
  CreateDirectory "$COMMONPROGRAMDATA\wtlp"
  CreateDirectory "$COMMONPROGRAMDATA\wtlp\snapshots"
  CreateDirectory "$COMMONPROGRAMDATA\wtlp\logs"
  IfFileExists "$COMMONPROGRAMDATA\wtlp\config.toml" skip_cfg
    CopyFiles "$INSTDIR\config.example.toml" "$COMMONPROGRAMDATA\wtlp\config.toml"
  skip_cfg:

  ; Add install dir to system PATH via PowerShell.
  nsExec::ExecToLog 'powershell -NoProfile -ExecutionPolicy Bypass -Command "$p = [Environment]::GetEnvironmentVariable(\"Path\", \"Machine\"); if ($p -notlike \"*$INSTDIR*\") { [Environment]::SetEnvironmentVariable(\"Path\", \"$p;$INSTDIR\", \"Machine\") }"'

  ; Register and start Windows service (if not already registered).
  nsExec::ExecToLog '"$INSTDIR\wtlp.exe" install --service-exe "$INSTDIR\wtlp-service.exe"'
  nsExec::ExecToLog 'sc.exe start wtlp'

  WriteUninstaller "$INSTDIR\Uninstall.exe"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\wtlp" "DisplayName" "wtlp Power Manager"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\wtlp" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\wtlp" "DisplayVersion" "0.1.0"
SectionEnd

Section "Uninstall"
  ; Always stop service and revert Windows power scheme to original snapshot.
  nsExec::ExecToLog '"$INSTDIR\wtlp.exe" uninstall'
  Sleep 500

  Delete "$INSTDIR\wtlp.exe"
  Delete "$INSTDIR\wtlp-service.exe"
  Delete "$INSTDIR\config.example.toml"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"

  DeleteRegKey HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\wtlp"
SectionEnd
