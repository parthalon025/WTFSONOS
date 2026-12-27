; The pages of the installer and the uninstaller without an install, to look at them and to test them.
; It uses the same page code as the real one. In place of Tauri's template it has sections that do
; nothing; with PREVIEW_FILES they put files in the folder given with /D= and nowhere else.
; preview.mjs builds and starts it.
; Not every variable of the hooks is used here.
!pragma warning disable 6001
Unicode true
ManifestDPIAware true
ManifestDPIAwareness PerMonitorV2
!ifdef PREVIEW_FILES
  SetCompress off
!endif
RequestExecutionLevel user

!include MUI2.nsh
!include FileFunc.nsh
!include x64.nsh
!addplugindir "${PREVIEW_PLUGINS}"

!define PRODUCTNAME "WTFSONOS"
!define MAINBINARYNAME "wtfsonos"
!define BUNDLEID "wtfsonos-preview"
!define WTFSONOS_DATA "${PREVIEW_FOLDER}\data"

; Where the template includes the hooks: before its own variables.
!include "${TAURIDIR}\installer\hooks.nsh"

Var PassiveMode
Var UpdateMode
Var DeleteAppDataCheckboxState

Name "${PRODUCTNAME}"
OutFile "${PREVIEW_OUT}"
InstallDir "${PREVIEW_FOLDER}\program"
!define MUI_ICON "${TAURIDIR}\..\assets\icon\wtfs.ico"
!define MUI_UNICON "${TAURIDIR}\..\assets\icon\wtfs.ico"

!macro WriteErrorToConsole message
  FileOpen $0 "${PREVIEW_FOLDER}\console.txt" a
  FileSeek $0 0 END
  FileWrite $0 "${message}"
  FileClose $0
!macroend

; The real one ends the app. This one can refuse, as when the app cannot be closed.
!macro CheckIfAppIsRunning program name
  ${If} ${FileExists} "${PREVIEW_FOLDER}\in-use"
    Abort
  ${EndIf}
!macroend

!insertmacro MUI_PAGE_WELCOME
!insertmacro NSIS_HOOK_PREFINISHPAGE
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Function .onInit
  SetRegView 64
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/P" $PassiveMode
  ${IfNot} ${Errors}
    StrCpy $PassiveMode 1
  ${EndIf}
FunctionEnd

Function un.onInit
  SetRegView 64
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/P" $PassiveMode
  ${IfNot} ${Errors}
    StrCpy $PassiveMode 1
  ${EndIf}
FunctionEnd

Function .onInstSuccess
  FileOpen $0 "${PREVIEW_FOLDER}\succeeded.txt" a
  FileClose $0
FunctionEnd

; Long enough to look at.
!macro PreviewWork
  StrCpy $9 0
  ${Do}
    Sleep ${PREVIEW_PAUSE}
    IntOp $9 $9 + 1
  ${LoopUntil} $9 >= 10
!macroend

Section WebView2
  ${If} ${FileExists} "${PREVIEW_FOLDER}\no-internet"
    Abort
  ${EndIf}
SectionEnd

Section Install
  !ifdef PREVIEW_FILES
    SetOutPath $INSTDIR
    !insertmacro NSIS_HOOK_PREINSTALL
    !insertmacro CheckIfAppIsRunning "" ""
    File "${MAINBINARYSRCPATH}"
  !else
    !insertmacro PreviewWork
    SetAutoClose true
  !endif
  WriteUninstaller "${PREVIEW_FOLDER}\uninstall.exe"
SectionEnd

Section Uninstall
  !insertmacro PreviewWork
  !insertmacro CheckIfAppIsRunning "" ""
  FileOpen $0 "${PREVIEW_FOLDER}\removed.txt" a
  FileSeek $0 0 END
  FileWrite $0 "removed:$WtfsonosRemove"
  FileClose $0
  SetAutoClose true
SectionEnd
