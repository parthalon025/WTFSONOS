; What running the installer means. Its own file, so that hooks.test.mjs can run it without the
; installer. Needs LogicLib.nsh and the plugin of Tauri's template.

; Sets `result` to "fresh", "repair", "update" or "newer": the version on this PC is newer.
!macro WtfsonosDecide installed offered result
  ${If} "${installed}" == ""
    StrCpy ${result} "fresh"
  ${Else}
    nsis_tauri_utils::SemverCompare "${offered}" "${installed}"
    Pop ${result}
    ${If} ${result} = 0
      StrCpy ${result} "repair"
    ${ElseIf} ${result} = -1
      StrCpy ${result} "newer"
    ${Else}
      StrCpy ${result} "update"
    ${EndIf}
  ${EndIf}
!macroend
