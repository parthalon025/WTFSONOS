; How the pages of the installer and the uninstaller look: one title, a few words, one thin line that
; shows progress, and buttons. The installer is paper, like the app. The goodbye is black.
;
; Everything is a normal Windows control, so the keyboard and screen readers work. Sizes are in
; pixels at 100 %, and grow with the display's scale and with the text size chosen in Windows.
;
; Not named pages.nsh: NSIS has a file of that name, and would find this one first.

!include nsDialogs.nsh
!include WinMessages.nsh

; The only colours, as RRGGBB. The same values as in ui/src/styles/tokens.css.
!define PAPER_GROUND  "FAFAFA"
!define PAPER_INK     "0A0A0A"
!define PAPER_MUTED   "595959"
!define PAPER_LINE    "E3E3E1"
!define PAPER_ACCENT  "E8721A"
!define BLACK_GROUND  "0A0A0A"
!define BLACK_INK     "FAFAFA"
!define BLACK_MUTED   "B4B4B4"
!define BLACK_LINE    "6B6B6B"
!define BLACK_ACCENT  "F08A3C"

!define PAGE_WIDTH   560
!define PAGE_HEIGHT  424
!define PAGE_MARGIN  40
!define PAGE_INNER   480
!define TITLE_TOP    36
!define WORDS_TOP    100
!define LINE_TOP     156
!define LINE_HEIGHT  3
!define BODY_TOP     184
!define BUTTON_TOP   344
!define BUTTON_HEIGHT 48

Var PageGround       ; "paper" or "black"
Var PageContrast     ; 1 when Windows uses a high-contrast theme: then all colours are the person's.
Var PageScale        ; Pixels for 96 pixels at 100 %.
Var PageTitleFont
Var PageStrongFont
Var PageWordsFont
Var PageSmallFont
Var PageTitle
Var PageWords
Var PageFrameTop     ; The four sides of the frame around the button that has the focus.
Var PageFrameBottom
Var PageFrameLeft
Var PageFrameRight
Var PagePressed      ; 1 when a button of the page was pressed.
Var PageFocus        ; The control that the frame is around.

!macro PagePx value result
  IntOp ${result} ${value} * $PageScale
  IntOp ${result} ${result} / 96
!macroend

; Colours a control. `text` and `ground` are GROUND, INK, MUTED, LINE or ACCENT.
!macro PageColor control text ground
  ${If} $PageContrast = 1
    SetCtlColors ${control} SYSCLR:${PAGE_SYSTEM_${text}} SYSCLR:${PAGE_SYSTEM_${ground}}
  ${ElseIf} $PageGround == "black"
    SetCtlColors ${control} ${BLACK_${text}} ${BLACK_${ground}}
  ${Else}
    SetCtlColors ${control} ${PAPER_${text}} ${PAPER_${ground}}
  ${EndIf}
!macroend
; COLOR_WINDOW, COLOR_WINDOWTEXT and COLOR_HIGHLIGHT.
!define PAGE_SYSTEM_GROUND 5
!define PAGE_SYSTEM_INK    8
!define PAGE_SYSTEM_MUTED  8
!define PAGE_SYSTEM_LINE   8
!define PAGE_SYSTEM_ACCENT 13

; One of the colours above as a number, for the calls of Windows that take BBGGRR.
!macro PageColorNumber color result
  Push $8
  Push $9
  IntOp $8 0x${color} & 0xFF
  IntOp $8 $8 << 16
  IntOp $9 0x${color} & 0xFF00
  IntOp $8 $8 | $9
  IntOp $9 0x${color} >> 16
  IntOp $8 $8 | $9
  Pop $9
  Exch $8
  Pop ${result}
!macroend

; Adds a text or a filled rectangle to `parent`, which nsDialogs need not know.
!macro PageStatic parent x y width height text font ink ground result
  !insertmacro PagePx ${x} $4
  !insertmacro PagePx ${y} $5
  !insertmacro PagePx ${width} $6
  !insertmacro PagePx ${height} $7
  ; WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | SS_NOPREFIX
  Push "${text}"
  System::Call 'user32::CreateWindowExW(i 0, w "STATIC", w s, i 0x54000080, i r4, i r5, i r6, i r7, p ${parent}, p 0, p 0, p 0) p .s'
  Pop ${result}
  SendMessage ${result} ${WM_SETFONT} ${font} 1
  !insertmacro PageColor ${result} ${ink} ${ground}
