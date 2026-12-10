; Sidelight's Windows installer: `makensis -DAPPVERSION=<version> installer.nsi` beside Sidelight.exe,
; sidelight-tailnet.exe and icon.ico (the Makefile's `windows NSIS=1`). The folder, the shortcuts and the
; uninstall entry keep their names from version to version, so a new installer updates the copy there.

!ifndef APPVERSION
    !error "Give the version: makensis -DAPPVERSION=<version>"
!endif

!define NAME "Sidelight"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${NAME}"
!define START_MENU "$SMPROGRAMS\${NAME}"

!include "MUI2.nsh"

Name "${NAME}"
BrandingText "${NAME} Setup"
OutFile "installer.exe"
RequestExecutionLevel admin
InstallDir "$PROGRAMFILES64\${NAME}"
InstallDirRegKey HKLM "${UNINSTALL_KEY}" "InstallLocation"

!define MUI_ICON "icon.ico"
!define MUI_UNICON "icon.ico"
!define MUI_ABORTWARNING

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_WELCOME
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_UNPAGE_FINISH
!insertmacro MUI_LANGUAGE "English"

Section "${NAME}"
    SetOutPath "$INSTDIR"
    File "${NAME}.exe" "sidelight-tailnet.exe"
    WriteUninstaller "$INSTDIR\Uninstall.exe"

    CreateDirectory "${START_MENU}"
    CreateShortcut "${START_MENU}\${NAME}.lnk" "$INSTDIR\${NAME}.exe"
    CreateShortcut "$DESKTOP\${NAME}.lnk" "$INSTDIR\${NAME}.exe"

    ; Apps & features (the registry view NSIS uses by default, as every version has).
    WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayName" "${NAME}"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayVersion" "${APPVERSION}"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "Publisher" "Second Light"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "UninstallString" "$INSTDIR\Uninstall.exe"
    WriteRegDWORD HKLM "${UNINSTALL_KEY}" "NoModify" 1
    WriteRegDWORD HKLM "${UNINSTALL_KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
    Delete "$DESKTOP\${NAME}.lnk"
    Delete "${START_MENU}\${NAME}.lnk"
    RMDir "${START_MENU}"
    Delete "$INSTDIR\${NAME}.exe"
    Delete "$INSTDIR\sidelight-tailnet.exe"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR"
    DeleteRegKey HKLM "${UNINSTALL_KEY}"
SectionEnd
