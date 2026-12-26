; O instalador do Jambo Talk. Monta com o NSIS, sem o Tauri:
;
;   makensis /INPUTCHARSET UTF8 /DVERSION=0.2.0 "/DAPP=C:\...\jambo-talk.exe" "/DOUT=C:\...\saida.exe" jambo-talk.nsi
;
; A pasta, as chaves do registro e os parâmetros são os do instalador da v0.1.3, que o Tauri
; gerava: é assim que este passa por cima dela, e que ela chama este pra se atualizar.
;
;   /P       sem perguntas, só com o andamento      /S   sem nada na tela
;   /UPDATE  é atualização: não mexe nos atalhos    /R   abre o app no fim
;   /NS      sem atalhos                            /ARGS ...  o que passar pro app no /R
;   /D=...   a pasta, sempre por último

Unicode true
ManifestDPIAware true
ManifestDPIAwareness PerMonitorV2
RequestExecutionLevel user
SetCompressor /SOLID lzma

!include MUI2.nsh
!include FileFunc.nsh
!include LogicLib.nsh
!include WinVer.nsh
!include WordFunc.nsh
!include x64.nsh
!include "Win\RestartManager.nsh"

!ifndef VERSION | APP | OUT
  !error "Faltou dizer VERSION, APP ou OUT."
!endif
; Os testes trocam o nome e o identificador, pra não encostar no app de verdade.
!define /ifndef NAME "Jambo Talk"
!define /ifndef ID "com.nikolasyan.jambotalk"
!define /ifndef MAKER "nikolasyan"

!define EXE "jambo-talk.exe"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${NAME}"
!define OUR_KEY "Software\${MAKER}\${NAME}"

Name "${NAME}"
OutFile "${OUT}"
BrandingText " "
; Quem preenche é o .onInit. Vazia, ela mostra se veio um /D=.
InstallDir ""
ShowInstDetails nevershow
ShowUninstDetails nevershow

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${NAME}"
VIAddVersionKey "FileDescription" "Instalador do ${NAME}"
VIAddVersionKey "LegalCopyright" "${MAKER}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"

Var Quiet     ; /P ou /S
Var Update    ; /UPDATE
Var NoLinks   ; /NS
Var OldVersion
Var AppOpen
Var Asked
Var EraseBox
Var Erase

; ---------- Telas ----------

!define MUI_ICON "${__FILEDIR__}\..\crates\jambo-talk\icons\icon.ico"
!define MUI_UNICON "${__FILEDIR__}\..\crates\jambo-talk\icons\icon.ico"
!define MUI_ABORTWARNING

!define MUI_WELCOMEPAGE_TITLE "$(welcomeTitle)"
!define MUI_WELCOMEPAGE_TEXT "$(welcomeText)"
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfQuiet
!insertmacro MUI_PAGE_WELCOME

; Quem já tem o app instalado fica na mesma pasta.
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfThere
!insertmacro MUI_PAGE_DIRECTORY

!insertmacro MUI_PAGE_INSTFILES

!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_TEXT "$(openNow)"
!define MUI_FINISHPAGE_RUN_FUNCTION OpenApp
!define MUI_FINISHPAGE_SHOWREADME
!define MUI_FINISHPAGE_SHOWREADME_TEXT "$(desktopLink)"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION DesktopLink
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfQuiet
!insertmacro MUI_PAGE_FINISH

UninstPage custom un.AskErase un.KeepErase
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "PortugueseBR"

LangString welcomeTitle ${LANG_PORTUGUESEBR} "Instalar o ${NAME} ${VERSION}"
LangString welcomeText ${LANG_PORTUGUESEBR} "Voz, câmera e tela com os seus amigos.$\r$\n$\r$\nO app fica só na sua conta deste PC e não precisa de senha de administrador.$\r$\n$\r$\nSe você já usa o ${NAME}, seu nome, sua foto, o grupo e os ajustes continuam como estão."
LangString openNow ${LANG_PORTUGUESEBR} "Abrir o ${NAME}"
LangString desktopLink ${LANG_PORTUGUESEBR} "Criar um atalho na área de trabalho"
LangString oldWindows ${LANG_PORTUGUESEBR} "O ${NAME} precisa do Windows 10 ou 11 de 64 bits, e este Windows é outro.$\r$\n$\r$\nNada foi instalado."
LangString newerThere ${LANG_PORTUGUESEBR} "Este PC já tem uma versão mais nova do ${NAME}: a $OldVersion.$\r$\n$\r$\nTrocar pela ${VERSION} mesmo assim? Seus amigos podem estar na versão nova."
LangString appOpen ${LANG_PORTUGUESEBR} "O ${NAME} está aberto. Se você estiver em chamada, ela termina.$\r$\n$\r$\nFechar o app e continuar?"
LangString stillOpen ${LANG_PORTUGUESEBR} "O ${NAME} não fechou, e por isso os arquivos dele não podem ser trocados.$\r$\n$\r$\nFeche pelo ícone perto do relógio, em Sair, e tente de novo. Se não resolver, reinicie o PC."
LangString cantWrite ${LANG_PORTUGUESEBR} "Não deu pra gravar em $INSTDIR. O disco pode estar cheio, ou o antivírus pode ter barrado o arquivo.$\r$\n$\r$\nO que já estava instalado continua como antes. Libere espaço ou confira o antivírus, e tente de novo."
LangString eraseTitle ${LANG_PORTUGUESEBR} "Desinstalar o ${NAME}"
LangString eraseSubtitle ${LANG_PORTUGUESEBR} "O app e os atalhos vão sair deste PC."
LangString eraseText ${LANG_PORTUGUESEBR} "Se você pretende instalar de novo, deixe a caixa abaixo desmarcada: seu nome, sua foto, o grupo e os ajustes ficam guardados."
LangString eraseBox ${LANG_PORTUGUESEBR} "Apagar também os meus dados deste PC. Não dá pra desfazer."

; ---------- Antes de começar ----------

Function .onInit
  SetShellVarContext current
  ${IfNot} ${AtLeastWin10}
  ${OrIfNot} ${RunningX64}
    MessageBox MB_ICONSTOP|MB_OK "$(oldWindows)" /SD IDOK
    SetErrorLevel 2
    Quit
  ${EndIf}
  SetRegView 64

  Call ReadFlags

  ReadRegStr $OldVersion HKCU "${UNINSTALL_KEY}" "DisplayVersion"
  ${If} $INSTDIR == ""
    StrCpy $INSTDIR "$LOCALAPPDATA\${NAME}"
    ; O caminho do desinstalador vem entre aspas.
    ReadRegStr $0 HKCU "${UNINSTALL_KEY}" "UninstallString"
    ${If} $0 != ""
      StrCpy $0 $0 -1 1
      ${GetParent} $0 $0
      ${If} $0 != ""
        StrCpy $INSTDIR $0
      ${EndIf}
    ${EndIf}
  ${EndIf}

  ${If} $Quiet <> 1
  ${AndIf} $OldVersion != ""
    ${VersionCompare} "$OldVersion" "${VERSION}" $0
    ${If} $0 = 1
      MessageBox MB_ICONQUESTION|MB_YESNO|MB_DEFBUTTON2 "$(newerThere)" IDYES +2
      Quit
    ${EndIf}
  ${EndIf}
FunctionEnd

!macro FLAGS un
Function ${un}ReadFlags
  StrCpy $Quiet 0
  StrCpy $Update 0
  StrCpy $NoLinks 0
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/P" $1
  ${IfNot} ${Errors}
    StrCpy $Quiet 1
  ${EndIf}
  ${If} ${Silent}
    StrCpy $Quiet 1
  ${EndIf}
  ClearErrors
  ${GetOptions} $0 "/UPDATE" $1
  ${IfNot} ${Errors}
    StrCpy $Update 1
  ${EndIf}
  ClearErrors
  ${GetOptions} $0 "/NS" $1
  ${IfNot} ${Errors}
    StrCpy $NoLinks 1
  ${EndIf}
  ClearErrors
FunctionEnd
!macroend
!insertmacro FLAGS ""
!insertmacro FLAGS "un."

Function SkipIfQuiet
  ${If} $Quiet = 1
    Abort
  ${EndIf}
FunctionEnd

Function SkipIfThere
  ${If} $Quiet = 1
  ${OrIf} $OldVersion != ""
    Abort
  ${EndIf}
FunctionEnd

; ---------- Fechar o app ----------

