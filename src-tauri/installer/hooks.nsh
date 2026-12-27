; Added to Tauri's installer. It gives the installer one page with one button, keeps a failed install
; from doing harm, and undoes what the app changed when it is uninstalled.
;
; Our pages come before the template's and end the program themselves, so the template's never come.
; With /P, which a program passes that has decided already, such as the updater, only the page that
; shows the progress comes.

!include LogicLib.nsh
!include WinVer.nsh
!include WordFunc.nsh
!include "${TAURIDIR}\installer\decide.nsh"
!include "${TAURIDIR}\installer\place.nsh"
!include "${TAURIDIR}\installer\look.nsh"

; Windows 11. preview.nsi sets some of these.
!define /ifndef WTFSONOS_NEEDS_BUILD 22000
; For the program and WebView2's files.
!define /ifndef WTFSONOS_NEEDS_MB 200
; The settings, presets and history.
!define /ifndef WTFSONOS_DATA "$APPDATA\${BUNDLEID}"

; "fresh", "repair", "update" or "newer", see decide.nsh.
Var WtfsonosRun
; The version on this PC, or empty.
Var WtfsonosInstalled
; 1 after a button of our pages was pressed: a person is there to answer.
Var WtfsonosPressed
Var WtfsonosHadDesktopShortcut
; 1 when an earlier uninstall kept the settings.
Var WtfsonosKept
; What the installer is doing, for the message when it fails: "webview", "write", "close" or "finish".
Var WtfsonosStep
; "everything" or "program", chosen in the uninstaller.
Var WtfsonosRemove

!define MUI_CUSTOMFUNCTION_GUIINIT WtfsonosGuiInit
!define MUI_CUSTOMFUNCTION_UNGUIINIT un.WtfsonosGuiInit

Page custom WtfsonosPage WtfsonosPageLeave
PageEx instfiles
  PageCallbacks "" WtfsonosProgress WtfsonosProgressEnd
  Caption " "
PageExEnd
Page custom WtfsonosEnd PageLeave

UninstPage custom un.WtfsonosAsk un.WtfsonosAskLeave
PageEx un.instfiles
  PageCallbacks "" un.WtfsonosProgress un.WtfsonosProgressEnd
  Caption " "
PageExEnd
UninstPage custom un.WtfsonosEnd un.PageLeave

; Ends the installer on a PC where the app cannot run, before anything is changed.
!macro WtfsonosStopUnlessSupported
  StrCpy $R1 ""
  ${IfNot} ${AtLeastBuild} ${WTFSONOS_NEEDS_BUILD}
  ${OrIfNot} ${RunningX64}
    StrCpy $R1 "${PRODUCTNAME} needs Windows 11 on a 64-bit PC, and this PC does not have it."
  ${Else}
    StrCpy $1 ""
    Push $LOCALAPPDATA
    System::Call 'kernel32::GetDiskFreeSpaceExW(w s, *l .r1, p 0, p 0) i .r0'
    ${If} $0 <> 0
      System::Int64Op $1 / 1048576
      Pop $1
      System::Int64Op $1 < ${WTFSONOS_NEEDS_MB}
      Pop $0
      ${If} $0 = 1
        StrCpy $0 $LOCALAPPDATA 2
        StrCpy $R1 "There is not enough free space on drive $0. ${PRODUCTNAME} needs ${WTFSONOS_NEEDS_MB} MB, and $1 MB are free. Make some space, then run this installer again."
      ${EndIf}
    ${EndIf}
  ${EndIf}
  ${If} $R1 != ""
    ${If} ${Silent}
      !insertmacro WriteErrorToConsole "$R1$\n"
    ${Else}
      MessageBox MB_OK|MB_ICONSTOP "$R1$\n$\nNothing was installed or changed."
    ${EndIf}
    SetErrorLevel 2
    Quit
  ${EndIf}
!macroend

