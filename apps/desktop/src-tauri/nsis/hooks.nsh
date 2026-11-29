!macro NSIS_HOOK_PREINSTALL
  nsExec::ExecToStack 'taskkill /IM "KeplerFile.exe" /T'
  Pop $0
  Pop $1
  Sleep 600
  nsExec::ExecToStack 'taskkill /IM "KeplerFile.exe" /F /T'
  Pop $0
  Pop $1
  Sleep 250
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  nsExec::ExecToStack 'taskkill /IM "KeplerFile.exe" /T'
  Pop $0
  Pop $1
  Sleep 600
  nsExec::ExecToStack 'taskkill /IM "KeplerFile.exe" /F /T'
  Pop $0
  Pop $1
  Sleep 250
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${IfNot} ${Silent}
  ${AndIf} $PassiveMode != 1
  ${AndIf} $UpdateMode != 1
    ${If} ${FileExists} "$APPDATA\KeplerFile\*.*"
      MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "Deseas eliminar tambien tu configuracion, reglas e historial de KeplerFile en $APPDATA\KeplerFile?$\n$\nSi seleccionas No, tus datos permaneceran guardados para futuras instalaciones." IDYES kf_remove_appdata IDNO kf_keep_appdata
      kf_remove_appdata:
        RMDir /r "$APPDATA\KeplerFile"
      kf_keep_appdata:
    ${EndIf}
  ${EndIf}
!macroend
