!macro NSIS_HOOK_POSTINSTALL
  ; 当前模板在 hook 前已经提权，无法安全恢复 over-the-shoulder UAC 前的用户 SID。
  ; 裸 repair 必须稳定失败并回滚；提权前 bootstrap 接入后再传入显式 SID。
  ExecWait '"$INSTDIR\clasht-service.exe" repair' $0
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