!macroend

; What screen readers say for a control, where that differs from the text on it.
; IAccPropServices::SetHwndPropStr with PROPID_ACC_NAME, which it takes by value.
!macro PageSpokenName control name
  System::Call 'ole32::CoCreateInstance(g "{b5f8350b-0548-48b1-a6ee-88bd00b4a5e7}", p 0, i 1, g "{6e26e776-04f0-495d-80e4-3330352e3169}", *p .r0) i .r1'
  ${If} $1 = 0
    Push "${name}"
    System::Call '$0->7(p ${control}, i -4, i 0, i 0x608D3DF8, i 0x4AA78128, i 0x5EF528A4, i 0x91722649, w s) i .r1'
    System::Call '$0->2()'
  ${EndIf}
!macroend

; Makes screen readers say `name` now. For a page that has nothing to put the focus on.
; IAccPropServices::SetHwndProp with LiveSetting = assertive, then EVENT_OBJECT_LIVEREGIONCHANGED.
!macro PageAnnounce control name
  !insertmacro PageSpokenName ${control} "${name}"
  System::Call 'ole32::CoCreateInstance(g "{b5f8350b-0548-48b1-a6ee-88bd00b4a5e7}", p 0, i 1, g "{6e26e776-04f0-495d-80e4-3330352e3169}", *p .r0) i .r1'
  ${If} $1 = 0
    System::Call '$0->6(p ${control}, i -4, i 0, i 0xC12BCD8E, i 0x49502A8E, i 0x2536E78A, i 0xEB581D11, i 3, i 0, i 2, i 0) i .r1'
    System::Call '$0->2()'
  ${EndIf}
  System::Call 'user32::NotifyWinEvent(i 0x8019, p ${control}, i -4, i 0)'
!macroend

; The window itself: no header, no wizard buttons, one colour. `caption` is what the taskbar and
; screen readers call it.
!macro PageWindow ground caption
  StrCpy $PageGround "${ground}"
  SendMessage $HWNDPARENT ${WM_SETTEXT} 0 "STR:${caption}"
  ; The parts of the classic wizard, which come back with every page.
  !insertmacro PageHide 1
  !insertmacro PageHide 2
  !insertmacro PageHide 3
  !insertmacro PageHide 1028
  !insertmacro PageHide 1256
  !insertmacro PageHide 1034
  !insertmacro PageHide 1035
  !insertmacro PageHide 1036
  !insertmacro PageHide 1037
  !insertmacro PageHide 1038
  !insertmacro PageHide 1039
  !insertmacro PageHide 1045
  !insertmacro PageColor $HWNDPARENT INK GROUND
  GetDlgItem $0 $HWNDPARENT 1018
  !insertmacro PageColor $0 INK GROUND
  ; The title bar takes the colour of the page. DWMWA_USE_IMMERSIVE_DARK_MODE, _CAPTION_COLOR.
  ${If} $PageContrast <> 1
    ${If} $PageGround == "black"
      System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 20, *i 1, i 4)'
      !insertmacro PageColorNumber ${BLACK_GROUND} $0
      System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 35, *i r0, i 4)'
    ${Else}
      System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 20, *i 0, i 4)'
      !insertmacro PageColorNumber ${PAPER_GROUND} $0
      System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 35, *i r0, i 4)'
    ${EndIf}
  ${EndIf}
  System::Call 'user32::InvalidateRect(p $HWNDPARENT, p 0, i 1)'
!macroend