; Not about the finish page: the template expands this hook where functions may be written and its
; variables are known.
!macro NSIS_HOOK_PREFINISHPAGE
  !insertmacro PageFunctions ""
  !insertmacro PageFunctions "un."

  Function WtfsonosGuiInit
    !insertmacro WtfsonosStopUnlessSupported
    ReadRegStr $WtfsonosInstalled SHCTX "${UNINSTKEY}" "DisplayVersion"
    !insertmacro WtfsonosDecide "$WtfsonosInstalled" "${VERSION}" $WtfsonosRun
    ${If} $WtfsonosRun == "newer"
      MessageBox MB_OK|MB_ICONINFORMATION "A newer version of ${PRODUCTNAME} ($WtfsonosInstalled) is already installed.$\n$\nThis installer has version ${VERSION}. Nothing was changed."
      Quit
    ${EndIf}
    ${If} $WtfsonosRun == "fresh"
    ${AndIf} ${FileExists} "${WTFSONOS_DATA}\settings.json"
      StrCpy $WtfsonosKept 1
    ${EndIf}
    Call PageStart
  FunctionEnd

  Function WtfsonosPage
    ${If} $PassiveMode = 1
      Abort
    ${EndIf}
    ${If} $WtfsonosRun == "fresh"
      StrCpy $R1 "Install ${PRODUCTNAME}"
      StrCpy $R2 "Control your Sonos speakers from beside the Windows clock."
      StrCpy $R3 "It is installed for you only. There is no account and nothing to set up. When it is ready, it opens by itself."
      StrCpy $R4 "Install"
    ${ElseIf} $WtfsonosRun == "repair"
      StrCpy $R1 "Repair ${PRODUCTNAME}"
      StrCpy $R2 "Version ${VERSION} is already here. This installs it again."
      StrCpy $R3 "Your settings, presets and connected assistants stay. If ${PRODUCTNAME} is open, it closes for a moment."
      StrCpy $R4 "Repair"
    ${Else}
      StrCpy $R1 "Update ${PRODUCTNAME}"
      StrCpy $R2 "This replaces version $WtfsonosInstalled with version ${VERSION}."
      StrCpy $R3 "Your settings, presets and connected assistants stay. If ${PRODUCTNAME} is open, it closes for a moment."
      StrCpy $R4 "Update"
    ${EndIf}
    !insertmacro PageWindow "paper" "$R1"
    nsDialogs::Create 1018
    Pop $R0
    !insertmacro PageColor $R0 INK GROUND
    !insertmacro PageFocusFrame $R0
    !insertmacro PageText $R0 "$R1" "$R2"
    !insertmacro PageLine $R0 48
    !insertmacro PageStatic $R0 ${PAGE_MARGIN} ${BODY_TOP} ${PAGE_INNER} 72 "$R3" $PageWordsFont INK GROUND $0
    !insertmacro PageStatic $R0 ${PAGE_MARGIN} 284 ${PAGE_INNER} 40 "Unofficial. Not affiliated with Sonos, Inc.$\nFree and open source, under the MIT license." $PageSmallFont MUTED GROUND $0
    !insertmacro PageOneButton $R0 "$R4" "$R4 ${PRODUCTNAME}" PagePress $R5
    ${NSD_SetFocus} $R5
    ${NSD_CreateTimer} PageFollowFocus 40
    nsDialogs::Show
  FunctionEnd

  Function WtfsonosPageLeave
    Call PageLeave
    StrCpy $WtfsonosPressed 1
    ; The template then closes a running copy without a question.
    StrCpy $PassiveMode 1
  FunctionEnd

  Function WtfsonosProgress
    ${If} $WtfsonosRun == "fresh"
      StrCpy $R1 "Installing"
    ${ElseIf} $WtfsonosRun == "repair"
      StrCpy $R1 "Repairing"
    ${Else}
      StrCpy $R1 "Updating"
    ${EndIf}
    !insertmacro PageWindow "paper" "$R1 ${PRODUCTNAME}"
    !insertmacro PageProgress "$R1 ${PRODUCTNAME}" "This takes a moment." "$R1 ${PRODUCTNAME}. This takes a moment."
  FunctionEnd

  ; When the work is done or has failed.
  Function WtfsonosProgressEnd
    IfAbort +2
      Return
    ${If} $WtfsonosStep == "webview"
      StrCpy $R1 "${PRODUCTNAME} needs Microsoft WebView2, which is missing on this PC and could not be installed."
      StrCpy $R2 "Check that this PC is on the internet, then run this installer again."
    ${ElseIf} $WtfsonosStep == "write"
      StrCpy $R1 "The files could not be written to $INSTDIR."
      StrCpy $R2 "Check that the drive has free space and that no security program blocks this installer. Then run it again."
    ${Else}
      StrCpy $R1 "${PRODUCTNAME} is in use and could not be closed."
      StrCpy $R2 "Quit it from its icon beside the clock, and quit the AI assistants that use it. Then run this installer again."
    ${EndIf}
    ${If} $WtfsonosInstalled == ""
      StrCpy $R3 "Nothing was installed."
    ${Else}
      StrCpy $R3 "Version $WtfsonosInstalled is still installed and works as before."
    ${EndIf}
    MessageBox MB_OK|MB_ICONEXCLAMATION "$R1 $R3$\n$\n$R2"
    !insertmacro PageClose
  FunctionEnd

  Function WtfsonosEnd
    ${If} $WtfsonosPressed <> 1
      ; Starts the app again when /R asks for it. It would come only after the template's last page.
      Call .onInstSuccess
      Quit
    ${EndIf}
    ${If} $WtfsonosKept <> 1
      Quit
    ${EndIf}
    !insertmacro PageWindow "black" "${PRODUCTNAME} is installed again"
    nsDialogs::Create 1018
    Pop $R0
    !insertmacro PageColor $R0 INK GROUND
    !insertmacro PageFocusFrame $R0
    !insertmacro PageText $R0 "Back together" "Everything is just as you left it."
    !insertmacro PageLine $R0 ${PAGE_INNER}
    !insertmacro PageOneButton $R0 "Open" "Open ${PRODUCTNAME}" WtfsonosOpen $R5
    ${NSD_SetFocus} $R5
    ${NSD_CreateTimer} PageFollowFocus 40
    !insertmacro PageAnnounce $PageTitle "Back together. Everything is just as you left it."
    nsDialogs::Show
    ; The next page would be the template's.
    Quit
  FunctionEnd

  Function WtfsonosOpen
    Pop $0
    !insertmacro WtfsonosOpenApp
    Call PageNext
  FunctionEnd

  Function .onGUIEnd
    Call PageEnd
  FunctionEnd

  ; First of all sections, so before the template looks for WebView2.
  Section "-WtfsonosBefore"
    !insertmacro WtfsonosStopUnlessSupported
    ReadRegStr $WtfsonosInstalled SHCTX "${UNINSTKEY}" "DisplayVersion"
    StrCpy $WtfsonosStep "webview"
  SectionEnd

  ; Runs when a failed installer ends, a silent one too.
  Function .onInstFailed
    !insertmacro PlaceCleanUp
    ${If} $WtfsonosInstalled == ""
      ; Nothing was here before, and nothing half done stays.
      ${If} $WtfsonosStep == "finish"
        Delete "$INSTDIR\${MAINBINARYNAME}.exe"
      ${EndIf}
      SetOutPath $TEMP
      RMDir "$INSTDIR"
    ${EndIf}
  FunctionEnd

  Function un.WtfsonosGuiInit
    Call un.PageStart
  FunctionEnd

  Function un.WtfsonosAsk
    ${If} $PassiveMode = 1
    ${OrIf} $UpdateMode = 1
      Abort
    ${EndIf}
    !insertmacro PageWindow "black" "Uninstall ${PRODUCTNAME}"
    nsDialogs::Create 1018
    Pop $R0
    !insertmacro PageColor $R0 INK GROUND
    !insertmacro PageFocusFrame $R0
    !insertmacro PageText $R0 "We are breaking up" "The music was good. How should we end it?"
    !insertmacro PageLine $R0 48
    !insertmacro PageChoice $R0 ${BODY_TOP} 70 "Remove everything" "A clean break. Settings, presets and history go too." "Uninstall and remove everything. A clean break. Settings, presets and history go too." un.WtfsonosEverything $R4
    !insertmacro PageChoice $R0 264 70 "Keep my settings" "In case we get back together." "Uninstall and keep my settings. In case we get back together." un.WtfsonosProgram $R4
    !insertmacro PageChoice $R0 ${BUTTON_TOP} ${BUTTON_HEIGHT} "Stay together" "" "Stay together. Cancel the uninstall." un.WtfsonosStay $R5
    ; The one that changes nothing, for a person who presses Enter too soon.
    ${NSD_SetFocus} $R5
    ${NSD_CreateTimer} un.PageFollowFocus 40
    nsDialogs::Show
  FunctionEnd

  Function un.WtfsonosEverything
    Pop $0
    StrCpy $WtfsonosRemove "everything"
    Call un.PageNext
  FunctionEnd

  Function un.WtfsonosProgram
    Pop $0
    StrCpy $WtfsonosRemove "program"
    Call un.PageNext
  FunctionEnd

  Function un.WtfsonosStay
    Pop $0
    !insertmacro PageClose
  FunctionEnd

  Function un.WtfsonosAskLeave
    Call un.PageLeave
    StrCpy $WtfsonosPressed 1
    StrCpy $PassiveMode 1
  FunctionEnd

  Function un.WtfsonosProgress
    !insertmacro PageWindow "black" "Uninstall ${PRODUCTNAME}"
    !insertmacro PageProgress "Packing my things" "Removing ${PRODUCTNAME} from this PC." "Uninstalling. Packing my things. Removing ${PRODUCTNAME} from this PC."
  FunctionEnd

  Function un.WtfsonosProgressEnd
    IfAbort +2
      Return
    MessageBox MB_OK|MB_ICONEXCLAMATION "${PRODUCTNAME} is in use and could not be closed. It is still installed.$\n$\nQuit it from its icon beside the clock, and quit the AI assistants that use it. Then uninstall it again."
    !insertmacro PageClose
  FunctionEnd

  Function un.WtfsonosEnd
    ${If} $WtfsonosPressed <> 1
      Quit
    ${EndIf}
    !insertmacro PageWindow "black" "${PRODUCTNAME} is uninstalled"
    nsDialogs::Create 1018
    Pop $R0
    !insertmacro PageColor $R0 INK GROUND
    !insertmacro PageFocusFrame $R0
    !insertmacro PageText $R0 "It's over" "${PRODUCTNAME} is gone. Your speakers are all yours."
    !insertmacro PageLine $R0 ${PAGE_INNER}
    !insertmacro PageOneButton $R0 "Goodbye" "Goodbye. Close the uninstaller." un.PagePress $R5
    ${NSD_SetFocus} $R5
    ${NSD_CreateTimer} un.PageFollowFocus 40
    !insertmacro PageAnnounce $PageTitle "It's over. The uninstall is finished. ${PRODUCTNAME} is gone. Your speakers are all yours."
    nsDialogs::Show
    ; The next pages are the template's. Its progress page would uninstall a second time.
    Quit
  FunctionEnd

  Function un.onGUIEnd
    Call un.PageEnd
  FunctionEnd
