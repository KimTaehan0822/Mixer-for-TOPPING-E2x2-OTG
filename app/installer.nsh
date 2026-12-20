; A first install turns on "start with Windows": the program stands in for the TOPPING app, which starts with Windows too.
; Installing over an earlier copy keeps what the user chose. The value is the one the settings write (commands.rs, autostart).
Var FreshInstall

!macro NSIS_HOOK_PREINSTALL
  ${If} ${FileExists} "$INSTDIR\e2x2-mixer.exe"
    StrCpy $FreshInstall 0
  ${Else}
    StrCpy $FreshInstall 1
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ${If} $FreshInstall == 1
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Mixer for TOPPING E2x2 OTG" '"$INSTDIR\e2x2-mixer.exe" --tray'
  ${EndIf}
!macroend

; The program's own autostart entry goes with it. Files of the user and of the TOPPING app stay.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Mixer for TOPPING E2x2 OTG"
  ${EndIf}
!macroend
