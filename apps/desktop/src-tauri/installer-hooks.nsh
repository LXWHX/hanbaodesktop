!macro NSIS_HOOK_PREINSTALL
  nsExec::Exec 'taskkill /F /T /IM hanbao-desktop.exe'
  Sleep 1000
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  nsExec::Exec 'taskkill /F /T /IM hanbao-desktop.exe'
  Sleep 1500
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; Remove Community autostart entry without touching Pro's key
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Hanbao Desktop"
  ; Give AV/filesystem time to release the exe, then make sure it is gone
  Sleep 1500
  Delete "$INSTDIR\hanbao-desktop.exe"
  ClearErrors
!macroend
