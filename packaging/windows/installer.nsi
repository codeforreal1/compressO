Unicode true
!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"
!include "hooks.nsh"
!include "..\..\target\release\bundle\nsis\config.nsh"
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\CompressO"
!define APPKEY "Software\Code For Real\CompressO"
!define CLASSES "Software\Classes"
!define MUI_ICON "..\..\assets\app-icons\icon.ico"
!define MUI_UNICON "..\..\assets\app-icons\icon.ico"

Name "CompressO"
OutFile "..\..\target\release\bundle\nsis\CompressO_${VERSION}_x64-setup.exe"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\CompressO"
SetCompressor /SOLID lzma
SetCompressorDictSize 32
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\CompressO.exe"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Var RestartApp
Function .onInit
  SetRegView 64
  ReadRegStr $1 HKCU "${UNINSTALL}" "InstallLocation"
  ${If} $1 == ""
    ReadRegStr $1 HKCU "${APPKEY}" ""
  ${EndIf}
  ; Tauri stored a quoted path. NSIS strips the drive colon if quotes remain.
  StrCpy $2 $1 1
  StrCpy $3 $1 1 -1
  ${If} $2 == '"'
  ${AndIf} $3 == '"'
    StrCpy $1 $1 -1 1
  ${EndIf}
  ${GetRoot} "$1" $2
  ${If} $2 != ""
  ${AndIf} ${FileExists} "$1\CompressO.exe"
    StrCpy $INSTDIR $1
  ${EndIf}
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/P" $1
  ${IfNot} ${Errors}
    SetSilent silent
  ${EndIf}
  ClearErrors
  ${GetOptions} $0 "/R" $1
  ${IfNot} ${Errors}
    StrCpy $RestartApp 1
  ${EndIf}
FunctionEnd

!macro RegisterExtension EXT
  WriteRegStr HKCU "${CLASSES}\.${EXT}\OpenWithProgids" "CompressO.Media" ""
!macroend
!macro UnregisterExtension EXT
  DeleteRegValue HKCU "${CLASSES}\.${EXT}\OpenWithProgids" "CompressO.Media"
!macroend

Section "CompressO"
  ; Give a running updater time to exit. Never force-close a live session.
  StrCpy $0 100
  waitForExit:
  IfFileExists "$INSTDIR\CompressO.exe" 0 install
  ClearErrors
  FileOpen $1 "$INSTDIR\CompressO.exe" a
  ${If} ${Errors}
    IntOp $0 $0 - 1
    ${If} $0 == 0
      ; Let NSIS display its localized file error on interactive installs.
      IfSilent 0 install
      SetErrorLevel 1
      Abort
    ${EndIf}
    Sleep 200
    Goto waitForExit
  ${EndIf}
  FileClose $1
  install:
  SetOutPath "$INSTDIR"
  File "..\..\target\x86_64-pc-windows-msvc\release\CompressO.exe"
  File /oname=compresso-cli.exe "..\..\binaries\compresso-cli-x86_64-pc-windows-msvc.exe"
  File "..\..\THIRD_PARTY_NOTICES.md"
  File /r "..\..\LICENSES"
  File /r "..\..\tool-bundle"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  WriteRegStr HKCU "${APPKEY}" "" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "CompressO"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL}" "Publisher" "Code For Real"
  WriteRegStr HKCU "${UNINSTALL}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\CompressO.exe"
  WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegStr HKCU "${CLASSES}\CompressO.Media\shell\open\command" "" '"$INSTDIR\CompressO.exe" "%1"'
  !insertmacro RegisterExtensions
  CreateShortcut "$SMPROGRAMS\CompressO.lnk" "$INSTDIR\CompressO.exe"
  CreateShortcut "$DESKTOP\CompressO.lnk" "$INSTDIR\CompressO.exe"
  !insertmacro NSIS_HOOK_POSTINSTALL
  ${If} $RestartApp == 1
    Exec '"$INSTDIR\CompressO.exe"'
  ${EndIf}
SectionEnd

Section "Uninstall"
  SetRegView 64
  !insertmacro NSIS_HOOK_PREUNINSTALL
  !insertmacro UnregisterExtensions
  DeleteRegKey HKCU "${CLASSES}\CompressO.Media"
  DeleteRegKey HKCU "${UNINSTALL}"
  DeleteRegKey HKCU "${APPKEY}"
  Delete "$SMPROGRAMS\CompressO.lnk"
  Delete "$DESKTOP\CompressO.lnk"
  Delete "$INSTDIR\CompressO.exe"
  Delete "$INSTDIR\compresso-cli.exe"
  Delete "$INSTDIR\THIRD_PARTY_NOTICES.md"
  !insertmacro RemoveResources
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd
