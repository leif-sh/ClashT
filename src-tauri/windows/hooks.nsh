!macro NSIS_HOOK_POSTINSTALL
  ; repair 同时覆盖首次注册和升级，非零退出码会阻止客户端在无匹配服务时完成安装。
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