!macro CLOSE un
; Um programa aberto não deixa ninguém gravar no arquivo dele.
Function ${un}LookOpen
  StrCpy $AppOpen 0
  ${If} ${FileExists} "$INSTDIR\${EXE}"
    ClearErrors
    FileOpen $0 "$INSTDIR\${EXE}" a
    ${If} ${Errors}
      StrCpy $AppOpen 1
    ${Else}
      FileClose $0
    ${EndIf}
    ClearErrors
  ${EndIf}
FunctionEnd

; Espera até $1 meios segundos o app fechar.
Function ${un}WaitClosed
  ${Do}
    Call ${un}LookOpen
    ${If} $AppOpen = 0
    ${OrIf} $1 <= 0
      ${ExitDo}
    ${EndIf}
    Sleep 500
    IntOp $1 $1 - 1
  ${Loop}
FunctionEnd

; Deixa em $AppOpen se o app continuou aberto, e em $Asked se a pessoa desistiu.
Function ${un}CloseApp
  StrCpy $Asked ""
  ; Na atualização, o próprio app está saindo do grupo e gravando os ajustes.
  StrCpy $1 0
  ${If} $Update = 1
    StrCpy $1 20
  ${EndIf}
  Call ${un}WaitClosed
  ${If} $AppOpen = 0
    Return
  ${EndIf}

  ${If} $Quiet <> 1
    MessageBox MB_ICONQUESTION|MB_OKCANCEL "$(appOpen)" IDOK +3
    StrCpy $Asked "cancel"
    Return
  ${EndIf}

  ; O Windows pede pro app fechar, como quando o PC desliga, e só depois força.
  !insertmacro RestartManager_StartSession $2
  ${If} $2 != ""
    !insertmacro RestartManager_RegisterFile $2 "$INSTDIR\${EXE}"
    System::Call 'RSTRTMGR::RmGetList(p $2, *i .r3, *i .r4, p 0, *i .r5)'
    System::Call 'RSTRTMGR::RmShutdown(p $2, i ${RmForceShutdown}, p 0)'
    !insertmacro RestartManager_EndSession $2
  ${EndIf}
  StrCpy $1 20
  Call ${un}WaitClosed
FunctionEnd
!macroend
!insertmacro CLOSE ""
!insertmacro CLOSE "un."

; ---------- Instalar ----------

; Avisa e para. Na atualização, o app de antes volta a abrir: ninguém fica sem ele.
!macro GIVE_UP text
  MessageBox MB_ICONSTOP|MB_OK "${text}" /SD IDOK
  SetErrorLevel 2
  ${If} $Quiet = 1
    ; Sem as telas não há em que clicar: o aviso já foi dado.
    Call .onInstFailed
    Quit
  ${EndIf}
  Abort
!macroend

Section
  Call CloseApp
  ${If} $Asked == "cancel"
    SetErrorLevel 1
    Abort
  ${EndIf}
  ${If} $AppOpen = 1
    !insertmacro GIVE_UP "$(stillOpen)"
  ${EndIf}

  ; A versão nova entra ao lado e só troca de lugar quando está inteira no disco.
  SetOverwrite try
  ClearErrors
  SetOutPath "$INSTDIR"
  File "/oname=${EXE}.new" "${APP}"
  ${If} ${Errors}
    Delete "$INSTDIR\${EXE}.new"
    !insertmacro GIVE_UP "$(cantWrite)"
  ${EndIf}

  Delete "$INSTDIR\${EXE}.old"
  StrCpy $1 0
  ${Do}
    ; O antivírus segura por um instante o que acabou de ser gravado.
    ClearErrors
    ${If} ${FileExists} "$INSTDIR\${EXE}"
      Rename "$INSTDIR\${EXE}" "$INSTDIR\${EXE}.old"
    ${EndIf}
    ${IfNot} ${Errors}
      Rename "$INSTDIR\${EXE}.new" "$INSTDIR\${EXE}"
      ${IfNot} ${Errors}
        ${ExitDo}
      ${EndIf}
      Rename "$INSTDIR\${EXE}.old" "$INSTDIR\${EXE}"
    ${EndIf}
    IntOp $1 $1 + 1
    ${If} $1 > 10
      Delete "$INSTDIR\${EXE}.new"
      !insertmacro GIVE_UP "$(cantWrite)"
    ${EndIf}
    Sleep 500
  ${Loop}
  Delete "$INSTDIR\${EXE}.old"

  WriteUninstaller "$INSTDIR\uninstall.exe"

  WriteRegStr HKCU "${OUR_KEY}" "" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "MainBinaryName" "${EXE}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" '"$INSTDIR\${EXE}"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "${MAKER}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" '"$INSTDIR"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/M=*.exe /S=0K /G=0" $0 $1 $2
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" $0

  ${If} $Update <> 1
  ${AndIf} $NoLinks <> 1
    CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\${EXE}"
    ; Com as telas, quem decide este é a pessoa, no fim.
    ${If} $Quiet = 1
      Call DesktopLink
    ${EndIf}
  ${EndIf}

  ${If} $Quiet = 1
    SetAutoClose true
  ${EndIf}
