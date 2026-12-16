Unicode true
Name "Radianite"
OutFile "${OUTPUT}"
; NSIS applies /D before .onInit and strips it from the remaining options.
!define DEFAULT_INSTALL_PLACEHOLDER "placeholder\Radianite"
InstallDir "${DEFAULT_INSTALL_PLACEHOLDER}"
RequestExecutionLevel user
!ifdef DEBUG_INSTALLER
  SetCompressor zlib
!else
  SetCompressor /SOLID lzma
!endif
Icon "..\icons\icon.ico"
UninstallIcon "..\icons\icon.ico"

!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"

!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Radianite"

Var PassiveMode
Var UpdateMode
Var Relaunch
Var WaitPid

!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipForUpdate
!insertmacro MUI_PAGE_WELCOME
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipForUpdate
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipForUpdate
!define MUI_FINISHPAGE_RUN "$INSTDIR\radianite.exe"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Function .onInit
  SetShellVarContext current
  ${GetParameters} $0
  ${If} $INSTDIR == "${DEFAULT_INSTALL_PLACEHOLDER}"
    StrCpy $INSTDIR "$LOCALAPPDATA\Radianite"
    ; The previous current-user NSIS installer used this same uninstall registration.
    ReadRegStr $1 HKCU "${UNINSTALL_KEY}" "InstallLocation"
    ${If} $1 != ""
      StrCpy $2 $1 1
      ${If} $2 == '"'
        StrCpy $1 $1 -1 1
      ${EndIf}
      StrCpy $INSTDIR $1
    ${EndIf}
  ${EndIf}

  ${GetOptions} $0 "/P" $1
  ${IfNot} ${Errors}
    StrCpy $PassiveMode 1
    SetAutoClose true
  ${EndIf}
  ${GetOptions} $0 "/UPDATE" $1
  ${IfNot} ${Errors}
    StrCpy $UpdateMode 1
  ${EndIf}
  ${GetOptions} $0 "/R" $1
  ${IfNot} ${Errors}
    StrCpy $Relaunch 1
  ${EndIf}
  ${GetOptions} $0 "/WAITPID=" $WaitPid
FunctionEnd

Function SkipForUpdate
  ${If} $PassiveMode == 1
    Abort
  ${EndIf}
FunctionEnd

Section "Radianite"
  ; The native updater passes its PID so we do not race a running executable.
  ${If} $WaitPid != ""
    System::Call 'kernel32::OpenProcess(i 0x00100000, i 0, i $WaitPid) p .r0'
    ${If} $0 != 0
      System::Call 'kernel32::WaitForSingleObject(p r0, i 30000) i .r1'
      System::Call 'kernel32::CloseHandle(p r0)'
      ${If} $1 != 0
        MessageBox MB_ICONSTOP "Close Radianite before installing the update." /SD IDOK
        SetErrorLevel 1
        Abort
      ${EndIf}
    ${EndIf}
  ${EndIf}

  SetOutPath "$INSTDIR"
  ; Stage the replacement so extraction or a locked executable cannot truncate the old app.
  ClearErrors
  File /oname=radianite.exe.new "${APP_EXE}"
  ${IfNot} ${Errors}
    ; Earlier releases launch the installer without passing a PID, then exit.
    StrCpy $1 0
    ${Do}
      System::Call 'kernel32::MoveFileExW(w "$INSTDIR\radianite.exe.new", w "$INSTDIR\radianite.exe", i 9) i .r0 ?e'
      Pop $2
      ${If} $0 != 0
      ${OrIf} $UpdateMode != 1
      ${OrIf} $2 != 32
      ${OrIf} $1 >= 20
        ${ExitDo}
      ${EndIf}
      Sleep 250
      IntOp $1 $1 + 1
    ${Loop}
  ${Else}
    StrCpy $0 0
  ${EndIf}
  ${If} $0 == 0
    Delete "$INSTDIR\radianite.exe.new"
    MessageBox MB_ICONSTOP "Radianite could not be replaced. Close the app and try again." /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}

  ClearErrors
  WriteUninstaller "$INSTDIR\uninstall.exe"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "Radianite"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\radianite.exe"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "MainBinaryName" "radianite.exe"
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1

  CreateDirectory "$SMPROGRAMS\Radianite"
  CreateShortCut "$SMPROGRAMS\Radianite\Radianite.lnk" "$INSTDIR\radianite.exe"
  ${If} ${FileExists} "$DESKTOP\Radianite.lnk"
    CreateShortCut "$DESKTOP\Radianite.lnk" "$INSTDIR\radianite.exe"
  ${EndIf}
  ${If} ${Errors}
    MessageBox MB_ICONSTOP "Windows could not finish registering the Radianite installation." /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
SectionEnd

Function .onInstSuccess
  ${If} $Relaunch == 1
    Exec '"$INSTDIR\radianite.exe"'
  ${EndIf}
FunctionEnd

Section "Uninstall"
  SetShellVarContext current
  ClearErrors
  Delete "$INSTDIR\radianite.exe"
  ${If} ${Errors}
    MessageBox MB_ICONSTOP "Close Radianite before uninstalling it." /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  Delete "$INSTDIR\uninstall.exe"
  Delete "$SMPROGRAMS\Radianite\Radianite.lnk"
  RMDir "$SMPROGRAMS\Radianite"
  Delete "$DESKTOP\Radianite.lnk"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  RMDir "$INSTDIR"
SectionEnd
