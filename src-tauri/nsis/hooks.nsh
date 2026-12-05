; PrismBar NSIS lifecycle hooks (wired via tauri.conf.json -> bundle.windows.nsis.installerHooks)
; Ensures clean shutdown of PrismBar + Elevated Helper before install/update/uninstall and
; complete removal of default file manager keys, Task Scheduler autostart, Elevated Helper task,
; and optional PrismBar AppData directories on full uninstall.

!macro NSIS_HOOK_PREINSTALL
  ; The exe on disk here is the PREVIOUS install. Only builds >= 3.4.0 understand
  ; --prepare-update; older ones ignore unknown flags and boot the full shell, which would
  ; leave ExecWait blocking the installer (and every auto-update) forever.
  ${If} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    Push $R0
    ReadRegStr $R0 SHCTX "${UNINSTKEY}" "DisplayVersion"
    ${If} $R0 != ""
      nsis_tauri_utils::SemverCompare "$R0" "3.4.0"
      Pop $R0
      ${If} $R0 <> -1
        ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --prepare-update'
      ${EndIf}
    ${EndIf}
    Pop $R0
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode = 1
    ; In-place update: gracefully stop PrismBar + Elevated Helper while preserving user tasks/settings.
    ${If} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
      ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --prepare-update'
    ${EndIf}
  ${Else}
    ; Full uninstall: restore native taskbar & Explorer folder associations, remove Task Scheduler
    ; & Registry autostart, and unregister \PrismBar\ElevatedHelper if present.
    ${If} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
      prismbar_cleanup:
      ClearErrors
      ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --uninstall-cleanup' $R0
      ; Exit code 2: the administrator permission prompt was declined.
      ${If} $R0 = 2
        MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "PrismBar's administrator helper task is still registered because the permission request was not approved.$\n$\nRetry to remove it, or Cancel to finish uninstalling and leave it." /SD IDCANCEL IDRETRY prismbar_cleanup
      ${EndIf}
    ${Else}
      ; Damaged install: nothing can run the cleanup, so remove the elevated task directly.
      nsExec::Exec 'schtasks.exe /Query /TN "\PrismBar\ElevatedHelper"'
      Pop $R0
      ${If} $R0 = 0
        ExecShell "runas" "schtasks.exe" '/Delete /TN "\PrismBar\ElevatedHelper" /F' SW_HIDE
      ${EndIf}
    ${EndIf}
  ${EndIf}
!macroend

; Removes a folder-opening command only if it still points at this installation.
!macro PRISMBAR_DROP_FOLDER_COMMAND KEY SUFFIX
  ReadRegStr $R0 HKCU "${KEY}\command" ""
  StrCpy $R1 '"$INSTDIR\${MAINBINARYNAME}.exe" ${SUFFIX}'
  ${If} $R0 == $R1
    DeleteRegValue HKCU "${KEY}\command" ""
    DeleteRegValue HKCU "${KEY}\command" "DelegateExecute"
    DeleteRegKey /ifempty HKCU "${KEY}\command"
    DeleteRegKey /ifempty HKCU "${KEY}"
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    SetShellVarContext current
    ; NSIS has now stopped every PrismBar process, so nothing can hide the taskbar again.
    ; Show it even if the cleanup never ran (5 = SW_SHOW).
    FindWindow $R0 "Shell_TrayWnd"
    ShowWindow $R0 5
    FindWindow $R0 "Shell_SecondaryTrayWnd"
    ShowWindow $R0 5
    ; Safety net for a missing or failing prismbar.exe (e.g. quarantined by antivirus):
    ; folder opening must never stay pointed at a deleted executable.
    !insertmacro PRISMBAR_DROP_FOLDER_COMMAND "Software\Classes\Folder\shell\open" '--open-folder "%1"'
    !insertmacro PRISMBAR_DROP_FOLDER_COMMAND "Software\Classes\Folder\shell\explore" '--open-folder "%1"'
    !insertmacro PRISMBAR_DROP_FOLDER_COMMAND "Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell\opennewwindow" "--open-folder"
    ReadEnvStr $R0 USERNAME
    nsExec::Exec 'schtasks.exe /Delete /TN "PrismBar_Autorun_$R0" /F'
    Pop $R0
    ; User names without Latin characters get the unsuffixed task name.
    nsExec::Exec 'schtasks.exe /Delete /TN "PrismBar_Autorun" /F'
    Pop $R0
    ; Remove legacy TestBar Run entry and empty PrismBar registry container if present.
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "TestBar"
    DeleteRegKey /ifempty HKCU "Software\PrismBar\DefaultExplorerBackup"
    DeleteRegKey /ifempty HKCU "Software\PrismBar"
    ; Crash-recovery workarea snapshot is runtime state, not user settings.
    Delete "$LOCALAPPDATA\PrismBar\recovery-workarea.json"

    ${If} $DeleteAppDataCheckboxState = 1
      RMDir /r "$APPDATA\PrismBar"
      RMDir /r "$LOCALAPPDATA\PrismBar\clipboard-pins"
      RMDir "$LOCALAPPDATA\PrismBar"
    ${EndIf}

    RMDir "$INSTDIR"
  ${EndIf}
!macroend
