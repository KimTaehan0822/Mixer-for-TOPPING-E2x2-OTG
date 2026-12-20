; The program's own autostart entry goes with it. Files of the user and of the TOPPING app stay.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Mixer for TOPPING E2x2 OTG"
  ${EndIf}
!macroend
