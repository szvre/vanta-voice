; Vanta Voice installer: per user, no administrator rights needed.
; Built by tools/build.sh.
Unicode true
!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "x64.nsh"
!include "WinVer.nsh"
!ifndef VERSION
  !error "VERSION is not set"
!endif
!ifdef PLUGINS
  !addplugindir /x86-unicode "${PLUGINS}"
!endif
!ifndef OUT
  !define OUT "..\dist\VantaVoice-Setup-${VERSION}.exe"
!endif
Name "Vanta Voice"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\Vanta Voice"
InstallDirRegKey HKCU "Software\Vanta Voice" "Folder"
RequestExecutionLevel user
SetCompressor /SOLID lzma
ManifestDPIAware true
BrandingText "Vanta Voice ${VERSION}"
ShowInstDetails nevershow
ShowUninstDetails nevershow
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Vanta Voice"
VIAddVersionKey "CompanyName" "Vanta"
VIAddVersionKey "FileDescription" "Vanta Voice Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Vanta"

!define UNKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Vanta Voice"
!define WVID "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
!ifndef WVURL
  ; Microsoft's own small WebView2 installer
  !define WVURL "https://go.microsoft.com/fwlink/p/?LinkId=2124703"
!endif

!define MUI_ICON "icon.ico"
!define MUI_UNICON "icon.ico"
!define MUI_BGCOLOR "10121A"
!define MUI_TEXTCOLOR "E8EAF3"
!define MUI_WELCOMEFINISHPAGE_BITMAP "side.bmp"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "side.bmp"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_RIGHT
!define MUI_HEADERIMAGE_BITMAP "header.bmp"
!define MUI_HEADERIMAGE_UNBITMAP "header.bmp"
!define MUI_ABORTWARNING
!define MUI_ABORTWARNING_TEXT "Stop installing Vanta Voice?"

!define MUI_WELCOMEPAGE_TITLE "Welcome to Vanta Voice"
!define MUI_WELCOMEPAGE_TEXT "A soundboard for Discord, games and anything else that uses a microphone.$\r$\n$\r$\nThis takes about a minute and needs no administrator rights.$\r$\n$\r$\nWhen you open Vanta Voice for the first time, it helps you choose your microphone and set up the virtual microphone that other apps listen to."
!define MUI_DIRECTORYPAGE_TEXT_TOP "Vanta Voice will be installed in this folder. The suggested one is right for almost everyone."
!define MUI_FINISHPAGE_TITLE "Vanta Voice is ready"
!define MUI_FINISHPAGE_TEXT "You can also open it from the Start menu or the desktop."
!define MUI_FINISHPAGE_RUN "$INSTDIR\Vanta Voice.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Open Vanta Voice now"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_PAGE_CUSTOMFUNCTION_SHOW ShowFinish
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; Windows themes ignore the text colour of tick boxes, which would be black on dark.
Function ShowFinish
  System::Call 'uxtheme::SetWindowTheme(p $mui.FinishPage.Run, w " ", w " ")'
  SetCtlColors $mui.FinishPage.Run "${MUI_TEXTCOLOR}" "${MUI_BGCOLOR}"
FunctionEnd

