; Vibe's installer for Windows, for NSIS 3. scripts/package.mjs builds it.
;
; Installs for one person, so nobody has to be an administrator, and asks nothing. The app also
; runs it to update itself (crates/vibe-update/src/windows.rs):
;
;   /S         without a window
;   /UPDATE    waits longer for Vibe to end, and leaves the shortcuts as they are
;   /RESTART   opens Vibe afterwards

Unicode true
ManifestDPIAware true
ManifestSupportedOS Win10
RequestExecutionLevel user
SetCompressor /SOLID lzma

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "WinVer.nsh"

!ifndef VERSION | NUMBERS | PROGRAM | ICON | OUTPUT
  !error "Use scripts/package.mjs."
!endif

!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\Vibe"

Name "Vibe"
OutFile "${OUTPUT}"
BrandingText "Vibe ${VERSION}"
InstallDir "$LOCALAPPDATA\Programs\Vibe"
; Where it is already.
InstallDirRegKey HKCU "${UNINSTALL}" "InstallLocation"

VIProductVersion "${NUMBERS}.0"
VIAddVersionKey "ProductName" "Vibe"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "Vibe Setup"
VIAddVersionKey "LegalCopyright" ""

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_FINISHPAGE_TITLE "Vibe is installed"
!define MUI_FINISHPAGE_TEXT "You find it in the Start menu."
!define MUI_FINISHPAGE_RUN "$INSTDIR\Vibe.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Open Vibe"
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Var IsUpdate
Var Restarts

Function .onInit
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/UPDATE" $1
  ${IfNot} ${Errors}
    StrCpy $IsUpdate 1
  ${EndIf}
  ClearErrors
  ${GetOptions} $0 "/RESTART" $1
  ${IfNot} ${Errors}
    StrCpy $Restarts 1
  ${EndIf}
  ; The oldest one with everything the app needs to share a window.
  ${IfNot} ${AtLeastBuild} 19041
    MessageBox MB_OK|MB_ICONSTOP "Vibe needs Windows 10, version 2004, or newer." /SD IDOK
    Abort
  ${EndIf}
FunctionEnd

; Puts the new program in the old one's place in a single step. Windows refuses that as long as
; the old one runs, and an antivirus program can hold on to the new one for a moment.
Function ReplaceProgram
  StrCpy $2 0
  ${Do}
    ; MOVEFILE_REPLACE_EXISTING and MOVEFILE_WRITE_THROUGH
    System::Call 'kernel32::MoveFileExW(w "$INSTDIR\Vibe.new.exe", w "$INSTDIR\Vibe.exe", i 9) i .r0'
    ${If} $0 <> 0
      Return
    ${EndIf}
    IntOp $2 $2 + 1
    StrCpy $3 6
    ${If} $IsUpdate == 1
      StrCpy $3 240 ; a minute
    ${EndIf}
    ${If} $2 >= $3
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Vibe is still running. Right-click its icon near the clock and choose Quit Vibe, then try again." /SD IDCANCEL IDRETRY again
      Delete "$INSTDIR\Vibe.new.exe"
      Call Restart
      Abort "Vibe was not changed."
      again:
      StrCpy $2 0
    ${EndIf}
    Sleep 250
  ${Loop}
FunctionEnd

; Whoever asked for a restart gets one, also if nothing was updated.
Function Restart
  ${If} $Restarts == 1
    Exec '"$INSTDIR\Vibe.exe"'
  ${EndIf}
FunctionEnd

Section "Vibe"
  SetOutPath "$INSTDIR"
  File "/oname=Vibe.new.exe" "${PROGRAM}"
  Call ReplaceProgram
  File "/oname=Vibe.ico" "${ICON}"
  WriteUninstaller "$INSTDIR\Uninstall.exe"

  ; Somebody may have removed or moved it on purpose.
  ${If} $IsUpdate != 1
    CreateShortcut "$SMPROGRAMS\Vibe.lnk" "$INSTDIR\Vibe.exe" "" "$INSTDIR\Vibe.ico"
  ${EndIf}

  WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "Vibe"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\Vibe.ico"
  WriteRegStr HKCU "${UNINSTALL}" "Publisher" "Vibe"
  WriteRegStr HKCU "${UNINSTALL}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL}" "NoRepair" 1
  SectionGetSize 0 $0
  WriteRegDWORD HKCU "${UNINSTALL}" "EstimatedSize" $0

  Call Restart
SectionEnd

Section "Uninstall"
  ${Do}
    ClearErrors
    Delete "$INSTDIR\Vibe.exe"
    ${IfNot} ${Errors}
      ${Break}
    ${EndIf}
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Vibe is still running. Right-click its icon near the clock and choose Quit Vibe, then try again." /SD IDCANCEL IDRETRY again
    Abort "Vibe was not removed."
    again:
  ${Loop}
  Delete "$INSTDIR\Vibe.new.exe"
  Delete "$INSTDIR\Vibe.ico"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Vibe.lnk"
  ; Updates that were not installed. What people chose stays, in %APPDATA%\Vibe.
  RMDir /r "$LOCALAPPDATA\Vibe\updates"
  RMDir "$LOCALAPPDATA\Vibe"
  DeleteRegKey HKCU "${UNINSTALL}"
SectionEnd