!macro PageFunctions un
  ; Once, before the first page: fonts, scale and the size of the window.
  Function ${un}PageStart
    Push $0
    Push $1
    Push $2
    Push $3
    ; HIGHCONTRASTW is 12 bytes; bit 0 of its flags says that it is on.
    System::Call '*(i 12, i 0, p 0) p .r0'
    System::Call 'user32::SystemParametersInfoW(i 0x42, i 12, p r0, i 0)'
    System::Call '*$0(i, i .r1)'
    System::Free $0
    IntOp $PageContrast $1 & 1

    System::Call 'user32::GetDpiForWindow(p $HWNDPARENT) i .r0'
    ${IfThen} $0 < 96 ${|} StrCpy $0 96 ${|}
    ReadRegDWORD $1 HKCU "Software\Microsoft\Accessibility" "TextScaleFactor"
    ${If} $1 < 100
    ${OrIf} $1 > 225
      StrCpy $1 100
    ${EndIf}
    IntOp $PageScale $0 * $1
    IntOp $PageScale $PageScale / 100
    ; The window must fit: SPI_GETWORKAREA, less the title bar.
    System::Call '*(i, i, i, i) p .r0'
    System::Call 'user32::SystemParametersInfoW(i 0x30, i 0, p r0, i 0)'
    System::Call '*$0(i, i .r1, i, i .r2)'
    System::Free $0
    IntOp $1 $2 - $1
    IntOp $1 $1 * 96
    IntOp $1 $1 / 480
    ${IfThen} $PageScale > $1 ${|} StrCpy $PageScale $1 ${|}

    InitPluginsDir
    File "/oname=$PLUGINSDIR\Geist-Regular.ttf" "${TAURIDIR}\installer\fonts\Geist-Regular.ttf"
    File "/oname=$PLUGINSDIR\Geist-SemiBold.ttf" "${TAURIDIR}\installer\fonts\Geist-SemiBold.ttf"
    ; FR_PRIVATE: only this process sees them.
    System::Call 'gdi32::AddFontResourceExW(w "$PLUGINSDIR\Geist-Regular.ttf", i 0x10, p 0) i .r0'
    System::Call 'gdi32::AddFontResourceExW(w "$PLUGINSDIR\Geist-SemiBold.ttf", i 0x10, p 0) i .r1'
    ${If} $0 = 0
    ${OrIf} $1 = 0
      StrCpy $0 "Segoe UI"
      StrCpy $1 "Segoe UI Semibold"
    ${Else}
      StrCpy $0 "Geist"
      StrCpy $1 "Geist SemiBold"
    ${EndIf}
    !insertmacro PageFont 42 600 $1 $PageTitleFont
    !insertmacro PageFont 17 600 $1 $PageStrongFont
    !insertmacro PageFont 16 400 $0 $PageWordsFont
    !insertmacro PageFont 13 400 $0 $PageSmallFont

    ; The outer size for the wanted inner one, in the middle of the work area.
    !insertmacro PagePx ${PAGE_WIDTH} $0
    !insertmacro PagePx ${PAGE_HEIGHT} $1
    GetDlgItem $2 $HWNDPARENT 1018
    System::Call 'user32::SetWindowPos(p r2, p 0, i 0, i 0, i r0, i r1, i 0x14)'
    System::Call 'user32::GetDpiForWindow(p $HWNDPARENT) i .r3'
    System::Call 'user32::GetWindowLongW(p $HWNDPARENT, i -16) i .r2'
    System::Call '*(i 0, i 0, i r0, i r1) p .s'
    Exch $4
    System::Call 'user32::AdjustWindowRectExForDpi(p r4, i r2, i 0, i 0, i r3)'
    System::Call '*$4(i .r0, i .r1, i .r2, i .r3)'
    IntOp $2 $2 - $0
    IntOp $3 $3 - $1
    System::Call 'user32::SystemParametersInfoW(i 0x30, i 0, p r4, i 0)'
    Push $5
    Push $6
    System::Call '*$4(i .r0, i .r1, i .r5, i .r6)'
    IntOp $0 $0 + $5
    IntOp $0 $0 - $2
    IntOp $0 $0 / 2
    IntOp $1 $1 + $6
    IntOp $1 $1 - $3
    IntOp $1 $1 / 2
    System::Call 'user32::SetWindowPos(p $HWNDPARENT, p 0, i r0, i r1, i r2, i r3, i 0x14)'
    System::Free $4
    Pop $6
    Pop $5
    Pop $4
    Pop $3
    Pop $2
    Pop $1
    Pop $0
  FunctionEnd

  ; Windows keeps the files of a font locked, and the temporary folder with them.
  Function ${un}PageEnd
    System::Call 'gdi32::DeleteObject(p $PageTitleFont)'
    System::Call 'gdi32::DeleteObject(p $PageStrongFont)'
    System::Call 'gdi32::DeleteObject(p $PageWordsFont)'
    System::Call 'gdi32::DeleteObject(p $PageSmallFont)'
    System::Call 'gdi32::RemoveFontResourceExW(w "$PLUGINSDIR\Geist-Regular.ttf", i 0x10, p 0)'
    System::Call 'gdi32::RemoveFontResourceExW(w "$PLUGINSDIR\Geist-SemiBold.ttf", i 0x10, p 0)'
  FunctionEnd

  ; Goes to the next page.
  Function ${un}PageNext
    StrCpy $PagePressed 1
    ; Posted, so that the function of the button ends first. WM_NOTIFY_OUTER_NEXT.
    System::Call 'user32::PostMessageW(p $HWNDPARENT, i 0x408, i 1, i 0)'
  FunctionEnd

  ; For a button that only goes on. nsDialogs puts the button on the stack.
  Function ${un}PagePress
    Pop $0
    Call ${un}PageNext
  FunctionEnd

  ; When a page is left. Enter goes on without pressing the button that has the focus: press it.
  Function ${un}PageLeave
    ${If} $PagePressed <> 1
      System::Call 'user32::GetFocus() p .r0'
      ; BM_CLICK
      System::Call 'user32::PostMessageW(p r0, i 0xF5, p 0, p 0)'
      Abort
    ${EndIf}
    StrCpy $PagePressed 0
    ${NSD_KillTimer} ${un}PageFollowFocus
  FunctionEnd

  ; Moves the frame to the button that has the focus. A timer calls it, because nsDialogs does not
  ; tell when the focus moves.
  Function ${un}PageFollowFocus
    Push $0
    Push $1
    Push $2
    Push $3
    Push $4
    System::Call 'user32::GetFocus() p .r0'
    nsDialogs::GetUserData $0
    Pop $1
    ${If} $0 <> $PageFocus
    ${AndIf} $1 != ""
      StrCpy $PageFocus $0
      ; Its frame, as "x y width height" in pixels.
      ${WordFind} $1 " " "+1" $0
      ${WordFind} $1 " " "+2" $2
      ${WordFind} $1 " " "+3" $3
      ${WordFind} $1 " " "+4" $4
      Push $5
      Push $6
      !insertmacro PagePx 2 $5
      System::Call 'user32::SetWindowPos(p $PageFrameTop, p 0, i r0, i r2, i r3, i r5, i 0x54)'
      System::Call 'user32::SetWindowPos(p $PageFrameLeft, p 0, i r0, i r2, i r5, i r4, i 0x54)'
      IntOp $6 $2 + $4
      IntOp $6 $6 - $5
      System::Call 'user32::SetWindowPos(p $PageFrameBottom, p 0, i r0, i r6, i r3, i r5, i 0x54)'
      IntOp $6 $0 + $3
      IntOp $6 $6 - $5
      System::Call 'user32::SetWindowPos(p $PageFrameRight, p 0, i r6, i r2, i r5, i r4, i 0x54)'
      Pop $6
      Pop $5
    ${EndIf}
    Pop $4
    Pop $3
    Pop $2
    Pop $1
    Pop $0
  FunctionEnd
