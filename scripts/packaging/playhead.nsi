; Playhead Windows NSIS installer compatible with Electron 0.4's `electron-updater` handover.
; Reuses electron-builder's exact UUIDv5 APP_GUID for `com.playhead.app` so upgrading from 0.4.x
; cleanly replaces the existing installation without duplicate Add/Remove Programs entries.

Unicode true

!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"
!include "StrFunc.nsh"
${StrTok}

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
Var InstalledDir
Var StagedExe
Var LnkPath

; The AppUserModelID Electron 0.4 used (`app.setAppUserModelId`) and the app sets for its process
; (`APP_USER_MODEL_ID` in native/app/src/main.rs). On the shortcuts too, Windows groups the
; window with its Start menu entry and taskbar pin, and the media controls name the app.
!define APP_USER_MODEL_ID "com.playhead.app"

; Writes ${APP_USER_MODEL_ID} on the shortcut at $LnkPath through IShellLinkW, IPersistFile and
; IPropertyStore (NSIS has no command for it). Any step failing leaves the shortcut as it was.
Function SetShortcutAppId
  Push $0
  Push $1
  Push $2
  Push $3
  Push $4
  Push $5
  Push $6
  ; CLSID_ShellLink, CLSCTX_INPROC_SERVER, IID_IShellLinkW
  System::Call 'ole32::CoCreateInstance(g "{00021401-0000-0000-C000-000000000046}", p 0, i 1, g "{000214F9-0000-0000-C000-000000000046}", *p .r1) i .r0'
  ${If} $0 = 0
    ; IUnknown::QueryInterface(IID_IPersistFile)
    System::Call '$1->0(g "{0000010b-0000-0000-C000-000000000046}", *p .r2) i .r0'
    ${If} $0 = 0
      ; IPersistFile::Load(path, STGM_READWRITE)
      System::Call '$2->5(w "$LnkPath", i 2) i .r0'
      ${If} $0 = 0
        ; IUnknown::QueryInterface(IID_IPropertyStore)
        System::Call '$1->0(g "{886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99}", *p .r3) i .r0'
        ${If} $0 = 0
          ; PKEY_AppUserModel_ID, and a PROPVARIANT of type VT_LPWSTR pointing at the ID.
          System::Call '*(&g16 "{9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3}", i 5) p .r4'
          System::Call '*(&w64 "${APP_USER_MODEL_ID}") p .r5'
          System::Call '*(&i2 31, &i2 0, &i2 0, &i2 0, p r5, p 0, p 0) p .r6'
          ; IPropertyStore::SetValue, then Commit
          System::Call '$3->6(p r4, p r6) i .r0'
          ${If} $0 = 0
            System::Call '$3->7() i .r0'
          ${EndIf}
          ${If} $0 = 0
            ; IPersistFile::Save(NULL, TRUE): back to the file it was loaded from.
            System::Call '$2->6(p 0, i 1) i .r0'
          ${EndIf}
          System::Free $6
          System::Free $5
          System::Free $4
          System::Call '$3->2()'
        ${EndIf}
      ${EndIf}
      System::Call '$2->2()'
    ${EndIf}
    System::Call '$1->2()'
  ${EndIf}
  Pop $6
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

Function .onInit
  StrCpy $ForceRun "0"
  ${GetParameters} $0
  ${GetOptions} $0 "--force-run" $1
  IfErrors +2 0
    StrCpy $ForceRun "1"
  ; electron-builder records the directory in APP_REG_KEY. Native installers also
  ; write it under the uninstall key. Never trust a directory argument for updates.
  ReadRegStr $InstalledDir HKCU "${APP_REG_KEY}" "InstallLocation"
  ${If} $InstalledDir == ""
    ReadRegStr $InstalledDir HKCU "${UNINST_KEY}" "InstallLocation"
  ${EndIf}
  ${If} $InstalledDir != ""
    ${If} ${FileExists} "$InstalledDir\Playhead.exe"
    ${AndIf} ${FileExists} "$InstalledDir\Uninstall Playhead.exe"
      StrCpy $INSTDIR "$InstalledDir"
    ${Else}
      StrCpy $InstalledDir ""
    ${EndIf}
  ${EndIf}

  ; Electron passes --updated without /S. Skip the wizard in both updaters.
  ${GetOptions} $0 "--updated" $1
  ${IfNot} ${Errors}
    ${If} $InstalledDir == ""
      MessageBox MB_OK|MB_ICONSTOP "Playhead could not find a registered installation. Please run the full installer manually."
      SetErrorLevel 1
      Abort
    ${EndIf}
    SetSilent silent
  ${EndIf}
FunctionEnd

; Per-user file association macros: adds Playhead to Explorer "Open with" and Windows Default Apps
; without hijacking the user's existing default player.
!define AUDIO_PROGID "Playhead.Audio"
!define CAPABILITIES_KEY "Software\Playhead\Capabilities"

