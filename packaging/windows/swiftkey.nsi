# Bản cài Windows của Swiftkey (bê `pix/packaging/windows/pix.nsi`). Dựng bằng `packaging/windows/build-installer.ps1`, không gọi
# tay: script truyền VERSION, VERSION4, STAGE, ICON, OUTFILE qua /D và đọc tệp này với /INPUTCHARSET UTF8.
#
# Cài THEO NGƯỜI DÙNG, không cần admin (HKCU, `%LOCALAPPDATA%\Programs\Swiftkey`). Hai exe cạnh nhau: `swiftkey.exe` (khay + bộ
# gõ) bật `swiftkey-ui.exe` (cửa sổ cài đặt). Cài đè / gỡ: tự gọi `swiftkey.exe quit` rồi chờ exe được nhả; cửa sổ cài đặt còn
# mở thì hỏi đóng, cài im lặng thì dừng mã 2. Mở cùng Windows (khoá `Run`) do app ghi, gỡ cài xoá.

Unicode true
SetCompressor /SOLID lzma
ManifestDPIAware true
RequestExecutionLevel user

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "Sections.nsh"
!include "FileFunc.nsh"
!include "x64.nsh"

!define APP_NAME "Swiftkey"
; D-21: nhà phát hành, trang chủ chung mọi app.
!define PUBLISHER "Sandtechs"
!define HOMEPAGE "https://sandtechs.com"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Swiftkey"
!define UNINST_EXE "uninstall.exe"
!define START_LINK "$SMPROGRAMS\Swiftkey.lnk"
!define DESKTOP_LINK "$DESKTOP\Swiftkey.lnk"
# 250 ms mỗi lượt: chờ tối đa 5 s.
!define LOCK_ROUNDS 20

Name "${APP_NAME}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\Swiftkey"
InstallDirRegKey HKCU "${UNINST_KEY}" "InstallLocation"
BrandingText "Swiftkey ${VERSION}"

VIProductVersion "${VERSION4}"
VIAddVersionKey /LANG=0 "ProductName" "Swiftkey"
VIAddVersionKey /LANG=0 "CompanyName" "${PUBLISHER}"
VIAddVersionKey /LANG=0 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=0 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=0 "FileDescription" "Swiftkey setup"
VIAddVersionKey /LANG=0 "LegalCopyright" "Copyright © 2026 Sandtechs"

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_ABORTWARNING
!define MUI_COMPONENTSPAGE_NODESC
!define MUI_FINISHPAGE_RUN "$INSTDIR\swiftkey.exe"
!define MUI_FINISHPAGE_RUN_TEXT "$(run_swiftkey)"

!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

# Ngôn ngữ đầu là mặc định khi máy không dùng ngôn ngữ nào trong danh sách.
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Vietnamese"

LangString run_swiftkey ${LANG_ENGLISH} "Open Swiftkey"
LangString run_swiftkey ${LANG_VIETNAMESE} "Mở Swiftkey"
LangString still_running ${LANG_ENGLISH} "Swiftkey is still running. Close its settings window and quit it from the tray icon, then choose Retry."
LangString still_running ${LANG_VIETNAMESE} "Swiftkey vẫn đang chạy. Hãy đóng cửa sổ cài đặt và thoát từ icon ở khay rồi chọn Retry."
LangString remove_data ${LANG_ENGLISH} "Also delete Swiftkey settings and snippets?$\n$\nChoose No to keep them for a later install."
LangString remove_data ${LANG_VIETNAMESE} "Xoá luôn cài đặt và bảng gõ tắt của Swiftkey?$\n$\nChọn No để giữ lại cho lần cài sau."
LangString app_description ${LANG_ENGLISH} "Vietnamese Telex keyboard"
LangString app_description ${LANG_VIETNAMESE} "Bộ gõ tiếng Việt Telex"
LangString sec_app ${LANG_ENGLISH} "Swiftkey (required)"
LangString sec_app ${LANG_VIETNAMESE} "Swiftkey (bắt buộc)"
LangString sec_desktop ${LANG_ENGLISH} "Desktop shortcut"
LangString sec_desktop ${LANG_VIETNAMESE} "Lối tắt trên Desktop"
LangString need_x64 ${LANG_ENGLISH} "Swiftkey needs 64-bit Windows."
LangString need_x64 ${LANG_VIETNAMESE} "Swiftkey cần Windows 64-bit."