!macroend

; Ends the program as its own Cancel button does.
!macro PageClose
  GetDlgItem $0 $HWNDPARENT 2
  EnableWindow $0 1
  System::Call 'user32::PostMessageW(p $HWNDPARENT, i ${WM_COMMAND}, i 2, i 0)'
!macroend

!macro PageHide id
  GetDlgItem $0 $HWNDPARENT ${id}
  ShowWindow $0 ${SW_HIDE}
!macroend

!macro PageFont size weight face result
  !insertmacro PagePx -${size} $2
  ; CLEARTYPE_QUALITY
  System::Call 'gdi32::CreateFontW(i r2, i 0, i 0, i 0, i ${weight}, i 0, i 0, i 0, i 1, i 0, i 0, i 5, i 0, w "${face}") p .s'
  Pop ${result}
!macroend

; The title and the words at the top of a page. $PageTitle and $PageWords keep their handles.
!macro PageText parent title words
  !insertmacro PageStatic ${parent} ${PAGE_MARGIN} ${TITLE_TOP} ${PAGE_INNER} 54 "${title}" $PageTitleFont INK GROUND $PageTitle
  !insertmacro PageStatic ${parent} ${PAGE_MARGIN} ${WORDS_TOP} ${PAGE_INNER} 48 "${words}" $PageWordsFont MUTED GROUND $PageWords
!macroend

; The line, up to `width` of ${PAGE_INNER}. The page that works uses a progress bar in its place.
!macro PageLine parent width
  !insertmacro PageStatic ${parent} ${PAGE_MARGIN} ${LINE_TOP} ${width} ${LINE_HEIGHT} "" 0 INK ACCENT $0
  !insertmacro PageStatic ${parent} ${PAGE_MARGIN} ${LINE_TOP} ${PAGE_INNER} ${LINE_HEIGHT} "" 0 INK LINE $0
!macroend

; The frame that shows where the focus is. Before the buttons, so that it lies on top of theirs.
!macro PageFocusFrame parent
  StrCpy $PageFocus ""
  !insertmacro PageStatic ${parent} 0 0 0 0 "" 0 INK ACCENT $PageFrameTop
  !insertmacro PageStatic ${parent} 0 0 0 0 "" 0 INK ACCENT $PageFrameBottom
  !insertmacro PageStatic ${parent} 0 0 0 0 "" 0 INK ACCENT $PageFrameLeft
  !insertmacro PageStatic ${parent} 0 0 0 0 "" 0 INK ACCENT $PageFrameRight
!macroend

; A button: a link, the one kind that nsDialogs draws in our colours, inside a larger frame or
; surface. `spoken` is its name for screen readers. $4 to $7 are the link's place, in pixels.
!macro PageButton y width height top name ink ground spoken press result
  IntOp $4 ${PAGE_MARGIN} + 20
  IntOp $5 ${y} + ${top}
  IntOp $6 ${width} - 40
  !insertmacro PagePx $4 $4
  !insertmacro PagePx $5 $5
  !insertmacro PagePx $6 $6
  !insertmacro PagePx 26 $7
  ${NSD_CreateLink} $4 $5 $6 $7 "${name}"
  Pop ${result}
  SendMessage ${result} ${WM_SETFONT} $PageStrongFont 1
  !insertmacro PageColor ${result} ${ink} ${ground}
  ${NSD_OnClick} ${result} ${press}
  !insertmacro PageSpokenName ${result} "${spoken}"
  !insertmacro PagePx ${PAGE_MARGIN} $4
  !insertmacro PagePx ${y} $5
  !insertmacro PagePx ${width} $6
  !insertmacro PagePx ${height} $7
  nsDialogs::SetUserData ${result} "$4 $5 $6 $7"
!macroend

; The whole box of a button, for the mouse: the link is only as high as its text. It comes after all
; that lies on it. Lines and frames let a press through, because they are statics without SS_NOTIFY.
!macro PageSurface y width height ground press
  !insertmacro PagePx ${PAGE_MARGIN} $4
  !insertmacro PagePx ${y} $5
  !insertmacro PagePx ${width} $6
  !insertmacro PagePx ${height} $7
  nsDialogs::CreateControl STATIC ${DEFAULT_STYLES}|${SS_NOTIFY} 0 $4 $5 $6 $7 ""
  Pop $0
  !insertmacro PageColor $0 INK ${ground}
  ${NSD_OnClick} $0 ${press}
!macroend

; One of several choices: a frame, and a note below the name when `note` is not empty. A press
; anywhere in the frame counts.
!macro PageChoice parent y height name note spoken press result
  !insertmacro PageButton ${y} ${PAGE_INNER} ${height} 12 "${name}" INK GROUND "${spoken}" ${press} ${result}
  !if "${note}" != ""
    IntOp $4 ${PAGE_MARGIN} + 20
    IntOp $5 ${y} + 38
    IntOp $6 ${PAGE_INNER} - 40
    !insertmacro PagePx $4 $4
    !insertmacro PagePx $5 $5
    !insertmacro PagePx $6 $6
    !insertmacro PagePx 20 $7
    ${NSD_CreateLabel} $4 $5 $6 $7 "${note}"
    Pop $0
    SendMessage $0 ${WM_SETFONT} $PageSmallFont 1
    !insertmacro PageColor $0 MUTED GROUND
    ${NSD_OnClick} $0 ${press}
  !endif
  IntOp $8 ${y} + ${height}
  IntOp $8 $8 - 1
  IntOp $9 ${PAGE_MARGIN} + ${PAGE_INNER}
  IntOp $9 $9 - 1
  !insertmacro PageStatic ${parent} ${PAGE_MARGIN} ${y} ${PAGE_INNER} 1 "" 0 INK LINE $0
  !insertmacro PageStatic ${parent} ${PAGE_MARGIN} $8 ${PAGE_INNER} 1 "" 0 INK LINE $0
  !insertmacro PageStatic ${parent} ${PAGE_MARGIN} ${y} 1 ${height} "" 0 INK LINE $0
  !insertmacro PageStatic ${parent} $9 ${y} 1 ${height} "" 0 INK LINE $0
  !insertmacro PageSurface ${y} ${PAGE_INNER} ${height} GROUND ${press}