!macro RegisterAudioExt EXT
  WriteRegStr HKCU "Software\Classes\Applications\Playhead.exe\SupportedTypes" "${EXT}" ""
  WriteRegStr HKCU "Software\Classes\${EXT}\OpenWithProgids" "${AUDIO_PROGID}" ""
  WriteRegStr HKCU "${CAPABILITIES_KEY}\FileAssociations" "${EXT}" "${AUDIO_PROGID}"
!macroend

!macro UnregisterAudioExt EXT
  DeleteRegValue HKCU "Software\Classes\${EXT}\OpenWithProgids" "${AUDIO_PROGID}"
!macroend

Function RemoveElectronFiles
  ; Only called for a registered Playhead install with Electron's app archive.
  ; Leave unrelated files and any nonempty directories in place.
  Delete "$INSTDIR\resources\app.asar"
  Delete "$INSTDIR\resources\app-update.yml"
  Delete "$INSTDIR\resources\elevate.exe"
  Delete "$INSTDIR\resources\playhead-icon.png"
  Delete "$INSTDIR\resources\playhead.ico"
  Delete "$INSTDIR\resources\native\playhead.node"
  RMDir "$INSTDIR\resources\native"
  RMDir "$INSTDIR\resources"
  Delete "$INSTDIR\LICENSE.electron.txt"
  Delete "$INSTDIR\LICENSES.chromium.html"
  Delete "$INSTDIR\chrome_100_percent.pak"
  Delete "$INSTDIR\chrome_200_percent.pak"
  Delete "$INSTDIR\resources.pak"
  Delete "$INSTDIR\d3dcompiler_47.dll"
  Delete "$INSTDIR\dxcompiler.dll"
  Delete "$INSTDIR\dxil.dll"
  Delete "$INSTDIR\ffmpeg.dll"
  Delete "$INSTDIR\icudtl.dat"
  Delete "$INSTDIR\libEGL.dll"
  Delete "$INSTDIR\libGLESv2.dll"
  Delete "$INSTDIR\snapshot_blob.bin"
  Delete "$INSTDIR\v8_context_snapshot.bin"
  Delete "$INSTDIR\vk_swiftshader.dll"
  Delete "$INSTDIR\vk_swiftshader_icd.json"
  Delete "$INSTDIR\vulkan-1.dll"
  StrCpy $0 "af am ar bg bn ca cs da de el en-GB en-US es-419 es et fa fi fil fr gu he hi hr hu id it ja kn ko lt lv ml mr ms nb nl pl pt-BR pt-PT ro ru sk sl sr sv sw ta te th tr uk ur vi zh-CN zh-TW"
  StrCpy $1 0
  ${Do}
    ${StrTok} $2 $0 " " $1 "0"
    ${If} $2 == ""
      ${Break}
    ${EndIf}
    Delete "$INSTDIR\locales\$2.pak"
    IntOp $1 $1 + 1
  ${Loop}
  RMDir "$INSTDIR\locales"
FunctionEnd

