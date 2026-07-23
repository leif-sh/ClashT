!macro CLASHT_CAPTURE_BOOTSTRAP_VALUE EXECUTABLE COMMAND OUTPUT
  Delete "$PLUGINSDIR\clasht-bootstrap-value.txt"
  ExecWait '$"${EXECUTABLE}$" ${COMMAND} "$PLUGINSDIR\clasht-bootstrap-value.txt"' $0
  ${If} $0 = 0
    ClearErrors
    FileOpen $2 "$PLUGINSDIR\clasht-bootstrap-value.txt" r
    FileRead $2 ${OUTPUT}
    FileClose $2
    Delete "$PLUGINSDIR\clasht-bootstrap-value.txt"
    ${If} ${Errors}
      StrCpy $0 1
    ${EndIf}
  ${EndIf}
  ${StrTrimNewLines} ${OUTPUT} ${OUTPUT}
  ${If} $0 != 0
    SetErrorLevel 1603
    MessageBox MB_OK|MB_ICONSTOP "clashT could not verify the Windows account used to start the installer (exit code $0).$\r$\n$\r$\nRestart Windows and run the installer normally."
    Abort "clashT installer identity bootstrap failed"
  ${EndIf}
!macroend

!macro CLASHT_CAPTURE_UNINSTALL_BOOTSTRAP_VALUE EXECUTABLE COMMAND OUTPUT
  InitPluginsDir
  Delete "$PLUGINSDIR\clasht-bootstrap-value.txt"
  ExecWait '$"${EXECUTABLE}$" ${COMMAND} "$PLUGINSDIR\clasht-bootstrap-value.txt"' $0
  ${If} $0 = 0
    ClearErrors
    FileOpen $2 "$PLUGINSDIR\clasht-bootstrap-value.txt" r
    FileRead $2 ${OUTPUT}
    FileClose $2
    Delete "$PLUGINSDIR\clasht-bootstrap-value.txt"
    ${If} ${Errors}
      StrCpy $0 1
    ${EndIf}
  ${EndIf}
  ${UnStrTrimNewLines} ${OUTPUT} ${OUTPUT}
  ${If} $0 != 0
    SetErrorLevel 1603
    MessageBox MB_OK|MB_ICONSTOP "clashT could not verify the administrator account used to uninstall the application (exit code $0)."
    Abort "clashT uninstaller identity bootstrap failed"
  ${EndIf}
!macroend

!macro CLASHT_BOOTSTRAP_INSTALLER MAIN_BINARY_SOURCE
  ClearErrors
  ReadRegDWORD $2 HKLM "SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System" "EnableLUA"
  ${IfNot} ${Errors}
    ${If} $2 = 0
      InitPluginsDir
      SetOutPath "$PLUGINSDIR"
      File /oname=clasht-installer-bootstrap.exe "${MAIN_BINARY_SOURCE}"
      !insertmacro CLASHT_CAPTURE_BOOTSTRAP_VALUE "$PLUGINSDIR\clasht-installer-bootstrap.exe" "--installer-token-is-elevated" $1
      ${If} $1 != "1"
        SetErrorLevel 740
        MessageBox MB_OK|MB_ICONSTOP "Windows User Account Control (UAC) is disabled and clashT is not running with administrator privileges.$\r$\n$\r$\nSign in with an administrator account or run the installer using administrator credentials."
        Abort "clashT requires an administrator token when UAC is disabled"
      ${EndIf}
      !insertmacro CLASHT_CAPTURE_BOOTSTRAP_VALUE "$PLUGINSDIR\clasht-installer-bootstrap.exe" "--installer-current-user-sid" $RegisteredUserSid
      Goto clasht_installer_bootstrap_done
    ${EndIf}
  ${EndIf}

  ${GetParameters} $BootstrapArguments
  ClearErrors
  ${GetOptions} $BootstrapArguments "/CLASHT-ELEVATED" $0
  ${IfNot} ${Errors}
    ClearErrors
    ${GetOptions} $BootstrapArguments "/CLASHT-REGISTERED-SID=" $RegisteredUserSid
    ${If} ${Errors}
    ${OrIf} $RegisteredUserSid == ""
      SetErrorLevel 1603
      MessageBox MB_OK|MB_ICONSTOP "clashT could not read the Windows account captured before administrator elevation.$\r$\n$\r$\nRun the installer normally instead of starting it as administrator."
      Abort "clashT installer bootstrap SID is missing"
    ${EndIf}
    InitPluginsDir
    SetOutPath "$PLUGINSDIR"
    File /oname=clasht-installer-bootstrap.exe "${MAIN_BINARY_SOURCE}"
    !insertmacro CLASHT_CAPTURE_BOOTSTRAP_VALUE "$PLUGINSDIR\clasht-installer-bootstrap.exe" "--installer-token-is-elevated" $1
    ${If} $1 != "1"
      SetErrorLevel 740
      MessageBox MB_OK|MB_ICONSTOP "clashT did not receive administrator permission.$\r$\n$\r$\nRun the installer again and approve the Windows UAC prompt."
      Abort "clashT installer elevation bootstrap was bypassed"
    ${EndIf}
    Goto clasht_installer_bootstrap_done
  ${EndIf}

  InitPluginsDir
  SetOutPath "$PLUGINSDIR"
  File /oname=clasht-installer-bootstrap.exe "${MAIN_BINARY_SOURCE}"
  !insertmacro CLASHT_CAPTURE_BOOTSTRAP_VALUE "$PLUGINSDIR\clasht-installer-bootstrap.exe" "--installer-token-is-elevated" $1
  ${If} $1 != "0"
    SetErrorLevel 1603
    MessageBox MB_OK|MB_ICONSTOP "clashT was started with administrator privileges before it could identify the requesting Windows account.$\r$\n$\r$\nClose this installer and run it normally instead of using Run as administrator."
    Abort "Run the clashT installer normally so it can capture the requesting user before UAC"
  ${EndIf}
  !insertmacro CLASHT_CAPTURE_BOOTSTRAP_VALUE "$PLUGINSDIR\clasht-installer-bootstrap.exe" "--installer-current-user-sid" $RegisteredUserSid
  StrCpy $0 "/CLASHT-ELEVATED /CLASHT-REGISTERED-SID=$RegisteredUserSid $BootstrapArguments"
  ClearErrors
  ExecShellWait "runas" "$EXEPATH" "$0" SW_SHOWNORMAL $1
  ${If} ${Errors}
    SetErrorLevel 1223
    MessageBox MB_OK|MB_ICONSTOP "clashT could not request administrator permission.$\r$\n$\r$\nThe Windows UAC prompt may have been canceled or blocked."
  ${ElseIf} $1 != 0
    SetErrorLevel $1
    MessageBox MB_OK|MB_ICONSTOP "The elevated clashT installer failed with exit code $1.$\r$\n$\r$\nNo installation was completed."
  ${Else}
    SetErrorLevel 0
  ${EndIf}
  Quit

  clasht_installer_bootstrap_done:
!macroend

!macro CLASHT_BOOTSTRAP_UNINSTALLER
  ClearErrors
  ReadRegDWORD $2 HKLM "SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System" "EnableLUA"
  ${IfNot} ${Errors}
    ${If} $2 = 0
      !insertmacro CLASHT_CAPTURE_UNINSTALL_BOOTSTRAP_VALUE "$INSTDIR\${MAINBINARYNAME}.exe" "--installer-token-is-elevated" $1
      ${If} $1 != "1"
        SetErrorLevel 740
        MessageBox MB_OK|MB_ICONSTOP "Windows User Account Control (UAC) is disabled and the clashT uninstaller is not running with administrator privileges.$\r$\n$\r$\nSign in with an administrator account or run the uninstaller using administrator credentials."
        Abort "clashT uninstall requires an administrator token when UAC is disabled"
      ${EndIf}
      Goto clasht_uninstaller_bootstrap_done
    ${EndIf}
  ${EndIf}

  ${GetParameters} $BootstrapArguments
  ClearErrors
  ${GetOptions} $BootstrapArguments "/CLASHT-UNINSTALL-ELEVATED" $0
  ${IfNot} ${Errors}
    Goto clasht_uninstaller_bootstrap_done
  ${EndIf}
  StrCpy $0 "/CLASHT-UNINSTALL-ELEVATED $BootstrapArguments"
  ClearErrors
  ExecShellWait "runas" "$EXEPATH" "$0" SW_SHOWNORMAL $1
  ${If} ${Errors}
    SetErrorLevel 1223
    MessageBox MB_OK|MB_ICONSTOP "clashT could not request administrator permission to uninstall.$\r$\n$\r$\nThe Windows UAC prompt may have been canceled or blocked."
  ${ElseIf} $1 != 0
    SetErrorLevel $1
    MessageBox MB_OK|MB_ICONSTOP "The elevated clashT uninstaller failed with exit code $1.$\r$\n$\r$\nclashT was not completely removed."
  ${Else}
    SetErrorLevel 0
  ${EndIf}
  Quit

  clasht_uninstaller_bootstrap_done:
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ExecWait '"$INSTDIR\clasht-service.exe" repair --registered-user-sid "$RegisteredUserSid"' $0
  ${If} $0 != 0
    ; NSIS 没有 MSI 事务；调用刚生成的静默卸载器撤销文件、注册表、快捷方式和服务，避免留下半安装客户端。
    ExecWait '"$INSTDIR\uninstall.exe" /S _?=$INSTDIR' $1
    SetErrorLevel 1603
    Abort "clashT privileged service installation failed"
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ExecWait '"$INSTDIR\clasht-service.exe" uninstall' $0
  ${If} $0 != 0
    SetErrorLevel 1603
    Abort "clashT privileged service cleanup failed"
  ${EndIf}
!macroend
