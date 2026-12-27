; Added to Tauri's installer. It gives the installer one page with one button, and undoes what the app
; changed when it is uninstalled.

!include LogicLib.nsh
!include WinVer.nsh
!include "${TAURIDIR}\installer\decide.nsh"

; "fresh", "repair", "update" or "newer", see decide.nsh.
Var WtfsonosRun
Var WtfsonosInstalled
; 1 after the button of our page was pressed.
Var WtfsonosPressed
Var WtfsonosHadDesktopShortcut

; This page is the first one. Its button then skips the template's pages, as /P does. Those ask for
; folders, and on an update they offer first to run the old uninstaller, which would take the startup
; entry and the assistant connections with it.
!define MUI_CUSTOMFUNCTION_GUIINIT WtfsonosGuiInit
Page custom WtfsonosPage WtfsonosPageLeave

!macro WtfsonosStopUnlessSupported
  ${IfNot} ${AtLeastBuild} 22000
  ${OrIfNot} ${RunningX64}
    ${IfNot} ${Silent}
      MessageBox MB_OK|MB_ICONSTOP "${PRODUCTNAME} needs Windows 11 on a 64-bit PC.$\n$\nNothing was installed or changed."
    ${EndIf}
    SetErrorLevel 2
    Quit
  ${EndIf}
!macroend

; Not about the finish page: the template expands this hook where functions may be written and its
; variables are known.
!macro NSIS_HOOK_PREFINISHPAGE
  Function WtfsonosGuiInit
    ; The page is for people. /P comes from a program that has decided already.
    ${If} $PassiveMode = 1
      Return
    ${EndIf}
    !insertmacro WtfsonosStopUnlessSupported
    ReadRegStr $WtfsonosInstalled SHCTX "${UNINSTKEY}" "DisplayVersion"
    !insertmacro WtfsonosDecide "$WtfsonosInstalled" "${VERSION}" $WtfsonosRun
    ${If} $WtfsonosRun == "newer"
      MessageBox MB_OK|MB_ICONINFORMATION "A newer version of ${PRODUCTNAME} ($WtfsonosInstalled) is already installed.$\n$\nThis installer has version ${VERSION}. Nothing was changed."
      Quit
    ${EndIf}
  FunctionEnd

  Function WtfsonosPage
    ${If} $PassiveMode = 1
      Abort
    ${EndIf}
    ${If} $WtfsonosRun == "fresh"
      StrCpy $0 "Install ${PRODUCTNAME}"
      StrCpy $1 "Control your Sonos speakers from beside the Windows clock.$\n$\nIt is installed for you only. There is no account and nothing to set up. When it is ready, it opens by itself."
      StrCpy $2 "Install"
    ${ElseIf} $WtfsonosRun == "repair"
      StrCpy $0 "Repair ${PRODUCTNAME}"
      StrCpy $1 "Version ${VERSION} is already installed. This installs it again.$\n$\nYour settings, presets and connected assistants stay. If ${PRODUCTNAME} is open, it closes for a moment."
      StrCpy $2 "Repair"
    ${Else}
      StrCpy $0 "Update ${PRODUCTNAME}"
      StrCpy $1 "This replaces version $WtfsonosInstalled with version ${VERSION}.$\n$\nYour settings, presets and connected assistants stay. If ${PRODUCTNAME} is open, it closes for a moment."
      StrCpy $2 "Update"
    ${EndIf}
    !insertmacro MUI_HEADER_TEXT "$0" "Unofficial. Not affiliated with Sonos, Inc."
    nsDialogs::Create 1018
    Pop $3
    ${NSD_CreateLabel} 0 10u 100% 80u "$1"
    Pop $3
    ${NSD_CreateLabel} 0 120u 100% 10u "Free and open source, under the MIT license."
    Pop $3
    GetDlgItem $3 $HWNDPARENT 1
    SendMessage $3 ${WM_SETTEXT} 0 "STR:$2"
    GetDlgItem $3 $HWNDPARENT 3
    ShowWindow $3 ${SW_HIDE}
    nsDialogs::Show
  FunctionEnd

  Function WtfsonosPageLeave
    StrCpy $WtfsonosPressed 1
    StrCpy $PassiveMode 1
    ${If} $WtfsonosRun != "fresh"
      ; Install over the old version. Its uninstaller must not run.
      StrCpy $UpdateMode 1
    ${EndIf}
  FunctionEnd
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro WtfsonosStopUnlessSupported
  ${If} $WtfsonosPressed = 1
    ; From here on /UPDATE would only keep a lost Start menu entry from coming back.
    StrCpy $UpdateMode 0
    StrCpy $WtfsonosHadDesktopShortcut 0
    ${If} ${FileExists} "$DESKTOP\${PRODUCTNAME}.lnk"
      StrCpy $WtfsonosHadDesktopShortcut 1
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ${If} $WtfsonosPressed = 1
    ; The template puts one there when its pages are skipped. Nobody asked for it.
    ${If} $WtfsonosHadDesktopShortcut = 0
      Delete "$DESKTOP\${PRODUCTNAME}.lnk"
    ${EndIf}
    nsis_tauri_utils::RunAsUser "$INSTDIR\${MAINBINARYNAME}.exe" ""
  ${EndIf}
