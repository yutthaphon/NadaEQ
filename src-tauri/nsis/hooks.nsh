; NadaEQ Studio — Windows NSIS Lifecycle Hooks
; Gracefully shuts down running instances so the 3-role Watchdog restores Windows Default Playback
; BEFORE upgrade/uninstall, installs the SHA-256 verified Microsoft WHQL VB-Cable driver,
; and cleans up autostart entries on uninstall.

!macro NSIS_HOOK_PREINSTALL
  IfFileExists "$INSTDIR\nada-eq.exe" 0 +5
    nsExec::ExecToLog '"$INSTDIR\nada-eq.exe" --quit'
    Sleep 300
    nsExec::ExecToLog 'taskkill /F /IM nada-eq.exe'
    nsExec::ExecToLog '"$INSTDIR\nada-eq.exe" --restore-default'
!macroend

!macro NSIS_HOOK_POSTINSTALL
  IfFileExists "$INSTDIR\resources\vbcable\vbMmeCable64_win10.inf" 0 +4
    ExecWait '"$INSTDIR\nada-eq.exe" --install-driver' $0
    IntCmp $0 0 +2
      DetailPrint "Warning: VB-Cable WHQL driver installer returned exit code $0 (see %TEMP%\NadaEQ_driver_install.log)"
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  IfFileExists "$INSTDIR\nada-eq.exe" 0 +5
    nsExec::ExecToLog '"$INSTDIR\nada-eq.exe" --quit'
    Sleep 300
    nsExec::ExecToLog 'taskkill /F /IM nada-eq.exe'
    nsExec::ExecToLog '"$INSTDIR\nada-eq.exe" --restore-default'
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "NadaEQ"
!macroend