Section "Install"
  ${If} $INSTDIR != $InstalledDir
    ${If} ${FileExists} "$INSTDIR\Playhead.exe"
    ${OrIf} ${FileExists} "$INSTDIR\Uninstall Playhead.exe"
      MessageBox MB_OK|MB_ICONSTOP "This folder already contains an unregistered copy of Playhead. Choose an empty folder."
      SetErrorLevel 1
      Abort
    ${EndIf}
  ${EndIf}

  ; Stage on the same volume. Windows refuses to replace an executable that is
  ; still running. Wait for a clean exit without killing unrelated processes.
  SetOutPath "$INSTDIR"
  ClearErrors
  GetTempFileName $StagedExe "$INSTDIR"
  IfErrors install_failed
  File "/oname=$StagedExe" "${BINARY_PATH}"
  IfErrors install_failed
  StrCpy $2 0
  ${Do}
    ; MOVEFILE_REPLACE_EXISTING
    System::Call 'kernel32::MoveFileExW(w "$StagedExe", w "$INSTDIR\Playhead.exe", i 1) i .r1'
    ${If} $1 != 0
      ${Break}
    ${EndIf}
    IntOp $2 $2 + 1
    ${If} $2 >= 50
      Goto install_failed
    ${EndIf}
    Sleep 200
  ${Loop}

  ${If} $INSTDIR == $InstalledDir
  ${AndIf} ${FileExists} "$INSTDIR\resources\app.asar"
    Call RemoveElectronFiles
  ${EndIf}
  File "/oname=playhead.ico" "${ICON_PATH}"
  WriteUninstaller "$INSTDIR\Uninstall Playhead.exe"

  ; Start Menu & Desktop shortcuts
  CreateShortcut "$SMPROGRAMS\Playhead.lnk" "$INSTDIR\Playhead.exe" "" "$INSTDIR\playhead.ico"
  CreateShortcut "$DESKTOP\Playhead.lnk" "$INSTDIR\Playhead.exe" "" "$INSTDIR\playhead.ico"
  StrCpy $LnkPath "$SMPROGRAMS\Playhead.lnk"
  Call SetShortcutAppId
  StrCpy $LnkPath "$DESKTOP\Playhead.lnk"
  Call SetShortcutAppId

  ; Register playhead:// deep link protocol (SoundCloud OAuth callback)
  WriteRegStr HKCU "Software\Classes\playhead" "" "URL:Playhead Protocol"
  WriteRegStr HKCU "Software\Classes\playhead" "URL Protocol" ""
  WriteRegStr HKCU "Software\Classes\playhead\DefaultIcon" "" "$INSTDIR\playhead.ico,0"
  WriteRegStr HKCU "Software\Classes\playhead\shell\open\command" "" '"$INSTDIR\Playhead.exe" "%1"'

  ; Register audio file associations (Default Apps + Explorer "Open with")
  WriteRegStr HKCU "Software\Classes\${AUDIO_PROGID}" "" "Playhead Audio File"
  WriteRegStr HKCU "Software\Classes\${AUDIO_PROGID}" "FriendlyTypeName" "Playhead Audio File"
  WriteRegStr HKCU "Software\Classes\${AUDIO_PROGID}\DefaultIcon" "" "$INSTDIR\playhead.ico,0"
  WriteRegStr HKCU "Software\Classes\${AUDIO_PROGID}\shell\open" "" "Play with Playhead"
  WriteRegStr HKCU "Software\Classes\${AUDIO_PROGID}\shell\open\command" "" '"$INSTDIR\Playhead.exe" "%1"'

  WriteRegStr HKCU "Software\Classes\Applications\Playhead.exe" "FriendlyAppName" "Playhead"
  WriteRegStr HKCU "Software\Classes\Applications\Playhead.exe\DefaultIcon" "" "$INSTDIR\playhead.ico,0"
  WriteRegStr HKCU "Software\Classes\Applications\Playhead.exe\shell\open\command" "" '"$INSTDIR\Playhead.exe" "%1"'

  WriteRegStr HKCU "${CAPABILITIES_KEY}" "ApplicationName" "Playhead"
  WriteRegStr HKCU "${CAPABILITIES_KEY}" "ApplicationDescription" "Local-first desktop music player with waveform playback"
  WriteRegStr HKCU "${CAPABILITIES_KEY}" "ApplicationIcon" "$INSTDIR\playhead.ico,0"
  WriteRegStr HKCU "${CAPABILITIES_KEY}\URLAssociations" "playhead" "playhead"
  WriteRegStr HKCU "Software\RegisteredApplications" "Playhead" "${CAPABILITIES_KEY}"

  !insertmacro RegisterAudioExt ".aac"
  !insertmacro RegisterAudioExt ".aif"
  !insertmacro RegisterAudioExt ".aiff"
  !insertmacro RegisterAudioExt ".dff"
  !insertmacro RegisterAudioExt ".dsf"
  !insertmacro RegisterAudioExt ".flac"
  !insertmacro RegisterAudioExt ".m4a"
  !insertmacro RegisterAudioExt ".mp3"
  !insertmacro RegisterAudioExt ".ogg"
  !insertmacro RegisterAudioExt ".opus"
  !insertmacro RegisterAudioExt ".wav"

  ; Notify Windows Explorer immediately (SHCNE_ASSOCCHANGED = 0x08000000)
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'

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
  Goto install_done
install_failed:
  Delete "$StagedExe"
  MessageBox MB_OK|MB_ICONSTOP "Playhead could not be installed. Close Playhead, check the folder is writable and try again."
  SetErrorLevel 1
  Abort
install_done:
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

  !insertmacro UnregisterAudioExt ".aac"
  !insertmacro UnregisterAudioExt ".aif"
  !insertmacro UnregisterAudioExt ".aiff"
  !insertmacro UnregisterAudioExt ".dff"
  !insertmacro UnregisterAudioExt ".dsf"
  !insertmacro UnregisterAudioExt ".flac"
  !insertmacro UnregisterAudioExt ".m4a"
  !insertmacro UnregisterAudioExt ".mp3"
  !insertmacro UnregisterAudioExt ".ogg"
  !insertmacro UnregisterAudioExt ".opus"
  !insertmacro UnregisterAudioExt ".wav"

  DeleteRegValue HKCU "Software\RegisteredApplications" "Playhead"
  DeleteRegKey HKCU "Software\Playhead"
  DeleteRegKey HKCU "Software\Classes\${AUDIO_PROGID}"
  DeleteRegKey HKCU "Software\Classes\Applications\Playhead.exe"
  DeleteRegKey HKCU "Software\Classes\playhead"
  DeleteRegKey HKCU "${UNINST_KEY}"
  DeleteRegKey HKCU "${APP_REG_KEY}"

  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd
