; Instalador do Ressoa (NSIS 3, Unicode, sem administrador). Autor: Evandro.
; Gerado por scripts\gerar-instalador.ps1, que passa PAYLOAD (pasta com ressoa.exe, ressoa-ui.exe e assets),
; ICON, VERSION (aaaa.mm.dd.n), COMMIT e OUTFILE.
; O instalador só extrai a carga numa pasta temporária e roda "ressoa.exe install", que confere o driver do
; Sonar, desliga o Sonar no GG, copia para %LOCALAPPDATA%\Programs\Ressoa e registra a entrada em
; Aplicativos instalados (a desinstalação é o "ressoa uninstall" dessa entrada).

Unicode true
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor /SOLID lzma
SetCompressorDictSize 64

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!insertmacro GetParameters
!insertmacro GetOptions

Name "Ressoa"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\Ressoa"
ShowInstDetails nevershow
BrandingText "Ressoa ${COMMIT}"

VIProductVersion "${VERSION}"
VIAddVersionKey /LANG=1046 "ProductName" "Ressoa"
VIAddVersionKey /LANG=1046 "FileDescription" "Instalador do Ressoa"
VIAddVersionKey /LANG=1046 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=1046 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=1046 "CompanyName" "Evandro"
VIAddVersionKey /LANG=1046 "LegalCopyright" "Evandro"

!define MUI_ICON "${ICON}"
!define MUI_WELCOMEFINISHPAGE_BITMAP "lateral.bmp"
!define MUI_WELCOMEFINISHPAGE_BITMAP_STRETCH FitControl
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TITLE "Instalar o Ressoa"
!define MUI_WELCOMEPAGE_TEXT "O Ressoa cuida do som do fone e do microfone no lugar do SteelSeries Sonar, e não deixa as vozes da chamada voltarem quando você compartilha a tela no Discord.$\r$\n$\r$\nAntes de continuar, o SteelSeries GG com o Sonar precisa estar instalado neste PC. O Ressoa desliga o Sonar no GG e guarda como estava.$\r$\n$\r$\nPara voltar ao Sonar, desinstale o Ressoa em Configurações, Aplicativos instalados."
!define MUI_FINISHPAGE_TITLE "Ressoa instalado"
!define MUI_FINISHPAGE_TEXT "O Ressoa já está tocando e inicia junto com o Windows.$\r$\n$\r$\nSe ficar sem som, abra o atalho Restaurar som no menu Iniciar."
!define MUI_FINISHPAGE_RUN "$INSTDIR\ressoa-ui.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Abrir o Ressoa"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_LANGUAGE "PortugueseBR"

Section "Ressoa"
  SetDetailsPrint textonly
  DetailPrint "Instalando o Ressoa..."
  SetDetailsPrint none
  InitPluginsDir
  SetOutPath "$PLUGINSDIR\carga"
  File /r "${PAYLOAD}\*"
  SetDetailsPrint textonly
  DetailPrint "Desligando o Sonar e copiando os arquivos..."
  SetDetailsPrint none
  nsExec::ExecToStack '"$PLUGINSDIR\carga\ressoa.exe" install'
  Pop $0
  Pop $1
  ${If} $0 != 0
    MessageBox MB_ICONSTOP|MB_OK "Não foi possível instalar o Ressoa.$\r$\n$\r$\n$1"
    SetOutPath "$TEMP"
    Abort
  ${EndIf}
  ; O motor sobe fora da pasta temporária, que o instalador apaga ao fechar.
  SetOutPath "$INSTDIR"
  Exec '"$INSTDIR\ressoa.exe"'
  ; "/abrir" (atualização automática): no modo silencioso não existe a página final com "Abrir o Ressoa", então a
  ; interface abre aqui. Com a janela do instalador a página final já oferece abrir, e abrir dos dois lados duplicaria.
  ${If} ${Silent}
    ${GetParameters} $0
    ${GetOptions} $0 "/abrir" $0
    ${IfNot} ${Errors}
      Exec '"$INSTDIR\ressoa-ui.exe"'
    ${EndIf}
  ${EndIf}
  SetDetailsPrint textonly
  DetailPrint "Pronto."
SectionEnd