SectionEnd

Function DesktopLink
  CreateShortcut "$DESKTOP\${NAME}.lnk" "$INSTDIR\${EXE}"
FunctionEnd

Function OpenApp
  StrCpy $1 ""
  ${GetParameters} $0
  ${GetOptions} $0 "/ARGS" $1
  Exec '"$INSTDIR\${EXE}" $1'
FunctionEnd

Function .onInstSuccess
  ${If} $Quiet = 1
    ${GetParameters} $0
    ClearErrors
    ${GetOptions} $0 "/R" $1
    ${IfNot} ${Errors}
      Call OpenApp
    ${EndIf}
  ${EndIf}
FunctionEnd

; O próprio NSIS também desiste, com o aviso dele: disco cheio no meio, por exemplo.
Function .onInstFailed
  Delete "$INSTDIR\${EXE}.new"
  ${If} $Update = 1
  ${AndIf} $AppOpen = 0
  ${AndIf} ${FileExists} "$INSTDIR\${EXE}"
    Call OpenApp
  ${EndIf}
FunctionEnd

; ---------- Desinstalar ----------

Function un.onInit
  SetShellVarContext current
  SetRegView 64
  StrCpy $Erase 0
  Call un.ReadFlags
  ${GetParameters} $0
  ${GetOptions} $0 "/DELETEAPPDATA" $1
  ${IfNot} ${Errors}
    StrCpy $Erase 1
  ${EndIf}
  ClearErrors
FunctionEnd

Function un.AskErase
  ${If} $Quiet = 1
    Abort
  ${EndIf}
  !insertmacro MUI_HEADER_TEXT "$(eraseTitle)" "$(eraseSubtitle)"
  nsDialogs::Create 1018
  Pop $0
  ${NSD_CreateLabel} 0 0 100% 30u "$(eraseText)"
  Pop $0
  ${NSD_CreateCheckbox} 0 40u 100% 12u "$(eraseBox)"
  Pop $EraseBox
  ${If} $Erase = 1
    ${NSD_Check} $EraseBox
  ${EndIf}
  GetDlgItem $0 $HWNDPARENT 1
  SendMessage $0 ${WM_SETTEXT} 0 "STR:$(^UninstallBtn)"
  nsDialogs::Show
FunctionEnd

Function un.KeepErase
  ${NSD_GetState} $EraseBox $0
  StrCpy $Erase 0
  ${If} $0 = ${BST_CHECKED}
    StrCpy $Erase 1
  ${EndIf}
FunctionEnd

Section Uninstall
  Call un.CloseApp
  ${If} $Asked == "cancel"
    SetErrorLevel 1
    Abort
  ${EndIf}
  ${If} $AppOpen = 1
    MessageBox MB_ICONSTOP|MB_OK "$(stillOpen)" /SD IDOK
    SetErrorLevel 2
    Abort
  ${EndIf}

  ; Só o que é nosso: a pessoa pode ter escolhido uma pasta com outras coisas.
  Delete "$INSTDIR\${EXE}"
  Delete "$INSTDIR\${EXE}.old"
  Delete "$INSTDIR\${EXE}.new"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"

  ${If} $Update <> 1
    Delete "$SMPROGRAMS\${NAME}.lnk"
    Delete "$DESKTOP\${NAME}.lnk"
  ${EndIf}
  DeleteRegKey HKCU "${UNINSTALL_KEY}"

  ${If} $Erase = 1
  ${AndIf} $Update <> 1
    DeleteRegKey HKCU "${OUR_KEY}"
    DeleteRegKey /ifempty HKCU "Software\${MAKER}"
    RMDir /r "$APPDATA\${ID}"
    RMDir /r "$LOCALAPPDATA\${ID}"
  ${EndIf}

  ${If} $Quiet = 1
    SetAutoClose true
  ${EndIf}
SectionEnd
