; Instala o plugin "Sona" do OBS junto com o Sona Bridge, na pasta de plugins
; do OBS 33+ para todos os usuários:
;   C:\ProgramData\obs-studio\plugins\sona-obs\sona-obs.dll   (módulo)
;   C:\ProgramData\obs-studio\plugins\sona-obs\data\          (dados)
; Até o OBS 33 o módulo ficava em ...\sona-obs\bin\64bit\ (agora "Legacy",
; some no OBS 34); a instalação remove essa cópia antiga para não duplicar.
; Não é driver: é só um arquivo que o OBS carrega ao abrir.

!macro NSIS_HOOK_POSTINSTALL
  SetShellVarContext all
  Delete "$APPDATA\obs-studio\plugins\sona-obs\bin\64bit\sona-obs.dll"
  RMDir "$APPDATA\obs-studio\plugins\sona-obs\bin\64bit"
  RMDir "$APPDATA\obs-studio\plugins\sona-obs\bin"
  CreateDirectory "$APPDATA\obs-studio\plugins\sona-obs\data"
  CopyFiles /SILENT "$INSTDIR\obs-plugin\sona-obs.dll" "$APPDATA\obs-studio\plugins\sona-obs\sona-obs.dll"
  SetShellVarContext current
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  SetShellVarContext all
  RMDir /r "$APPDATA\obs-studio\plugins\sona-obs"
  SetShellVarContext current
!macroend