Function .onInit
  ${IfNot} ${AtLeastWin10}
  ${OrIfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "Vanta Voice needs 64-bit Windows 10 or 11." /SD IDOK
    Abort
  ${EndIf}
  ${IfNot} ${FileExists} "$SYSDIR\mfplat.dll"
    MessageBox MB_ICONSTOP "This edition of Windows (N) comes without media features. Add them first: Settings > System > Optional features > Media Feature Pack. Then start this installer again." /SD IDOK
    Abort
  ${EndIf}
FunctionEnd

!macro CloseApp
  ; Ask the running program to close, so that settings are saved.
  ${If} ${FileExists} "$INSTDIR\Vanta Voice.exe"
    ExecWait '"$INSTDIR\Vanta Voice.exe" --quit'
    Sleep 800
  ${EndIf}
!macroend

; $0 = version of the WebView2 Runtime, empty when missing
!macro FindWebView
  ReadRegStr $0 HKLM "SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\${WVID}" "pv"
  ${If} $0 == ""
    ReadRegStr $0 HKCU "Software\Microsoft\EdgeUpdate\Clients\${WVID}" "pv"
  ${EndIf}
  ${If} $0 == "0.0.0.0"
    StrCpy $0 ""
  ${EndIf}
!macroend

Section "Vanta Voice"
  !insertmacro CloseApp
  SetOutPath "$INSTDIR"
  ClearErrors
  File "..\dist\app\Vanta Voice.exe"
  File "..\dist\app\WebView2Loader.dll"
  File "..\dist\app\Licences.txt"
  ${If} ${Errors}
    MessageBox MB_ICONSTOP "Vanta Voice couldn't be written to this folder. If it is still running, quit it from the tray icon and start this installer again." /SD IDOK
    Abort
  ${EndIf}

  ; The recording of the old voice test, which nothing uses any more
  Delete "$APPDATA\Vanta Voice\voice-sample.pcm"
  ; The AI voices of versions 1.2.0 to 1.4.0, with the part the program had downloaded
  Delete "$INSTDIR\voices.vvn"
  Delete "$INSTDIR\Licences-ONNX-Runtime.txt"
  RMDir /r "$INSTDIR\voices"
  RMDir /r "$LOCALAPPDATA\Vanta Voice\voices"
  RMDir "$LOCALAPPDATA\Vanta Voice"

  !insertmacro FindWebView
  !ifdef TEST_NO_WEBVIEW
    StrCpy $0 ""
  !endif
  ${If} $0 == ""
    DetailPrint "Getting the Microsoft WebView2 Runtime, which draws the window..."
    InitPluginsDir
    inetc::get /SILENT "${WVURL}" "$PLUGINSDIR\webview2.exe" /END
    Pop $1
    ${If} $1 == "OK"
      DetailPrint "Installing the Microsoft WebView2 Runtime..."
      ExecWait '"$PLUGINSDIR\webview2.exe" /silent /install' $1
    ${EndIf}
    !ifdef TEST_NO_WEBVIEW
      FileOpen $2 "$INSTDIR\webview-test.txt" w
      FileWrite $2 "$1"
      FileClose $2
    !endif
    !insertmacro FindWebView
    ${If} $0 == ""
      MessageBox MB_ICONEXCLAMATION "The Microsoft WebView2 Runtime couldn't be installed. Vanta Voice needs it to show its window. Check your internet connection and run this installer again, or get it from Microsoft: search for WebView2 Runtime." /SD IDOK
    ${EndIf}
  ${EndIf}

  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\Vanta Voice.lnk" "$INSTDIR\Vanta Voice.exe"
  CreateShortcut "$DESKTOP\Vanta Voice.lnk" "$INSTDIR\Vanta Voice.exe"
  WriteRegStr HKCU "Software\Vanta Voice" "Folder" "$INSTDIR"
  WriteRegStr HKCU "${UNKEY}" "DisplayName" "Vanta Voice"
  WriteRegStr HKCU "${UNKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNKEY}" "Publisher" "Vanta"
  WriteRegStr HKCU "${UNKEY}" "DisplayIcon" "$INSTDIR\Vanta Voice.exe"
  WriteRegStr HKCU "${UNKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNKEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNKEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNKEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNKEY}" "EstimatedSize" $0
SectionEnd

Section "Uninstall"
  !insertmacro CloseApp
  Delete "$INSTDIR\Vanta Voice.exe"
  Delete "$INSTDIR\WebView2Loader.dll"
  Delete "$INSTDIR\Licences.txt"
  Delete "$INSTDIR\Licences-ONNX-Runtime.txt"
  RMDir /r "$INSTDIR\voices"
  RMDir /r "$LOCALAPPDATA\Vanta Voice\voices"
  RMDir "$LOCALAPPDATA\Vanta Voice"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Vanta Voice.lnk"
  Delete "$DESKTOP\Vanta Voice.lnk"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Vanta Voice"
  DeleteRegKey HKCU "Software\Vanta Voice"
  DeleteRegKey HKCU "${UNKEY}"
  ; Sounds and recordings belong to the user and are only removed on request.
  MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "Also delete your Vanta Voice settings and soundboard copies? Recordings are kept either way.$\r$\n$\r$\nThe VB-CABLE driver is a separate program and stays. You can remove it in Windows Settings." /SD IDNO IDNO keep
    RMDir /r "$APPDATA\Vanta Voice"
  keep:
SectionEnd