!macroend

; An update runs the old uninstaller with /UPDATE, if at all, and then nothing below may run: the
; user's choices stay.

; Leaves 0 on the stack when a firewall rule names the program. Reading needs no administrator.
!macro WtfsonosFindFirewallRules program
  nsExec::Exec '"$SYSDIR\cmd.exe" /d /c ""$SYSDIR\netsh.exe" advfirewall firewall show rule name=all verbose | "$SYSDIR\findstr.exe" /i /l /c:"${program}""'
!macroend

; Windows adds firewall rules for a program that listens on the network. Deleting them needs an
; administrator, so it is offered as one separate step. A silent uninstall leaves them; the README
; gives the command.
!macro WtfsonosRemoveFirewallRules
  ${IfNot} ${Silent}
  ${AndIf} $PassiveMode <> 1
    !insertmacro WtfsonosFindFirewallRules "$INSTDIR\${MAINBINARYNAME}.exe"
    Pop $0
    ${If} $0 == 0
      MessageBox MB_YESNO|MB_ICONQUESTION "Windows Firewall still has rules for ${PRODUCTNAME}.$\n$\nRemove them now? Windows will ask for an administrator." IDNO wtfsonos_keep_rules
      ExecShellWait "runas" "$SYSDIR\netsh.exe" 'advfirewall firewall delete rule name=all program="$INSTDIR\${MAINBINARYNAME}.exe"' SW_HIDE
      wtfsonos_keep_rules:
    ${EndIf}
  ${EndIf}
!macroend

; Removes a folder, waiting up to ten seconds for processes that are still ending.
!macro WtfsonosRemoveFolder folder
  StrCpy $1 0
  ${DoWhile} ${FileExists} "${folder}\*.*"
    RMDir /r "${folder}"
    ${If} $1 >= 20
      ${ExitDo}
    ${EndIf}
    IntOp $1 $1 + 1
    Sleep 500
  ${Loop}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    ; End the app and the MCP servers first: nothing may change Windows again after the clean-up.
    ; The template does this only after the hook.
    !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
    DetailPrint "Restoring what ${PRODUCTNAME} changed"
    nsExec::ExecToStack /TIMEOUT=120000 '"$INSTDIR\${MAINBINARYNAME}.exe" --uninstall-cleanup'
    Pop $0
    ; What is left, and how to put it right by hand. This is the last chance to say it: the data
    ; folder, which has the old names, may go next.
    Pop $1
    ${If} $0 != 0
      DetailPrint "Not everything could be restored. The uninstall continues."
      DetailPrint "$1"
      ${If} $1 == ""
        StrCpy $1 "Check your sound outputs in Windows Settings, System, Sound, and the settings of your AI assistants."
      ${EndIf}
      ${IfNot} ${Silent}
      ${AndIf} $PassiveMode <> 1
        MessageBox MB_OK|MB_ICONEXCLAMATION "${PRODUCTNAME} could not undo everything it had changed:$\n$\n$1$\n$\nThe uninstall continues."
      ${EndIf}
    ${EndIf}
    !insertmacro WtfsonosRemoveFirewallRules
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; The template deletes the data folders once. WebView2 can hold files for a moment longer.
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    !insertmacro WtfsonosRemoveFolder "$APPDATA\${BUNDLEID}"
    !insertmacro WtfsonosRemoveFolder "$LOCALAPPDATA\${BUNDLEID}"
  ${EndIf}
!macroend
