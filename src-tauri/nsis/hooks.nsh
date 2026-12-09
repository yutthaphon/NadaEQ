; NadaEQ Studio — Windows NSIS Lifecycle Hooks
; Gracefully shuts down running instances so the 3-role Watchdog restores Windows Default Playback
; BEFORE upgrade/uninstall, installs the SHA-256 verified Microsoft WHQL VB-Cable driver,
; restores per-user Windows Startup registration on install/upgrade, and cleans up autostart entries on uninstall.

!macro NSIS_HOOK_PREINSTALL
  ${If} ${FileExists} "$INSTDIR\nada-eq.exe"
    nsExec::ExecToLog '"$INSTDIR\nada-eq.exe" --quit'
    Sleep 300
    nsExec::ExecToLog 'taskkill /F /IM nada-eq.exe'
    nsExec::ExecToLog '"$INSTDIR\nada-eq.exe" --restore-default'
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ${If} ${FileExists} "$INSTDIR\resources\vbcable\vbMmeCable64_win10.inf"
    ExecWait '"$INSTDIR\nada-eq.exe" --install-driver' $0
    ${If} $0 <> 0
      DetailPrint "Warning: VB-Cable WHQL driver installer returned exit code $0 (see %TEMP%\NadaEQ_driver_install.log)"
    ${EndIf}
  ${EndIf}
  ${If} ${FileExists} "$INSTDIR\nada-eq.exe"
    nsExec::ExecToLog '"$INSTDIR\nada-eq.exe" --sync-autostart'
    nsis_tauri_utils::RunAsUser "$INSTDIR\nada-eq.exe" "--sync-autostart"
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ${If} ${FileExists} "$INSTDIR\nada-eq.exe"
    nsExec::ExecToLog '"$INSTDIR\nada-eq.exe" --quit'
    Sleep 300
    nsExec::ExecToLog 'taskkill /F /IM nada-eq.exe'
    nsExec::ExecToLog '"$INSTDIR\nada-eq.exe" --restore-default'
  ${EndIf}
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "NadaEQ"
    ${If} $DeleteAppDataCheckboxState = 1
      DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "NadaEQ"
    ${EndIf}
  ${EndIf}
!macroend
