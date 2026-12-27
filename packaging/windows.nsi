; BridgeCraft-<version>-windows-x64-setup.exe, from what is in target\BridgeCraft:
;   makensis -DVERSION=0.1.0 -DOUT=target\release-files packaging\windows.nsi
; For the person who runs it only, so Windows asks for no administrator. A copy that was
; installed here updates itself like any other, and then corrects its version in Windows'
; list of apps (core/src/update/listed.rs).
Unicode true
!include MUI2.nsh
!include x64.nsh

!define APP "$INSTDIR\BridgeCraft.exe"
!define SERVER "$INSTDIR\bridgecraft-mcp.exe"
!define LISTED "Software\Microsoft\Windows\CurrentVersion\Uninstall\BridgeCraft"
!define RUN "Software\Microsoft\Windows\CurrentVersion\Run"

Name BridgeCraft
OutFile "..\${OUT}\BridgeCraft-${VERSION}-windows-x64-setup.exe"
InstallDir "$LOCALAPPDATA\Programs\BridgeCraft"
RequestExecutionLevel user
ManifestDPIAware true
SetCompressor /SOLID lzma
; So that the same files always give the same setup program. check.py relies on it.
SetDateSave off

VIProductVersion "${VERSION}.0"
VIAddVersionKey ProductName BridgeCraft
VIAddVersionKey FileDescription "BridgeCraft Setup"
VIAddVersionKey FileVersion "${VERSION}"
VIAddVersionKey ProductVersion "${VERSION}"
VIAddVersionKey LegalCopyright "MIT licence"

!define MUI_ICON ..\app\assets\icon.ico
!define MUI_UNICON ..\app\assets\icon.ico
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "${APP}"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE English

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "BridgeCraft needs 64-bit Windows." /SD IDOK
    Abort
  ${EndIf}
FunctionEnd

; A program that runs can't be written over, but it can have another name.
!macro Aside FILE
  Delete "${FILE}.old"
  Rename "${FILE}" "${FILE}.old"
!macroend
!macro Back FILE
  ${If} ${FileExists} "${FILE}.old"
    Delete "${FILE}"
    Rename "${FILE}.old" "${FILE}"
  ${EndIf}
!macroend

Section
  SetOutPath "$INSTDIR"
  !insertmacro Aside "${APP}"
  !insertmacro Aside "${SERVER}"
  ClearErrors
  File "..\target\BridgeCraft\*.*"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  ${If} ${Errors}
    !insertmacro Back "${APP}"
    !insertmacro Back "${SERVER}"
    MessageBox MB_ICONSTOP "BridgeCraft couldn't be put in $INSTDIR. If it is open, close it and try again." /SD IDOK
    Abort
  ${EndIf}
  ; Still there if they run. The next setup or the uninstaller takes them.
  Delete "${APP}.old"
  Delete "${SERVER}.old"

  CreateShortcut "$SMPROGRAMS\BridgeCraft.lnk" "${APP}"

  WriteRegStr HKCU "${LISTED}" DisplayName BridgeCraft
  WriteRegStr HKCU "${LISTED}" DisplayVersion "${VERSION}"
  WriteRegStr HKCU "${LISTED}" DisplayIcon "${APP}"
  WriteRegStr HKCU "${LISTED}" Publisher BridgeCraft
  WriteRegStr HKCU "${LISTED}" URLInfoAbout "https://github.com/jasonsutter87/bridgecraft"
  WriteRegStr HKCU "${LISTED}" InstallLocation "$INSTDIR"
  WriteRegStr HKCU "${LISTED}" UninstallString '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${LISTED}" QuietUninstallString '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${LISTED}" NoModify 1
  WriteRegDWORD HKCU "${LISTED}" NoRepair 1
SectionEnd

; Only what was put there goes, by name: someone may have kept a picture in the folder.
; Their settings and collections stay.
Section Uninstall
  Delete "${APP}"
  ${If} ${FileExists} "${APP}"
    MessageBox MB_ICONEXCLAMATION "BridgeCraft is open. Close it, or choose Quit at its icon beside the clock, then try again." /SD IDOK
    Abort
  ${EndIf}
  Delete "${SERVER}"
  Delete "${APP}.old"
  Delete "${SERVER}.old"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\OFL.txt"
  Delete "$INSTDIR\THIRD-PARTY.txt"
  RMDir /r "$INSTDIR\.BridgeCraft-update"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\BridgeCraft.lnk"
  ; Starting with Windows, if it is this copy that does. core/src/at_login.rs writes it.
  ReadRegStr $0 HKCU "${RUN}" BridgeCraft
  ${If} $0 == '"${APP}" --in-tray'
    DeleteRegValue HKCU "${RUN}" BridgeCraft
  ${EndIf}
  DeleteRegKey HKCU "${LISTED}"
SectionEnd