# Chờ exe trong thư mục cài được nhả (FileOpen chế độ "a" báo lỗi khi exe đang chạy; tệp đã soát là có nên không tạo mới).
!macro WaitFileFunction PREFIX
Function ${PREFIX}WaitFile
  StrCpy $R0 0
  poll:
    ClearErrors
    FileOpen $R2 $R1 a
    IfErrors locked
    FileClose $R2
    Goto done
  locked:
    IntOp $R0 $R0 + 1
    IntCmp $R0 ${LOCK_ROUNDS} ask
    Sleep 250
    Goto poll
  ask:
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(still_running)" /SD IDCANCEL IDRETRY retry
    SetErrorLevel 2
    Quit
  retry:
    StrCpy $R0 0
    Goto poll
  done:
FunctionEnd
!macroend

!insertmacro WaitFileFunction ""
!insertmacro WaitFileFunction "un."

# `quit` chỉ gửi lệnh qua named pipe của người dùng này; daemon không chạy thì trả lỗi ngay.
!macro StopApp PREFIX
  ${If} ${FileExists} "$INSTDIR\swiftkey.exe"
    nsExec::Exec '"$INSTDIR\swiftkey.exe" quit'
    Pop $0
    StrCpy $R1 "$INSTDIR\swiftkey.exe"
    Call ${PREFIX}WaitFile
  ${EndIf}
  ${If} ${FileExists} "$INSTDIR\swiftkey-ui.exe"
    StrCpy $R1 "$INSTDIR\swiftkey-ui.exe"
    Call ${PREFIX}WaitFile
  ${EndIf}
!macroend

Section "$(sec_app)" SecMain
  SectionIn RO
  SetShellVarContext current
  !insertmacro StopApp ""

  SetOutPath "$INSTDIR"
  File "${STAGE}\swiftkey.exe"
  File "${STAGE}\swiftkey-ui.exe"
  File "${STAGE}\swiftkey.ico"

  # `uninstall.exe` chứng tỏ thư mục này do bộ cài đặt: `/D=` trỏ nhầm chỗ có sẵn `licenses/` của người dùng thì không xoá.
  IfFileExists "$INSTDIR\${UNINST_EXE}" 0 +2
    RMDir /r "$INSTDIR\licenses"
  SetOutPath "$INSTDIR\licenses"
  File /r "${STAGE}\licenses\*"

  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\${UNINST_EXE}"
  CreateShortcut "${START_LINK}" "$INSTDIR\swiftkey.exe" "" "$INSTDIR\swiftkey.ico" 0 SW_SHOWNORMAL "" "$(app_description)"

  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "Swiftkey"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKCU "${UNINST_KEY}" "URLInfoAbout" "${HOMEPAGE}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\swiftkey.ico"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\${UNINST_EXE}"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\${UNINST_EXE}" /S'
  WriteRegStr HKCU "${UNINST_KEY}" "Comments" "$(app_description)"
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
  SectionGetSize ${SecMain} $0
  WriteRegDWORD HKCU "${UNINST_KEY}" "EstimatedSize" $0
SectionEnd

Section /o "$(sec_desktop)" SecDesktop
  SetShellVarContext current
  CreateShortcut "${DESKTOP_LINK}" "$INSTDIR\swiftkey.exe" "" "$INSTDIR\swiftkey.ico" 0 SW_SHOWNORMAL "" "$(app_description)"
SectionEnd

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "$(need_x64)" /SD IDOK
    Abort
  ${EndIf}
  SetRegView 64
  # Cài đè: giữ lựa chọn lối tắt Desktop của lần trước.
  SetShellVarContext current
  IfFileExists "${DESKTOP_LINK}" 0 +2
    SectionSetFlags ${SecDesktop} ${SF_SELECTED}
FunctionEnd

Function un.onInit
  SetRegView 64
FunctionEnd

Section "Uninstall"
  SetShellVarContext current
  !insertmacro StopApp "un."

  Delete "${START_LINK}"
  Delete "${DESKTOP_LINK}"
  DeleteRegKey HKCU "${UNINST_KEY}"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "swiftkey"

  Delete "$INSTDIR\swiftkey.exe"
  Delete "$INSTDIR\swiftkey-ui.exe"
  Delete "$INSTDIR\swiftkey.ico"
  RMDir /r "$INSTDIR\licenses"
  Delete "$INSTDIR\${UNINST_EXE}"
  # Không /r: thư mục còn tệp lạ thì để nguyên.
  RMDir "$INSTDIR"

  # Cấu hình + log của người đang gỡ (`swiftkey_core::paths`: Roaming / Local `swiftkey`). Gỡ im lặng thì giữ.
  MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "$(remove_data)" /SD IDNO IDNO keep_data
    RMDir /r "$APPDATA\swiftkey"
    RMDir /r "$LOCALAPPDATA\swiftkey"
  keep_data:
SectionEnd
