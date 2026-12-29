Unicode true
!include "MUI2.nsh"
!include "x64.nsh"

!ifndef VERSION
  !define VERSION "0.0.0"
!endif
!ifndef SOURCE_DIR
  !error "SOURCE_DIR must be defined"
!endif
!ifndef OUTFILE
  !error "OUTFILE must be defined"
!endif

Name "emumble"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\emumble"
InstallDirRegKey HKCU "Software\emumble" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma

!define MUI_ABORTWARNING
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "emumble requires 64-bit Windows."
    Abort
  ${EndIf}
FunctionEnd

Section "emumble" SecMain
  SectionIn RO
  SetRegView 64
  SetOutPath "$INSTDIR"
  File /r "${SOURCE_DIR}\*"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  CreateDirectory "$SMPROGRAMS\emumble"
  CreateShortCut "$SMPROGRAMS\emumble\emumble.lnk" "$INSTDIR\emumble.exe"
  CreateShortCut "$SMPROGRAMS\emumble\Uninstall emumble.lnk" "$INSTDIR\uninstall.exe"
  CreateShortCut "$DESKTOP\emumble.lnk" "$INSTDIR\emumble.exe"

  WriteRegStr HKCU "Software\emumble" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\emumble" "DisplayName" "emumble"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\emumble" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\emumble" "Publisher" "emumble contributors"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\emumble" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\emumble" "DisplayIcon" "$INSTDIR\emumble.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\emumble" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\emumble" "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\emumble" "NoRepair" 1
SectionEnd

Section "Uninstall"
  SetRegView 64
  Delete "$DESKTOP\emumble.lnk"
  RMDir /r "$SMPROGRAMS\emumble"
  RMDir /r "$INSTDIR"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\emumble"
  DeleteRegKey HKCU "Software\emumble"
SectionEnd
