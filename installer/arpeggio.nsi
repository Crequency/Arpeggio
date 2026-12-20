Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"

!ifndef APP_NAME
  !define APP_NAME "Arpeggio"
!endif
!ifndef APP_VERSION
  !define APP_VERSION "0.1.2"
!endif
!ifndef APP_EXE
  !define APP_EXE "..\target\release\arpeggio.exe"
!endif
!ifndef ICON
  !define ICON "..\ui\assets\icon.ico"
!endif
!ifndef OUTFILE
  !define OUTFILE "..\Arpeggio_${APP_VERSION}_windows_x64-setup.exe"
!endif

Name "${APP_NAME} ${APP_VERSION}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\Arpeggio"
InstallDirRegKey HKCU "Software\Arpeggio" "InstallDir"
RequestExecutionLevel user
ShowInstDetails show
ShowUninstDetails show
BrandingText "Arpeggio"

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_ABORTWARNING

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "English"

Section "Arpeggio" SecMain
  SectionIn RO
  SetOutPath "$INSTDIR"
  File "/oname=Arpeggio.exe" "${APP_EXE}"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
!ifndef TEST_MODE
  CreateShortcut "$DESKTOP\Arpeggio.lnk" "$INSTDIR\Arpeggio.exe"
  CreateDirectory "$SMPROGRAMS\Arpeggio"
  CreateShortcut "$SMPROGRAMS\Arpeggio\Arpeggio.lnk" "$INSTDIR\Arpeggio.exe"
  CreateShortcut "$SMPROGRAMS\Arpeggio\Uninstall Arpeggio.lnk" "$INSTDIR\Uninstall.exe"
  WriteRegStr HKCU "Software\Arpeggio" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Arpeggio" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Arpeggio" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Arpeggio" "Publisher" "Crequency"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Arpeggio" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Arpeggio" "DisplayIcon" "$INSTDIR\Arpeggio.exe,0"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Arpeggio" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Arpeggio" "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Arpeggio" "NoRepair" 1
!endif
SectionEnd

Section "Uninstall"
  Delete "$INSTDIR\Arpeggio.exe"
  Delete "$INSTDIR\Uninstall.exe"
!ifndef TEST_MODE
  Delete "$DESKTOP\Arpeggio.lnk"
  Delete "$SMPROGRAMS\Arpeggio\Arpeggio.lnk"
  Delete "$SMPROGRAMS\Arpeggio\Uninstall Arpeggio.lnk"
  RMDir "$SMPROGRAMS\Arpeggio"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Arpeggio"
  DeleteRegKey HKCU "Software\Arpeggio"
!endif
  RMDir "$INSTDIR"
SectionEnd
