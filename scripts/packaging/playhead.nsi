; Playhead Windows NSIS installer compatible with Electron 0.4's `electron-updater` handover.
; Reuses electron-builder's exact UUIDv5 APP_GUID for `com.playhead.app` so upgrading from 0.4.x
; cleanly replaces the existing installation without duplicate Add/Remove Programs entries.

Unicode true

!include "MUI2.nsh"
!include "FileFunc.nsh"

!ifndef APP_VERSION
  !define APP_VERSION "1.0.0"
!endif
!ifndef BINARY_PATH
  !define BINARY_PATH "..\..\native\target\release\Playhead.exe"
!endif
!ifndef ICON_PATH
  !define ICON_PATH "..\..\resources\playhead.ico"
!endif
!ifndef OUT_FILE
  !define OUT_FILE "..\..\release\Playhead-win-x64.exe"
!endif

; Exact UUIDv5("com.playhead.app", 50e065bc-3134-11e6-9bab-38c9862bdaf3) from electron-builder.
!define APP_GUID "6443223e-e205-5362-809b-86c9d98c7f63"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_GUID}"
!define APP_REG_KEY "Software\${APP_GUID}"

Name "Playhead"
OutFile "${OUT_FILE}"
InstallDir "$LOCALAPPDATA\Programs\playhead"
InstallDirRegKey HKCU "${APP_REG_KEY}" "InstallLocation"
RequestExecutionLevel user
SetCompressor /SOLID lzma

!define MUI_ICON "${ICON_PATH}"
!define MUI_UNICON "${ICON_PATH}"
!define MUI_ABORTWARNING

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Var ForceRun

Function .onInit
  StrCpy $ForceRun "0"
  ${GetParameters} $0
  ${GetOptions} $0 "--force-run" $1
  IfErrors +2 0
    StrCpy $ForceRun "1"

  ; Reuse an existing 0.4.x install directory if recorded in the uninstall key.
  ReadRegStr $2 HKCU "${UNINST_KEY}" "InstallLocation"
  StrCmp $2 "" +2 0
    StrCpy $INSTDIR $2
FunctionEnd

Section "Install"
  SetOutPath "$INSTDIR"

  ; Stop any running Playhead instance before replacing files.
  nsExec::ExecToLog 'taskkill /F /IM Playhead.exe /T'
  Sleep 500

  ; Clean out Electron 0.4 leftovers so the directory holds only the native binary.
  RMDir /r "$INSTDIR\resources"
  RMDir /r "$INSTDIR\locales"
  Delete "$INSTDIR\*.dll"
  Delete "$INSTDIR\*.pak"
  Delete "$INSTDIR\*.dat"
  Delete "$INSTDIR\*.bin"
  Delete "$INSTDIR\*.json"
  Delete "$INSTDIR\LICENSE*"
  Delete "$INSTDIR\LICENSES.chromium.html"
  Delete "$INSTDIR\Playhead.exe"

  File "/oname=Playhead.exe" "${BINARY_PATH}"
  File "/oname=playhead.ico" "${ICON_PATH}"

  WriteUninstaller "$INSTDIR\Uninstall Playhead.exe"

  ; Start Menu & Desktop shortcuts
  CreateShortcut "$SMPROGRAMS\Playhead.lnk" "$INSTDIR\Playhead.exe" "" "$INSTDIR\playhead.ico"
  CreateShortcut "$DESKTOP\Playhead.lnk" "$INSTDIR\Playhead.exe" "" "$INSTDIR\playhead.ico"

  ; Register playhead:// deep link protocol (SoundCloud OAuth callback)
  WriteRegStr HKCU "Software\Classes\playhead" "" "URL:Playhead Protocol"
  WriteRegStr HKCU "Software\Classes\playhead" "URL Protocol" ""
  WriteRegStr HKCU "Software\Classes\playhead\DefaultIcon" "" "$INSTDIR\playhead.ico,0"
  WriteRegStr HKCU "Software\Classes\playhead\shell\open\command" "" '"$INSTDIR\Playhead.exe" "%1"'

  ; Write uninstall metadata under the exact same GUID electron-builder uses.
  WriteRegStr HKCU "${APP_REG_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "Playhead"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "Edin"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\playhead.ico"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\Uninstall Playhead.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall Playhead.exe" /S'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1

  ; Relaunch after silent updater handover (`--force-run`) or interactive install.
  StrCmp $ForceRun "1" do_launch
  IfSilent skip_launch do_launch
do_launch:
  Exec '"$INSTDIR\Playhead.exe"'
skip_launch:
SectionEnd

Section "Uninstall"
  nsExec::ExecToLog 'taskkill /F /IM Playhead.exe /T'
  Sleep 300

  Delete "$SMPROGRAMS\Playhead.lnk"
  Delete "$DESKTOP\Playhead.lnk"
  Delete "$INSTDIR\Playhead.exe"
  Delete "$INSTDIR\playhead.ico"
  Delete "$INSTDIR\Uninstall Playhead.exe"
  RMDir "$INSTDIR"

  DeleteRegKey HKCU "Software\Classes\playhead"
  DeleteRegKey HKCU "${UNINST_KEY}"
  DeleteRegKey HKCU "${APP_REG_KEY}"
SectionEnd
