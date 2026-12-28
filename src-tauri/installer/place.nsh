; Puts the program in its folder so that an interruption at any moment leaves the old version working,
; or no version at all. The new program is first written completely, under another name. Windows then
; puts it in place of the old one in one step, which happens completely or not at all.
;
; Its own file, so that place.test.mjs can interrupt it without the installer. Needs LogicLib.nsh,
; $INSTDIR, MAINBINARYNAME and MAINBINARYSRCPATH.

!define PLACE_FOLDER "$INSTDIR\wtfsonos-new"

; Sets the error flag when the program could not be written, and shows nothing. Right after another
; install, a virus scanner may still hold the folder that the other one deleted. A new one cannot take
; its place until it lets go, so this tries for five seconds.
!macro PlaceWrite
  StrCpy $1 0
  SetOverwrite try
  ${Do}
    RMDir /r "${PLACE_FOLDER}"
    ClearErrors
    CreateDirectory "${PLACE_FOLDER}"
    File "/oname=${PLACE_FOLDER}\${MAINBINARYNAME}.exe" "${MAINBINARYSRCPATH}"
    ${IfNot} ${Errors}
      ${ExitDo}
    ${EndIf}
    IntOp $1 $1 + 1
    ${If} $1 >= 20
      ; The checks above cleared the flag.
      SetErrors
      ${ExitDo}
    ${EndIf}
    Sleep 250
  ${Loop}
  ; The template copies the program again. It must skip what is there already: its copy is not one
  ; step. The two have the same date, which is what `ifdiff` compares.
  SetOverwrite ifdiff
!macroend

; Sets `result` to 1 when the new program is in place, and to 0 when nothing changed. A virus scanner
; may hold the new file for a moment, so it tries for five seconds.
!macro PlaceSwap result
  StrCpy $1 0
  ${Do}
    Push "$INSTDIR\${MAINBINARYNAME}.exe"
    Push "${PLACE_FOLDER}\${MAINBINARYNAME}.exe"
    ; On the stack, because a quote in a user name would end the text. MOVEFILE_REPLACE_EXISTING and
    ; MOVEFILE_WRITE_THROUGH.
    System::Call 'kernel32::MoveFileExW(w s, w s, i 9) i .r0'
    ${If} $0 <> 0
      StrCpy ${result} 1
      ${ExitDo}
    ${EndIf}
    StrCpy ${result} 0
    IntOp $1 $1 + 1
    ${If} $1 >= 20
      ${ExitDo}
    ${EndIf}
    Sleep 250
  ${Loop}
!macroend

!macro PlaceCleanUp
  RMDir /r "${PLACE_FOLDER}"
!macroend
