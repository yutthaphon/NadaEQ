; NadaEQ Studio — Windows NSIS Lifecycle Hooks
; Automatically shuts down running tray instances on upgrade/uninstall and installs the bundled
; Microsoft WHQL-signed VB-Audio Virtual Cable driver right during Setup.

!macro NSIS_HOOK_PREINSTALL
  nsExec::ExecToLog 'taskkill /F /IM nada-eq.exe'
!macroend

!macro NSIS_HOOK_POSTINSTALL
  IfFileExists "$INSTDIR\resources\vbcable\vbMmeCable64_win10.inf" 0 +2
  ExecWait '"$INSTDIR\nada-eq.exe" --install-driver "$INSTDIR\resources\vbcable\vbMmeCable64_win10.inf" "VBAudioVACWDM" "$INSTDIR\resources\vbcable\vbaudio.cer"'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  nsExec::ExecToLog 'taskkill /F /IM nada-eq.exe'
!macroend
