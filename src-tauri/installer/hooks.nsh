; Added to Tauri's installer. An update runs the old uninstaller with /UPDATE, and then nothing here
; may run: the user's choices stay.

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
    nsExec::ExecToLog /TIMEOUT=120000 '"$INSTDIR\${MAINBINARYNAME}.exe" --uninstall-cleanup'
    Pop $0
    ${If} $0 != 0
      DetailPrint "Not everything could be restored. The uninstall continues."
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