!macroend

!macro WtfsonosOpenApp
  nsis_tauri_utils::RunAsUser "$INSTDIR\${MAINBINARYNAME}.exe" ""
!macroend

!macro NSIS_HOOK_PREINSTALL
  ; Everything slow or likely to fail comes first, while the old version still runs.
  StrCpy $WtfsonosStep "write"
  !insertmacro PlaceWrite
  ${If} ${Errors}
    Abort
  ${EndIf}
  StrCpy $WtfsonosStep "close"
  !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
  !insertmacro PlaceSwap $WtfsonosStep
  ${If} $WtfsonosStep <> 1
    ; An AI client may have started its server again at once.
    !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
    !insertmacro PlaceSwap $WtfsonosStep
  ${EndIf}
  ${If} $WtfsonosStep <> 1
    StrCpy $WtfsonosStep "close"
    Abort
  ${EndIf}
  !insertmacro PlaceCleanUp
  StrCpy $WtfsonosStep "finish"

  ${If} $WtfsonosPressed = 1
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
    ${If} $WtfsonosKept <> 1
      !insertmacro WtfsonosOpenApp
    ${EndIf}
  ${EndIf}
!macroend

; An update runs the old uninstaller with /UPDATE, if at all, and then nothing below may run: the
; user's choices stay.

