Unicode true
!include "MUI2.nsh"
Name "KM0 Studio"
OutFile "KM0-Studio-Setup.exe"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\KM0 Studio"
SetCompressor /SOLID lzma
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\KM0Studio"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "English"

Section
  SetShellVarContext current
  SetOutPath "$INSTDIR"
  File "km0-studio.exe"
  File "km0.exe"
  File "STUDIO.md"
  File "LICENSE"
  !if /FileExists "WebView2Loader.dll"
    File "WebView2Loader.dll"
  !endif
  !if /FileExists "optional\runner\studio.py"
    File /r "optional"
  !endif
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\KM0 Studio.lnk" "$INSTDIR\km0-studio.exe" "--choose"
  WriteRegStr HKCU "${KEY}" "DisplayName" "KM0 Studio"
  WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\km0-studio.exe"
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  Delete "$SMPROGRAMS\KM0 Studio.lnk"
  DeleteRegKey HKCU "${KEY}"
  Delete "$INSTDIR\km0-studio.exe"
  Delete "$INSTDIR\km0.exe"
  Delete "$INSTDIR\WebView2Loader.dll"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\STUDIO.md"
  Delete "$INSTDIR\optional\runner\studio.py"
  Delete "$INSTDIR\optional\runner\README.md"
  Delete "$INSTDIR\optional\runner\LICENSE"
  RMDir "$INSTDIR\optional\runner"
  RMDir "$INSTDIR\optional"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd
