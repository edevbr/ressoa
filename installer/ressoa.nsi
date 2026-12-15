; Instalador do Ressoa (NSIS 3, Unicode, sem administrador). Autor: Evandro.
; Gerado por scripts\gerar-instalador.ps1, que passa PAYLOAD (pasta com ressoa.exe, ressoa-ui.exe, assets e o
; pacote do driver em driver\), ICON, VERSION (aaaa.mm.dd.n), COMMIT e OUTFILE.
; O instalador só extrai a carga numa pasta temporária e roda "ressoa.exe install", que instala o driver de áudio
; do Ressoa (o Windows pede permissão de administrador uma vez, só para o driver), copia para
; %LOCALAPPDATA%\Programs\Ressoa e registra a entrada em Aplicativos instalados (a desinstalação é o
; "ressoa uninstall" dessa entrada, que também remove o driver).

Unicode true
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor /SOLID lzma
SetCompressorDictSize 64

!include "MUI2.nsh"
!include "LogicLib.nsh"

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
!define MUI_WELCOMEPAGE_TEXT "O Ressoa cuida do som do fone e do microfone, e não deixa as vozes da chamada voltarem quando você compartilha a tela no Discord.$\r$\n$\r$\nO Ressoa instala o próprio driver de áudio; o Windows vai pedir permissão de administrador uma vez.$\r$\n$\r$\nPara desinstalar, use Configurações, Aplicativos instalados."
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
  DetailPrint "Instalando o driver de áudio e copiando os arquivos..."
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
  SetDetailsPrint textonly
  DetailPrint "Pronto."
SectionEnd