; Sets `result` to 1 when a firewall rule names the program. Reads the registry, which needs no
; administrator: the output of netsh loses the accents of a user name.
!macro WtfsonosFindFirewallRules program result
  StrCpy ${result} 0
  StrCpy $1 0
  ${Do}
    EnumRegValue $2 HKLM "${WTFSONOS_FIREWALL_RULES}" $1
    ${If} $2 == ""
      ${ExitDo}
    ${EndIf}
    ReadRegStr $3 HKLM "${WTFSONOS_FIREWALL_RULES}" $2
    Push "${program}|"
    Push $3
    System::Call 'shlwapi::StrStrIW(w s, w s) p .r3'
    ${If} $3 P<> 0
      StrCpy ${result} 1
      ${ExitDo}
    ${EndIf}
    IntOp $1 $1 + 1
  ${Loop}
!macroend
!define WTFSONOS_FIREWALL_RULES "SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules"

; Windows adds firewall rules for a program that listens on the network. Deleting them needs an
; administrator, so it is offered as one separate step. A silent uninstall leaves them; the README
; gives the command.
!macro WtfsonosRemoveFirewallRules
  ${If} $WtfsonosPressed = 1
    !insertmacro WtfsonosFindFirewallRules "$INSTDIR\${MAINBINARYNAME}.exe" $0
    ${If} $0 = 1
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
  ${If} $WtfsonosPressed = 1
    SetAutoClose true
    StrCpy $DeleteAppDataCheckboxState 0
    ${If} $WtfsonosRemove == "everything"
      StrCpy $DeleteAppDataCheckboxState 1
    ${EndIf}
  ${EndIf}
  !insertmacro PlaceCleanUp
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
      ${If} $WtfsonosPressed = 1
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
    !insertmacro WtfsonosRemoveFolder "${WTFSONOS_DATA}"
    !insertmacro WtfsonosRemoveFolder "$LOCALAPPDATA\${BUNDLEID}"
  ${EndIf}
!macroend