!macroend

; The one button of a page, as a filled surface.
!macro PageOneButton name spoken press result
  !insertmacro PageButton ${BUTTON_TOP} 200 ${BUTTON_HEIGHT} 12 "${name}" GROUND INK "${spoken}" ${press} ${result}
  !insertmacro PageSurface ${BUTTON_TOP} 200 ${BUTTON_HEIGHT} INK ${press}
!macroend

; Turns the template's progress page into ours: the same words and line, and the line moves.
!macro PageProgress title words spoken
  FindWindow $R0 "#32770" "" $HWNDPARENT
  !insertmacro PagePx ${PAGE_WIDTH} $6
  !insertmacro PagePx ${PAGE_HEIGHT} $7
  System::Call 'user32::SetWindowPos(p $R0, p 0, i 0, i 0, i r6, i r7, i 0x14)'
  !insertmacro PageColor $R0 INK GROUND
  GetDlgItem $0 $R0 1006
  ShowWindow $0 ${SW_HIDE}
  GetDlgItem $0 $R0 1027
  ShowWindow $0 ${SW_HIDE}
  GetDlgItem $0 $R0 1016
  ShowWindow $0 ${SW_HIDE}
  ; Lies over the download of WebView2, which writes kilobytes per second below the line.
  !insertmacro PageStatic $R0 0 ${BODY_TOP} ${PAGE_WIDTH} 200 "" 0 INK GROUND $0
  !insertmacro PageText $R0 "${title}" "${words}"

  ; A flat progress bar: without the Windows theme it takes our colours.
  GetDlgItem $0 $R0 1004
  System::Call 'uxtheme::SetWindowTheme(p r0, w " ", w " ")'
  System::Call 'user32::GetWindowLongW(p r0, i -20) i .r1'
  IntOp $1 $1 & 0xFFFDFCFF
  System::Call 'user32::SetWindowLongW(p r0, i -20, i r1)'
  System::Call 'user32::GetWindowLongW(p r0, i -16) i .r1'
  IntOp $1 $1 & 0xFF7FFFFF
  System::Call 'user32::SetWindowLongW(p r0, i -16, i r1)'
  ; It draws the bar one pixel inside its edge, so the edge is cut off.
  !insertmacro PagePx ${PAGE_MARGIN} $4
  !insertmacro PagePx ${LINE_TOP} $5
  !insertmacro PagePx ${PAGE_INNER} $6
  !insertmacro PagePx ${LINE_HEIGHT} $7
  IntOp $4 $4 - 1
  IntOp $5 $5 - 1
  IntOp $6 $6 + 2
  IntOp $7 $7 + 2
  System::Call 'user32::SetWindowPos(p r0, p 0, i r4, i r5, i r6, i r7, i 0x34)'
  IntOp $6 $6 - 1
  IntOp $7 $7 - 1
  System::Call 'gdi32::CreateRectRgn(i 1, i 1, i r6, i r7) p .r1'
  System::Call 'user32::SetWindowRgn(p r0, p r1, i 1)'
  ; For PBM_SETBARCOLOR and PBM_SETBKCOLOR.
  ${If} $PageContrast = 1
    System::Call 'user32::GetSysColor(i ${PAGE_SYSTEM_ACCENT}) i .r1'
    System::Call 'user32::GetSysColor(i ${PAGE_SYSTEM_GROUND}) i .r2'
  ${ElseIf} $PageGround == "black"
    !insertmacro PageColorNumber ${BLACK_ACCENT} $1
    !insertmacro PageColorNumber ${BLACK_LINE} $2
  ${Else}
    !insertmacro PageColorNumber ${PAPER_ACCENT} $1
    !insertmacro PageColorNumber ${PAPER_LINE} $2
  ${EndIf}
  SendMessage $0 0x0409 0 $1
  SendMessage $0 0x2001 0 $2
  !insertmacro PageSpokenName $0 "${spoken}"
  !insertmacro PageAnnounce $PageTitle "${spoken}"
!macroend
