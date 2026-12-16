Unicode true
ManifestDPIAware true
; Add in `dpiAwareness` `PerMonitorV2` to manifest for Windows 10 1607+ (note this should not affect lower versions since they should be able to ignore this and pick up `dpiAware` `true` set by `ManifestDPIAware true`)
; Currently undocumented on NSIS's website but is in the Docs folder of source tree, see
; https://github.com/kichik/nsis/blob/5fc0b87b819a9eec006df4967d08e522ddd651c9/Docs/src/attributes.but#L286-L300
; https://github.com/tauri-apps/tauri/pull/10106
ManifestDPIAwareness PerMonitorV2

!if "{{compression}}" == "none"
  SetCompress off
!else
  ; Set the compression algorithm. We default to LZMA.
  SetCompressor /SOLID "{{compression}}"
!endif

; Keep above !include to stay ahead of any plugin command
; see https://github.com/tauri-apps/tauri/pull/15422#discussion_r3289239624
{{#if signed_plugins_path}}
!addplugindir "{{signed_plugins_path}}"
{{/if}}

!include MUI2.nsh
!include FileFunc.nsh
!include x64.nsh
!include WordFunc.nsh
!include "utils.nsh"
!include "FileAssociation.nsh"
!include "Win\COM.nsh"
!include "Win\Propkey.nsh"
!include "StrFunc.nsh"
${StrCase}
${StrLoc}

{{#if installer_hooks}}
!include "{{installer_hooks}}"
{{/if}}

!define WEBVIEW2APPGUID "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"

!define MANUFACTURER "{{manufacturer}}"
!define PRODUCTNAME "{{product_name}}"
!define VERSION "{{version}}"
!define VERSIONWITHBUILD "{{version_with_build}}"
!define HOMEPAGE "{{homepage}}"
!define INSTALLMODE "{{install_mode}}"
!define LICENSE "{{license}}"
!define INSTALLERICON "{{installer_icon}}"
!define SIDEBARIMAGE "{{sidebar_image}}"
!define HEADERIMAGE "{{header_image}}"
!define UNINSTALLERICON "{{uninstaller_icon}}"
!define UNINSTALLERHEADERIMAGE "{{uninstaller_header_image}}"
!define MAINBINARYNAME "{{main_binary_name}}"
!define MAINBINARYSRCPATH "{{main_binary_path}}"
!define BUNDLEID "{{bundle_id}}"
!define COPYRIGHT "{{copyright}}"
!define OUTFILE "{{out_file}}"
!define ARCH "{{arch}}"
!define ADDITIONALPLUGINSPATH "{{additional_plugins_path}}"
!define ALLOWDOWNGRADES "{{allow_downgrades}}"
!define DISPLAYLANGUAGESELECTOR "{{display_language_selector}}"
!define INSTALLWEBVIEW2MODE "{{install_webview2_mode}}"
!define WEBVIEW2INSTALLERARGS "{{webview2_installer_args}}"
!define WEBVIEW2BOOTSTRAPPERPATH "{{webview2_bootstrapper_path}}"
!define WEBVIEW2INSTALLERPATH "{{webview2_installer_path}}"
!define MINIMUMWEBVIEW2VERSION "{{minimum_webview2_version}}"
!define UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCTNAME}"
!define MANUKEY "Software\${MANUFACTURER}"
!define MANUPRODUCTKEY "${MANUKEY}\${PRODUCTNAME}"
!define UNINSTALLERSIGNCOMMAND "{{uninstaller_sign_cmd}}"
!define ESTIMATEDSIZE "{{estimated_size}}"
!define STARTMENUFOLDER "{{start_menu_folder}}"

Var PassiveMode
Var UpdateMode
Var NoShortcutMode
Var WixMode
Var OldMainBinaryName

Name "${PRODUCTNAME}"
BrandingText "${COPYRIGHT}"
OutFile "${OUTFILE}"

; We don't actually use this value as default install path,
; it's just for nsis to append the product name folder in the directory selector
; https://nsis.sourceforge.io/Reference/InstallDir
!define PLACEHOLDER_INSTALL_DIR "placeholder\${PRODUCTNAME}"
InstallDir "${PLACEHOLDER_INSTALL_DIR}"

VIProductVersion "${VERSIONWITHBUILD}"
VIAddVersionKey "ProductName" "${PRODUCTNAME}"
VIAddVersionKey "FileDescription" "${PRODUCTNAME}"
VIAddVersionKey "LegalCopyright" "${COPYRIGHT}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"

# additional plugins
!addplugindir "${ADDITIONALPLUGINSPATH}"

; Uninstaller signing command
!if "${UNINSTALLERSIGNCOMMAND}" != ""
  !uninstfinalize '${UNINSTALLERSIGNCOMMAND}'
!endif

; Handle install mode, `perUser`, `perMachine` or `both`
!if "${INSTALLMODE}" == "perMachine"
  RequestExecutionLevel admin
!endif

!if "${INSTALLMODE}" == "currentUser"
  RequestExecutionLevel user
!endif

!if "${INSTALLMODE}" == "both"
  !define MULTIUSER_MUI
  !define MULTIUSER_INSTALLMODE_INSTDIR "${PRODUCTNAME}"
  !define MULTIUSER_INSTALLMODE_COMMANDLINE
  !if "${ARCH}" == "x64"
    !define MULTIUSER_USE_PROGRAMFILES64
  !else if "${ARCH}" == "arm64"
    !define MULTIUSER_USE_PROGRAMFILES64
  !endif
  !define MULTIUSER_INSTALLMODE_DEFAULT_REGISTRY_KEY "${UNINSTKEY}"
  !define MULTIUSER_INSTALLMODE_DEFAULT_REGISTRY_VALUENAME "CurrentUser"
  !define MULTIUSER_INSTALLMODEPAGE_SHOWUSERNAME
  !define MULTIUSER_INSTALLMODE_FUNCTION RestorePreviousInstallLocation
  !define MULTIUSER_EXECUTIONLEVEL Highest
  !include MultiUser.nsh
!endif

; Installer icon
!if "${INSTALLERICON}" != ""
  !define MUI_ICON "${INSTALLERICON}"
!endif

; Installer sidebar image
!if "${SIDEBARIMAGE}" != ""
  !define MUI_WELCOMEFINISHPAGE_BITMAP "${SIDEBARIMAGE}"
!endif

; Enable header images for installer and uninstaller pages when either image is configured.
!if "${HEADERIMAGE}" != ""
  !define MUI_HEADERIMAGE
!else if "${UNINSTALLERHEADERIMAGE}" != ""
  !define MUI_HEADERIMAGE
!endif

; Installer header image
!if "${HEADERIMAGE}" != ""
  !define MUI_HEADERIMAGE_BITMAP "${HEADERIMAGE}"
!endif

; Uninstaller header image
!if "${UNINSTALLERHEADERIMAGE}" != ""
  !define MUI_HEADERIMAGE_UNBITMAP "${UNINSTALLERHEADERIMAGE}"
!endif

; Uninstaller icon
!if "${UNINSTALLERICON}" != ""
  !define MUI_UNICON "${UNINSTALLERICON}"
!endif

; Define registry key to store installer language
!define MUI_LANGDLL_REGISTRY_ROOT "HKCU"
!define MUI_LANGDLL_REGISTRY_KEY "${MANUPRODUCTKEY}"
!define MUI_LANGDLL_REGISTRY_VALUENAME "Installer Language"

; Installer pages — branded single-window UI (replaces stock MUI wizard pages)
; States: welcome / already-installed / progress / finish — one window, bitmap-driven.

; language ids are only defined after MUI_LANGUAGE insertion (later in file);
; shadow them with the stable Windows LANGID values so compile order doesn't matter
!ifndef LANG_RUSSIAN
  !define LANG_RUSSIAN 1049
!endif
!ifndef LANG_BELARUSIAN
  !define LANG_BELARUSIAN 1059
!endif
!ifndef LANG_ENGLISH
  !define LANG_ENGLISH 1033
!endif

!ifndef SS_CENTER
  !define SS_CENTER 0x1
!endif
!ifndef SS_NOTIFY
  !define SS_NOTIFY 0x100
!endif

Var BrandState        ; -2 clean install, 0 same version, 1 upgrade, -1 downgrade
Var ExistingVersion   ; DisplayVersion of existing install (or "?")
Var WixUninstallKey   ; registry key of MSI install (when WixMode=1)
Var BrandDialog
Var BrandBg
Var BrandBgH
Var BrandBtn
Var BrandBtnImg
Var BrandBtnImgDone
Var BrandLink1
Var BrandLbl1
Var BrandTargetW
Var BrandTargetH
Var BrandBgDone
Var BrandPageKind     ; 0 none, 1 welcome, 2 finish, 3 instfiles
Var BrandBgPath
Var BrandBtnPath
Var BrandChecked
Var BrandProgBar      ; native instfiles progress bar hwnd
Var BrandPct          ; percent mirror label hwnd
Var BrandStage
Var BrandStageText
Var BrandFontS
Var BrandFontL
Var BrandRgnDone
Var BrandChromeDone
Var BrandTxtA
Var BrandTxtB
Var BrandTxtC
Var BrandTxtD
Var BrandTxtE
Var BrandTxtF
Var BrandSrcBmp
Var BrandLastSig
Var BrandLink2
Var BrandAutostart
Var BrandActD
Var BrandActF
Var BrandMouseDown
Var BrandBusy
Var BrandTxtG
Var BrandEFlags
Var BrandLang
Var BrandChips
Var BrandActLang
Var BrandNewLang
Var BrandBoxD
Var BrandBoxF
Var BrandDX
Var BrandDW
Var BrandDFlags
Var BrandAlpha
Var BrandPctMax
Var BrandAdvanced     ; auto-advance-to-finish latch

!define BRAND_UI_ASSETS "${__FILEDIR__}\..\..\..\..\src-tauri\installer\ui"
!define BRAND_SWP_NOZORDER 0x4
!define BRAND_SWP_NOMOVE 0x2
!define BRAND_SWP_NOSIZE 0x1

!macro BRAND_ZTOP ctl
  System::Call "user32::SetWindowPos(p ${ctl}, p 0, i 0, i 0, i 0, i 0, i ${BRAND_SWP_NOMOVE}|${BRAND_SWP_NOSIZE})"
!macroend

; ---------- detection of existing installation (stock logic lifted out of PageReinstall) ----------
!include "${__FILEDIR__}\..\..\..\..\src-tauri\installer\brand-assets.nsh"
Var BrandScale

!define TXT_verA_ru "Установлена"
!define TXT_verA_en "Installed"
!define TXT_verA_be "Усталявана"
!define TXT_verB_ru "будет"
!define TXT_verB_en "will be"
!define TXT_verB_be "будзе"
!define TXT_changeFolder_ru "Изменить папку"
!define TXT_changeFolder_en "Change folder"
!define TXT_changeFolder_be "Змяніць папку"
!define TXT_uninstallInstead_ru "Удалить вместо этого"
!define TXT_uninstallInstead_en "Uninstall instead"
!define TXT_uninstallInstead_be "Выдаліць замест гэтага"
!define TXT_chooseFolder_ru "Выберите папку установки"
!define TXT_chooseFolder_en "Choose install folder"
!define TXT_chooseFolder_be "Абярыце папку ўстаноўкі"
!define TXT_folderLabel_ru "Папка:"
!define TXT_folderLabel_en "Folder:"
!define TXT_folderLabel_be "Папка:"
!define TXT_autostart_ru "Запускать при старте Windows"
!define TXT_autostart_en "Start with Windows"
!define TXT_autostart_be "Запускаць пры старце Windows"
!define TXT_stageFiles_ru "Копируем файлы…"
!define TXT_stageFiles_en "Copying files…"
!define TXT_stageFiles_be "Капіруем файлы…"
!define TXT_stageRegister_ru "Регистрируем приложение…"
!define TXT_stageRegister_en "Registering the app…"
!define TXT_stageRegister_be "Рэгіструем праграму…"
!define TXT_stageShortcuts_ru "Создаём ярлыки…"
!define TXT_stageShortcuts_en "Creating shortcuts…"
!define TXT_stageShortcuts_be "Ствараем ярлыкі…"
!define TXT_stageDone_ru "Завершаем…"
!define TXT_stageDone_en "Finishing up…"
!define TXT_stageDone_be "Завяршаем…"
!define TXT_stageRemove_ru "Удаляем файлы…"
!define TXT_stageRemove_en "Removing files…"
!define TXT_stageRemove_be "Выдаляем файлы…"
!define TXT_desktop_ru "Ярлык на рабочем столе"
!define TXT_desktop_en "Desktop shortcut"
!define TXT_desktop_be "Ярлык на працоўным стале"
!define TXT_delData_ru "Удалить данные приложения"
!define TXT_delData_en "Delete app data"
!define TXT_delData_be "Выдаліць даныя праграмы"

!define TXT_tip1_ru "Доходы, расходы и переводы в разных валютах"
!define TXT_tip1_en "Income, expenses and transfers in any currency"
!define TXT_tip1_be "Даходы, выдаткі і пераводы ў розных валютах"
!define TXT_tip2_ru "Курсы НБРБ и БСБ — всегда под рукой"
!define TXT_tip2_en "NBRB and BSB exchange rates at hand"
!define TXT_tip2_be "Курсы НБРБ і БСБ — заўсёды пад рукой"
!define TXT_tip3_ru "Telegram-бот: записывайте расходы с телефона"
!define TXT_tip3_en "Telegram bot: log expenses from your phone"
!define TXT_tip3_be "Telegram-бот: запісвайце выдаткі з тэлефона"
!define TXT_tip4_ru "Данные зашифрованы и хранятся только у вас"
!define TXT_tip4_en "Your data is encrypted and stays with you"
!define TXT_tip4_be "Даныя зашыфраваны і захоўваюцца толькі ў вас"
!define TXT_winTitle_ru "Установка Финансы"
!define TXT_winTitle_en "Finance Setup"
!define TXT_winTitle_be "Усталёўка Фінансы"
!define TXT_whatsnew_ru "Что нового:"
!define TXT_whatsnew_en "What's new:"
!define TXT_whatsnew_be "Што новага:"
; runtime-switchable strings (NSIS LangString cannot change language after startup)
!macro BRAND_TXT VAR KEY
  ${If} $BrandLang == "ru"
    StrCpy ${VAR} "${TXT_${KEY}_ru}"
  ${ElseIf} $BrandLang == "be"
    StrCpy ${VAR} "${TXT_${KEY}_be}"
  ${Else}
    StrCpy ${VAR} "${TXT_${KEY}_en}"
  ${EndIf}
!macroend

!macro BRAND_PICK_SCALE PFX
  Function ${PFX}BrandPickScale
    System::Call "user32::GetDpiForSystem() i .r0"
    ${If} $0 < 110
      StrCpy $BrandScale 100
    ${ElseIf} $0 < 135
      StrCpy $BrandScale 125
    ${ElseIf} $0 < 168
      StrCpy $BrandScale 150
    ${Else}
      StrCpy $BrandScale 200
    ${EndIf}
    ${If} $LANGUAGE == ${LANG_RUSSIAN}
      StrCpy $BrandLang "ru"
    ${ElseIf} $LANGUAGE == ${LANG_BELARUSIAN}
      StrCpy $BrandLang "be"
    ${Else}
      StrCpy $BrandLang "en"
    ${EndIf}
  FunctionEnd
!macroend
!insertmacro BRAND_PICK_SCALE ""
!insertmacro BRAND_PICK_SCALE "un."

Function DetectExistingInstall
  StrCpy $BrandState -2
  StrCpy $WixMode 0

  ; WiX installation detection (verbatim from stock)
  StrCpy $0 0
  brand_wix_loop:
    EnumRegKey $1 HKLM "SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall" $0
    StrCmp $1 "" brand_wix_loop_done
    IntOp $0 $0 + 1
    ReadRegStr $R0 HKLM "SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\$1" "DisplayName"
    ReadRegStr $R1 HKLM "SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\$1" "Publisher"
    StrCmp "$R0$R1" "${PRODUCTNAME}${MANUFACTURER}" 0 brand_wix_loop
    ReadRegStr $R0 HKLM "SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\$1" "UninstallString"
    ${StrCase} $R1 $R0 "L"
    ${StrLoc} $R0 $R1 "msiexec" ">"
    StrCmp $R0 0 0 brand_wix_loop_done
    StrCpy $WixMode 1
    StrCpy $WixUninstallKey "SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\$1"
    Goto brand_compare
  brand_wix_loop_done:

  ; NSIS installation detection
  ReadRegStr $R0 SHCTX "${UNINSTKEY}" ""
  ReadRegStr $R1 SHCTX "${UNINSTKEY}" "UninstallString"
  ${If} "$R0$R1" == ""
    Return  ; clean install
  ${EndIf}

  brand_compare:
  ${If} $WixMode = 1
    ReadRegStr $R0 HKLM "$WixUninstallKey" "DisplayVersion"
  ${Else}
    ReadRegStr $R0 SHCTX "${UNINSTKEY}" "DisplayVersion"
  ${EndIf}
  StrCpy $ExistingVersion $R0
  ${IfThen} $R0 == "" ${|} StrCpy $ExistingVersion "?" ${|}

  nsis_tauri_utils::SemverCompare "${VERSION}" $R0
  Pop $R0
  StrCpy $BrandState $R0   ; 0 same, 1 upgrade (we are newer), -1 downgrade
FunctionEnd

; ---------- master layout tick: window geometry + chrome hiding, continuously ----------
!macro BRAND_DRAWSLOT TXT X Y W H FONT COLOR FLAGS
  ${If} ${TXT} != ""
    IntOp $7 ${X} * $BrandTargetW
    IntOp $7 $7 / 500
    IntOp $8 ${Y} * $BrandTargetH
    IntOp $8 $8 / 360
    IntOp $0 ${W} * $BrandTargetW
    IntOp $0 $0 / 500
    IntOp $0 $7 + $0
    IntOp $9 ${H} * $BrandTargetH
    IntOp $9 $9 / 360
    IntOp $9 $8 + $9
    System::Call 'gdi32::SelectObject(p r2, p ${FONT})'
    System::Call 'gdi32::SetTextColor(p r2, i ${COLOR})'
    System::Call '*(i r7, i r8, i r0, i r9) p .R0'
    System::Call 'user32::DrawTextW(p r2, w "${TXT}", i -1, p R0, i ${FLAGS})'
    System::Free $R0
  ${EndIf}
!macroend

!macro BRAND_DRAWBOX STATE Y
  ${If} ${STATE} != ""
    IntOp $0 14 * $BrandScale
    IntOp $0 $0 / 100
    IntOp $7 $BrandDX - 24
    IntOp $7 $7 * $BrandTargetW
    IntOp $7 $7 / 500
    IntOp $8 ${Y} * $BrandTargetH
    IntOp $8 $8 / 360
    IntOp $9 20 * $BrandTargetH
    IntOp $9 $9 / 360
    IntOp $9 $9 - $0
    IntOp $9 $9 / 2
    IntOp $8 $8 + $9
    IntOp $9 $7 + $0
    IntOp $R0 $8 + $0
    IntOp $R1 2 * $BrandScale
    IntOp $R1 $R1 / 100
    ${If} $R1 < 1
      StrCpy $R1 1
    ${EndIf}
    IntOp $R6 $0 / 3
    System::Call 'gdi32::CreatePen(i 0, i R1, i 0xFFFFFF) p .R2'
    ${If} ${STATE} = 1
      System::Call 'gdi32::CreateSolidBrush(i 0xFFFFFF) p .R3'
    ${Else}
      System::Call 'gdi32::GetStockObject(i 5) p .R3'
    ${EndIf}
    System::Call 'gdi32::SelectObject(p r2, p R2) p .R4'
    System::Call 'gdi32::SelectObject(p r2, p R3) p .R5'
    System::Call 'gdi32::RoundRect(p r2, i r7, i r8, i r9, i R0, i R6, i R6)'
    ${If} ${STATE} = 1
      System::Call 'gdi32::SelectObject(p r2, p $BrandFontS)'
      System::Call 'gdi32::SetTextColor(p r2, i 0x577804)'
      System::Call '*(i r7, i r8, i r9, i R0) p .R6'
      System::Call 'user32::DrawTextW(p r2, w "✓", i -1, p R6, i 0x25)'
      System::Free $R6
    ${EndIf}
    System::Call 'gdi32::SelectObject(p r2, p R4)'
    System::Call 'gdi32::SelectObject(p r2, p R5)'
    System::Call 'gdi32::DeleteObject(p R2)'
    ${If} ${STATE} = 1
      System::Call 'gdi32::DeleteObject(p R3)'
    ${EndIf}
  ${EndIf}
!macroend

!macro BRAND_DRAWCHIP IDX X CODE
  IntOp $7 ${X} * $BrandTargetW
  IntOp $7 $7 / 500
  IntOp $8 8 * $BrandTargetH
  IntOp $8 $8 / 360
  IntOp $9 30 * $BrandTargetW
  IntOp $9 $9 / 500
  IntOp $9 $7 + $9
  IntOp $R0 20 * $BrandTargetH
  IntOp $R0 $R0 / 360
  IntOp $R0 $8 + $R0
  System::Call 'gdi32::SelectObject(p r2, p $BrandFontS)'
  ${If} $BrandLang == "${CODE}"
    IntOp $R6 $9 - $7
    IntOp $R7 $R0 - $8
    IntOp $R4 $R6 * 4
    IntOp $R5 $R7 * 4
    System::Call 'gdi32::CreateCompatibleDC(p r1) p .R1'
    System::Call 'gdi32::CreateCompatibleBitmap(p r1, i R4, i R5) p .R2'
    System::Call 'gdi32::SelectObject(p R1, p R2) p .R3'
    System::Call 'gdi32::StretchBlt(p R1, i 0, i 0, i R4, i R5, p r2, i r7, i r8, i R6, i R7, i 0xCC0020)'
    System::Call 'gdi32::GetStockObject(i 8) p .s'
    System::Call 'gdi32::SelectObject(p R1, p s)'
    System::Call 'gdi32::GetStockObject(i 0) p .s'
    System::Call 'gdi32::SelectObject(p R1, p s)'
    System::Call 'gdi32::RoundRect(p R1, i 0, i 0, i R4, i R5, i R5, i R5)'
    System::Call 'gdi32::SetStretchBltMode(p r2, i 4)'
    System::Call 'gdi32::SetBrushOrgEx(p r2, i 0, i 0, p 0)'
    System::Call 'gdi32::StretchBlt(p r2, i r7, i r8, i R6, i R7, p R1, i 0, i 0, i R4, i R5, i 0xCC0020)'
    System::Call 'gdi32::SelectObject(p R1, p R3)'
    System::Call 'gdi32::DeleteObject(p R2)'
    System::Call 'gdi32::DeleteDC(p R1)'
    System::Call 'gdi32::SetTextColor(p r2, i 0x577804)'
  ${Else}
    System::Call 'gdi32::SetTextColor(p r2, i 0xF6FFE8)'
  ${EndIf}
  System::Call '*(i r7, i r8, i r9, i R0) p .R6'
  System::Call 'user32::DrawTextW(p r2, w "${CODE}", i -1, p R6, i 0x25)'
  System::Free $R6
!macroend

!macro BRAND_PAINT PFX
Function ${PFX}BrandPaint
  Push $0
  Push $1
  Push $2
  Push $3
  Push $4
  Push $5
  Push $6
  Push $7
  Push $8
  Push $9
  Push $R0
  Push $R1
  Push $R2
  Push $R3
  Push $R4
  Push $R5
  Push $R6
  Push $R7
  IntCmp $BrandBg 0 brand_paint_done
  IntCmp $BrandTargetW 0 brand_paint_done

  ${If} $BrandFontS == ""
    IntOp $0 13 * $BrandScale
    IntOp $0 $0 / 100
    IntOp $0 0 - $0
    System::Call 'gdi32::CreateFont(i r0, i 0, i 0, i 0, i 400, i 0, i 0, i 0, i 1, i 0, i 0, i 4, i 0, t "Segoe UI") p .s'
    Pop $BrandFontS
    IntOp $0 30 * $BrandScale
    IntOp $0 $0 / 100
    IntOp $0 0 - $0
    System::Call 'gdi32::CreateFont(i r0, i 0, i 0, i 0, i 700, i 0, i 0, i 0, i 1, i 0, i 0, i 4, i 0, t "Segoe UI") p .s'
    Pop $BrandFontL
  ${EndIf}
  ${If} $BrandSrcBmp == ""
  ${OrIf} $BrandSrcBmp == 0
    System::Call 'user32::LoadImage(p 0, t "$BrandBgPath", i 0, i $BrandTargetW, i $BrandTargetH, i 0x10) p .s'
    Pop $BrandSrcBmp
  ${EndIf}

  System::Call 'user32::GetDC(p 0) p .r1'
  System::Call 'gdi32::CreateCompatibleDC(p r1) p .r2'
  System::Call 'gdi32::CreateCompatibleDC(p r1) p .r3'
  System::Call 'gdi32::CreateCompatibleBitmap(p r1, i $BrandTargetW, i $BrandTargetH) p .r4'
  System::Call 'gdi32::SelectObject(p r2, p r4) p .r5'
  System::Call 'gdi32::SelectObject(p r3, p $BrandSrcBmp) p .r6'
  System::Call 'gdi32::BitBlt(p r2, i 0, i 0, i $BrandTargetW, i $BrandTargetH, p r3, i 0, i 0, i 0xCC0020)'
  System::Call 'gdi32::SetBkMode(p r2, i 1)'

  ${If} $BrandChips = 1
    !insertmacro BRAND_DRAWCHIP 0 384 RU
    !insertmacro BRAND_DRAWCHIP 1 418 EN
    !insertmacro BRAND_DRAWCHIP 2 452 BE
  ${EndIf}
  !insertmacro BRAND_DRAWBOX $BrandBoxD 289
  !insertmacro BRAND_DRAWBOX $BrandBoxF 312

  ; DT_CENTER|DT_VCENTER|DT_SINGLELINE = 0x25; +DT_END_ELLIPSIS|DT_PATH_ELLIPSIS = 0x4000|0x8000
  !insertmacro BRAND_DRAWSLOT $BrandTxtA 40 168 420 18 $BrandFontS 0xF6FFE8 0x25
  !insertmacro BRAND_DRAWSLOT $BrandTxtB 50 212 400 20 $BrandFontS 0xF6FFE8 0x25
  !insertmacro BRAND_DRAWSLOT $BrandTxtC 125 264 250 34 $BrandFontL 0xFFFFFF 0x25
  !insertmacro BRAND_DRAWSLOT $BrandTxtD $BrandDX 289 $BrandDW 20 $BrandFontS 0xFFFFFF $BrandDFlags
  !insertmacro BRAND_DRAWSLOT $BrandTxtE 40 270 420 16 $BrandFontS 0xE0F0D8 $BrandEFlags
  !insertmacro BRAND_DRAWSLOT $BrandTxtG 40 312 420 20 $BrandFontS 0xE0F0D8 0x25
  !insertmacro BRAND_DRAWSLOT $BrandTxtF $BrandDX 312 $BrandDW 20 $BrandFontS 0xFFFFFF $BrandDFlags

  System::Call 'gdi32::SelectObject(p r2, p r5)'
  System::Call 'gdi32::SelectObject(p r3, p r6)'
  SendMessage $BrandBg 0x172 0 $4 $8
  ${If} $8 P<> 0
    System::Call 'gdi32::DeleteObject(p r8)'
  ${EndIf}
  System::Call 'gdi32::DeleteDC(p r2)'
  System::Call 'gdi32::DeleteDC(p r3)'
  System::Call 'user32::ReleaseDC(p 0, p r1)'

  brand_paint_done:
  Pop $R7
  Pop $R6
  Pop $R5
  Pop $R4
  Pop $R3
  Pop $R2
  Pop $R1
  Pop $R0
  Pop $9
  Pop $8
  Pop $7
  Pop $6
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd
!macroend
!insertmacro BRAND_PAINT ""
!insertmacro BRAND_PAINT "un."

!macro BRAND_TICK PFX
Function ${PFX}BrandMasterTick
  ; measure wizard client
  System::Alloc 16
  Pop $0
  System::Call "user32::GetClientRect(p $HWNDPARENT, p $0)"
  System::Call "*$0(i, i, i .r3, i .r4)"
  System::Free $0
  IntOp $R2 $3 + 0
  IntOp $R3 $4 + 0
  IntCmp $R2 0 brand_tick_done

  ; one-time native chrome: emerald caption, rounded corners, dark buttons (Windows 11; ignored on 10)
  ${If} $BrandChromeDone <> 1
    StrCpy $BrandChromeDone 1
    System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 20, *i 1, i 4)'
    System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 33, *i 2, i 4)'
    System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 34, *i 0x577804, i 4)'
    System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 35, *i 0x577804, i 4)'
    System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 36, *i 0xFFFFFF, i 4)'
  ${EndIf}

  ; fade-in of the first screen
  ${If} $BrandAlpha != ""
  ${AndIf} $BrandAlpha >= 0
  ${AndIf} $BrandAlpha < 255
    IntOp $BrandAlpha $BrandAlpha + 17
    System::Call "user32::SetLayeredWindowAttributes(p $HWNDPARENT, i 0, i $BrandAlpha, i 2)"
    ${If} $BrandAlpha >= 255
      System::Call "user32::GetWindowLong(p $HWNDPARENT, i -20) i .r1"
      IntOp $1 $1 & 0xFFFF7FFF
      System::Call "user32::SetWindowLong(p $HWNDPARENT, i -20, i r1)"
      StrCpy $BrandAlpha -1
    ${EndIf}
  ${EndIf}

  ; latch targets once — scale from ORIGINAL client width (base 497 at 96dpi)
  IntCmp $BrandTargetW 0 brand_latch brand_havelatch brand_havelatch
  brand_latch:
  IntOp $R8 $R2 * 1000
  IntOp $R8 $R8 / 497
  IntOp $R9 500 * $R8
  IntOp $R9 $R9 / 1000
  IntOp $BrandTargetW $R9 + 0
  IntOp $1 360 * $R8
  IntOp $1 $1 / 1000
  IntOp $BrandTargetH $1 + 0
  brand_havelatch:

  ; resize wizard when client differs from target
  IntCmp $R2 $BrandTargetW brand_chk_h
    Goto brand_resize
  brand_chk_h:
  IntCmp $R3 $BrandTargetH brand_noresize
  brand_resize:
  System::Alloc 16
  Pop $0
  System::Call "*$0(i 0, i 0, i $BrandTargetW, i $BrandTargetH)"
  System::Call "user32::GetWindowLong(p $HWNDPARENT, i -16)i .r2"
  System::Call "user32::GetWindowLong(p $HWNDPARENT, i -20)i .r3"
  System::Call "user32::AdjustWindowRectEx(p $0, i $2, i 0, i $3)"
  System::Call "*$0(i .r4, i .r5, i .r6, i .r7)"
  System::Free $0
  IntOp $2 $6 - $4
  IntOp $3 $7 - $5
  System::Call "user32::SetWindowPos(p $HWNDPARENT, i 0, i 0, i 0, i $2, i $3, i ${BRAND_SWP_NOMOVE}|${BRAND_SWP_NOZORDER}|0x10)"
  brand_noresize:

  ; hide wizard chrome (all children except the active page dialog)
  System::Call "user32::GetWindow(p $HWNDPARENT, i 5)p .r1"
  brand_hide_loop:
    IntCmp $1 0 brand_hide_done
    IntCmp $1 $BrandDialog brand_hide_next
    ShowWindow $1 ${SW_HIDE}
    brand_hide_next:
    System::Call "user32::GetWindow(p $1, i 2)p .r1"
    Goto brand_hide_loop
  brand_hide_done:

  IntCmp $BrandDialog 0 brand_tick_done

  ; page covers full client (+2 oversize)
  IntOp $2 $BrandTargetW + 2
  IntOp $3 $BrandTargetH + 2
  System::Call "user32::MoveWindow(p $BrandDialog, i 0, i 0, i $2, i $3, i 1)"
  System::Call "user32::MoveWindow(p $BrandBg, i 0, i 0, i $BrandTargetW, i $BrandTargetH, i 1)"

  ; re-stretch bg once converged (bitmap size is fixed at load time)
  ${If} $R2 == $BrandTargetW
  ${AndIf} $R3 == $BrandTargetH
  ${AndIf} $BrandBgDone == 0
    IntOp $BrandBgDone 1 + 0
    ${NSD_SetStretchedImage} $BrandBg $BrandBgPath $BrandBgH
    ${If} $BrandSrcBmp != ""
    ${AndIf} $BrandSrcBmp != 0
      System::Call 'gdi32::DeleteObject(p $BrandSrcBmp)'
    ${EndIf}
    StrCpy $BrandSrcBmp 0
    StrCpy $BrandLastSig ""
  ${EndIf}

  ; main button at logical (175,228) 150x36 scaled
  IntCmp $BrandBtn 0 brand_pos_link
  IntOp $2 150 * $BrandTargetW
  IntOp $2 $2 / 500
  IntOp $3 36 * $BrandTargetH
  IntOp $3 $3 / 360
  IntOp $4 175 * $BrandTargetW
  IntOp $4 $4 / 500
  IntOp $5 228 * $BrandTargetH
  IntOp $5 $5 / 360
  System::Call "user32::MoveWindow(p $BrandBtn, i $4, i $5, i $2, i $3, i 1)"
  !insertmacro BRAND_ZTOP $BrandBtn

  ; reload button image scaled to final control size once converged
  ${If} $R2 == $BrandTargetW
  ${AndIf} $BrandBtnImgDone == 0
    IntOp $BrandBtnImgDone 1 + 0
    StrCpy $0 $BrandBtnPath
    System::Call "user32::LoadImage(p 0, t r0, i ${IMAGE_BITMAP}, i $2, i $3, i ${LR_LOADFROMFILE})p .s"
    Pop $1
    ${If} $1 P<> 0
      SendMessage $BrandBtn ${BM_SETIMAGE} ${IMAGE_BITMAP} $1
    ${EndIf}
  ${EndIf}

  brand_pos_link:
  ; link / checkbox hit areas: (110,289 280x20) and (110,312 280x20)
  IntCmp $BrandLink1 0 brand_pos_link2
  IntOp $2 280 * $BrandTargetW
  IntOp $2 $2 / 500
  IntOp $3 20 * $BrandTargetH
  IntOp $3 $3 / 360
  IntOp $4 110 * $BrandTargetW
  IntOp $4 $4 / 500
  IntOp $5 289 * $BrandTargetH
  IntOp $5 $5 / 360
  System::Call "user32::MoveWindow(p $BrandLink1, i $4, i $5, i $2, i $3, i 1)"
  !insertmacro BRAND_ZTOP $BrandLink1

  brand_pos_link2:
  IntCmp $BrandLink2 0 brand_pos_prog
  IntOp $5 312 * $BrandTargetH
  IntOp $5 $5 / 360
  System::Call "user32::MoveWindow(p $BrandLink2, i $4, i $5, i $2, i $3, i 1)"
  !insertmacro BRAND_ZTOP $BrandLink2

  brand_pos_prog:
  ; instfiles: bar (125,248 250x10) with rounded ends; text is painted into the background
  IntCmp $BrandProgBar 0 brand_autoadv
  IntOp $2 250 * $BrandTargetW
  IntOp $2 $2 / 500
  IntOp $3 10 * $BrandTargetH
  IntOp $3 $3 / 360
  IntOp $4 125 * $BrandTargetW
  IntOp $4 $4 / 500
  IntOp $5 248 * $BrandTargetH
  IntOp $5 $5 / 360
  System::Call "user32::MoveWindow(p $BrandProgBar, i $4, i $5, i $2, i $3, i 1)"
  !insertmacro BRAND_ZTOP $BrandProgBar
  ${If} $BrandBgDone == 1
  ${AndIf} $BrandRgnDone == 0
    IntOp $BrandRgnDone 1 + 0
    IntOp $6 $2 + 1
    IntOp $7 $3 + 1
    System::Call 'gdi32::CreateRoundRectRgn(i 0, i 0, i r6, i r7, i r7, i r7) p .r6'
    System::Call 'user32::SetWindowRgn(p $BrandProgBar, p r6, i 1)'
  ${EndIf}
  SendMessage $BrandProgBar 0x407 0 0 $2
  SendMessage $BrandProgBar ${PBM_GETPOS} 0 0 $1
  ${If} $2 > 0
    IntOp $1 $1 * 100
    IntOp $1 $1 / $2
    ${If} $1 > 100
      StrCpy $1 100
    ${EndIf}
    ${If} $1 > $BrandPctMax
      StrCpy $BrandPctMax $1
    ${EndIf}
  ${EndIf}
  StrCpy $BrandTxtB $BrandStageText
  StrCpy $BrandTxtC "$BrandPctMax%"

  brand_autoadv:
  ; auto-advance to finish once sections complete (Next enabled by wizard)
  ${If} $BrandPageKind == 3
  ${AndIf} $BrandAdvanced == 0
    GetDlgItem $0 $HWNDPARENT 1
    System::Call "user32::IsWindowEnabled(p $0) i .r1"
    ${If} $1 <> 0
      IntOp $BrandAdvanced 1 + 0
    ${EndIf}
  ${EndIf}
  ; click polling for painted links/checkboxes and language chips
  StrCpy $0 0
  ${If} $BrandActD != ""
    StrCpy $0 1
  ${EndIf}
  ${If} $BrandChips = 1
    StrCpy $0 1
  ${EndIf}
  ${If} $0 = 1
  ${AndIf} $BrandBusy = 0
    System::Call 'user32::GetAsyncKeyState(i 1) i .r1'
    IntOp $1 $1 & 0x8000
    ${If} $1 = 0
      StrCpy $BrandMouseDown 0
    ${ElseIf} $BrandMouseDown = 0
      StrCpy $BrandMouseDown 1
      System::Alloc 8
      Pop $2
      System::Call 'user32::GetCursorPos(p r2)'
      System::Call 'user32::ScreenToClient(p $HWNDPARENT, p r2)'
      System::Call '*$2(i .r3, i .r4)'
      System::Free $2
      StrCpy $BrandNewLang ""
      IntOp $7 6 * $BrandTargetH
      IntOp $7 $7 / 360
      IntOp $8 30 * $BrandTargetH
      IntOp $8 $8 / 360
      ${If} $BrandChips = 1
      ${AndIf} $4 >= $7
      ${AndIf} $4 < $8
        IntOp $5 382 * $BrandTargetW
        IntOp $5 $5 / 500
        IntOp $6 416 * $BrandTargetW
        IntOp $6 $6 / 500
        IntOp $9 450 * $BrandTargetW
        IntOp $9 $9 / 500
        IntOp $R0 486 * $BrandTargetW
        IntOp $R0 $R0 / 500
        ${If} $3 >= $5
        ${AndIf} $3 < $6
          StrCpy $BrandNewLang ${LANG_RUSSIAN}
        ${ElseIf} $3 >= $6
        ${AndIf} $3 < $9
          StrCpy $BrandNewLang ${LANG_ENGLISH}
        ${ElseIf} $3 >= $9
        ${AndIf} $3 < $R0
          StrCpy $BrandNewLang ${LANG_BELARUSIAN}
        ${EndIf}
      ${EndIf}
      ${If} $BrandNewLang != ""
      ${AndIf} $BrandNewLang != $LANGUAGE
        StrCpy $BrandBusy 1
        Call $BrandActLang
        StrCpy $BrandBusy 0
      ${ElseIf} $BrandNewLang == ""
      ${AndIf} $BrandActD != ""
        IntOp $5 110 * $BrandTargetW
        IntOp $5 $5 / 500
        IntOp $6 390 * $BrandTargetW
        IntOp $6 $6 / 500
        IntOp $7 289 * $BrandTargetH
        IntOp $7 $7 / 360
        IntOp $8 309 * $BrandTargetH
        IntOp $8 $8 / 360
        IntOp $9 312 * $BrandTargetH
        IntOp $9 $9 / 360
        IntOp $R0 332 * $BrandTargetH
        IntOp $R0 $R0 / 360
        ${If} $3 >= $5
        ${AndIf} $3 < $6
          ${If} $4 >= $7
          ${AndIf} $4 < $8
            StrCpy $BrandBusy 1
            Call $BrandActD
            StrCpy $BrandBusy 0
          ${ElseIf} $BrandActF != ""
          ${AndIf} $4 >= $9
          ${AndIf} $4 < $R0
            StrCpy $BrandBusy 1
            Call $BrandActF
            StrCpy $BrandBusy 0
          ${EndIf}
        ${EndIf}
      ${EndIf}
    ${EndIf}
  ${EndIf}

  ; paint dynamic text into the background whenever it changes
  ${If} $BrandBgDone == 1
    StrCpy $0 "$BrandTxtA|$BrandTxtB|$BrandTxtC|$BrandTxtD|$BrandTxtE|$BrandTxtF|$BrandBoxD|$BrandBoxF|$BrandLang|$BrandTxtG"
    ${If} $0 != $BrandLastSig
      StrCpy $BrandLastSig $0
      Call ${PFX}BrandPaint
    ${EndIf}
  ${EndIf}
  brand_tick_done:
FunctionEnd
!macroend
!insertmacro BRAND_TICK ""

; ---------- asset extraction: fixed compile-time paths, runtime name selection ----------
Function BrandExtractAssets
  Call BrandPickScale
  !insertmacro BRAND_EXTRACT_ALL

  ; runtime selection of actual file names by state
  ${If} $BrandState == -2
    StrCpy $0 "welcome"
    StrCpy $2 "install"
  ${ElseIf} $BrandState == 0
    StrCpy $0 "update"
    StrCpy $2 "reinstall"
  ${Else}
    StrCpy $0 "update"
    StrCpy $2 "update"
  ${EndIf}
  StrCpy $BrandBgPath "$PLUGINSDIR\bg-$0.bmp"
  StrCpy $BrandBtnPath "$PLUGINSDIR\btn-$2.bmp"
FunctionEnd

; ---------- page 1: welcome / already-installed ----------
Page custom BrandWelcome

Function BrandWelcome
  ${If} $BrandChromeDone <> 1
    System::Call "user32::GetWindowLong(p $HWNDPARENT, i -20) i .r1"
    IntOp $1 $1 | 0x80000
    System::Call "user32::SetWindowLong(p $HWNDPARENT, i -20, i r1)"
    System::Call "user32::SetLayeredWindowAttributes(p $HWNDPARENT, i 0, i 0, i 2)"
    StrCpy $BrandAlpha 0
  ${EndIf}
  ${If} $PassiveMode = 1
    Abort
  ${EndIf}


  nsDialogs::Create 1044
  Pop $BrandDialog
  ${IfThen} $(^RTL) = 1 ${|} nsDialogs::SetRTL $(^RTL) ${|}
  StrCpy $BrandPageKind 1
  StrCpy $BrandBgDone 0
  StrCpy $BrandBtnImgDone 0
  StrCpy $BrandBtn 0
  StrCpy $BrandLink1 0
  StrCpy $BrandLbl1 0

  ${NSD_CreateBitmap} 0 0 100% 100% ""
  Pop $BrandBg
  ${NSD_SetStretchedImage} $BrandBg $BrandBgPath $BrandBgH

  StrCpy $BrandSrcBmp 0
  StrCpy $BrandLastSig ""
  StrCpy $BrandActD ""
  StrCpy $BrandActF ""
  StrCpy $BrandDX 90
  StrCpy $BrandDW 320
  StrCpy $BrandDFlags 0x25
  StrCpy $BrandBoxD ""
  StrCpy $BrandBoxF ""
  StrCpy $BrandTxtG ""
  StrCpy $BrandEFlags 0x4025
  StrCpy $BrandChips 0
  StrCpy $BrandActLang ""
  StrCpy $BrandMouseDown 1
  StrCpy $BrandBusy 0
  StrCpy $BrandTxtA ""
  StrCpy $BrandTxtB ""
  StrCpy $BrandTxtC ""
  StrCpy $BrandTxtD ""
  StrCpy $BrandTxtE ""
  StrCpy $BrandTxtF ""
  StrCpy $BrandLink2 0
  StrCpy $BrandChips 1
  GetFunctionAddress $BrandActLang BrandLangSwitch
  Call BrandSetTexts

  ; main bitmap button
  nsDialogs::CreateControl BUTTON ${WS_VISIBLE}|${WS_CHILD}|${WS_TABSTOP}|${BS_BITMAP} 0 0 0 10u 10u ""
  Pop $BrandBtn
  ${NSD_OnClick} $BrandBtn BrandInstallClick
  StrCpy $0 $BrandBtnPath
  System::Call "user32::LoadImage(p 0, t r0, i ${IMAGE_BITMAP}, i 0, i 0, i ${LR_LOADFROMFILE})p .s"
  Pop $BrandBtnImg
  SendMessage $BrandBtn ${BM_SETIMAGE} ${IMAGE_BITMAP} $BrandBtnImg
  SendMessage $BrandDialog 0x128 0x10001 0
  SendMessage $HWNDPARENT 0x128 0x10001 0

  ; link: clean install → change folder; installed → uninstall instead
  ${If} $BrandState == -2
  GetFunctionAddress $BrandActD BrandChangeFolder
  ${Else}
  GetFunctionAddress $BrandActD BrandUninstallInstead
  ${EndIf}


  ${NSD_CreateTimer} BrandMasterTick 25

  nsDialogs::Show
FunctionEnd

Function BrandSetTexts
  ${If} $BrandState <> -2
    !insertmacro BRAND_TXT $R0 verA
    !insertmacro BRAND_TXT $R1 verB
    StrCpy $BrandTxtA "$R0 $ExistingVersion → $R1 ${VERSION}"
    !insertmacro BRAND_TXT $BrandTxtD uninstallInstead
    StrCpy $BrandTxtE ""
    ${If} $BrandState = 1
      StrCpy $BrandEFlags 0x8025
      !insertmacro BRAND_TXT $R0 whatsnew
      ${If} $BrandLang == "ru"
        StrCpy $BrandTxtE "$R0 ${TXT_whatsnewText_ru}"
      ${ElseIf} $BrandLang == "be"
        StrCpy $BrandTxtE "$R0 ${TXT_whatsnewText_be}"
      ${Else}
        StrCpy $BrandTxtE "$R0 ${TXT_whatsnewText_en}"
      ${EndIf}
    ${EndIf}
  ${Else}
    StrCpy $BrandTxtA ""
    !insertmacro BRAND_TXT $BrandTxtD changeFolder
    !insertmacro BRAND_TXT $R0 folderLabel
    StrCpy $BrandTxtE "$R0 $INSTDIR"
  ${EndIf}
FunctionEnd

Function BrandLangSwitch
  StrCpy $LANGUAGE $BrandNewLang
  ${If} $BrandNewLang == ${LANG_RUSSIAN}
    System::Call 'user32::SetWindowTextW(p $HWNDPARENT, w "${TXT_winTitle_ru}")'
  ${ElseIf} $BrandNewLang == ${LANG_BELARUSIAN}
    System::Call 'user32::SetWindowTextW(p $HWNDPARENT, w "${TXT_winTitle_be}")'
  ${Else}
    System::Call 'user32::SetWindowTextW(p $HWNDPARENT, w "${TXT_winTitle_en}")'
  ${EndIf}
  Call BrandExtractAssets
  StrCpy $BrandBgDone 0
  StrCpy $BrandBtnImgDone 0
  Call BrandSetTexts
FunctionEnd

Function BrandInstallClick
  SendMessage $HWNDPARENT ${WM_COMMAND} 1 0
FunctionEnd

Function BrandChangeFolder
  !insertmacro BRAND_TXT $R0 chooseFolder
  nsDialogs::SelectFolderDialog "$R0" "$INSTDIR"
  Pop $0
  ${If} $0 != "error"
  ${AndIf} $0 != ""
    StrCpy $INSTDIR $0
    !insertmacro BRAND_TXT $R0 folderLabel
    StrCpy $BrandTxtE "$R0 $INSTDIR"
  ${EndIf}
FunctionEnd

Function BrandUninstallInstead
  ${If} $WixMode = 1
    ReadRegStr $R1 HKLM "$WixUninstallKey" "UninstallString"
  ${Else}
    ReadRegStr $R1 SHCTX "${UNINSTKEY}" "UninstallString"
  ${EndIf}
  ${If} $R1 != ""
    Exec "$R1"
    Quit
  ${EndIf}
FunctionEnd

; 3. Install mode (if it is set to `both`) — kept for template fidelity
!if "${INSTALLMODE}" == "both"
  !define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
  !insertmacro MULTIUSER_PAGE_INSTALLMODE
!endif

; Start menu page — kept for macro machinery (always skipped: no STARTMENUFOLDER configured)
Var AppStartMenuFolder
!if "${STARTMENUFOLDER}" != ""
  !define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
  !define MUI_STARTMENUPAGE_DEFAULTFOLDER "${STARTMENUFOLDER}"
!else
  !define MUI_PAGE_CUSTOMFUNCTION_PRE Skip
!endif
!insertmacro MUI_PAGE_STARTMENU Application $AppStartMenuFolder

; 7. Installation page — stock mechanics, branded skin via show callback
!define MUI_PAGE_CUSTOMFUNCTION_SHOW BrandInstFilesShow
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE BrandInstFilesLeave
!insertmacro MUI_PAGE_INSTFILES

!define SS_BITMAP_STYLE 0x0E

!macro BRAND_RELAYOUT PFX
Function ${PFX}BrandRelayout
  Push $0
  Push $1
  Push $2
  Push $3
  Push $4
  Push $5
  Push $6
  Push $7
  Push $R2
  Push $R3
  Push $R8
  Push $R9
  Call ${PFX}BrandMasterTick
  Pop $R9
  Pop $R8
  Pop $R3
  Pop $R2
  Pop $7
  Pop $6
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd
!macroend
!insertmacro BRAND_RELAYOUT ""

!macro BRAND_STAGE KEY TIP
  !insertmacro BRAND_TXT $BrandStageText ${KEY}
  !insertmacro BRAND_TXT $BrandTxtG ${TIP}
  Call BrandRelayout
!macroend

Function BrandInstFilesLeave
  StrCpy $BrandPageKind 0
FunctionEnd

!macro BRAND_INSTCORE PFX
Function ${PFX}BrandInstFilesCore
  ; locate the instfiles inner dialog and restyle it over the brand bitmap
  FindWindow $BrandDialog "#32770" "" $HWNDPARENT
  StrCpy $BrandPageKind 3
  StrCpy $BrandBgDone 0
  StrCpy $BrandBtnImgDone 0
  StrCpy $BrandAdvanced 0
  StrCpy $BrandBtn 0
  StrCpy $BrandLink1 0
  StrCpy $BrandLbl1 0
  StrCpy $BrandProgBar 0
  StrCpy $BrandPct 0


  ; full-cover bitmap on the page
  System::Call 'user32::CreateWindowEx(i 0, w "STATIC", w "", i ${WS_VISIBLE}|${WS_CHILD}|${SS_BITMAP_STYLE}, i 0, i 0, i 10, i 10, p $BrandDialog, i 0, i 0, i 0) p .s'
  Pop $BrandBg
  ${NSD_SetStretchedImage} $BrandBg $BrandBgPath $BrandBgH

  ; scan page children: hide everything except the progress bar; remember the bar
  System::Call "user32::GetWindow(p $BrandDialog, i 5)p .r1"
  brand_if_scan:
    IntCmp $1 0 brand_if_scan_done
    IntCmp $1 $BrandBg brand_if_next
    ; class check: msctls_progress32?
    System::Alloc 64
    Pop $0
    System::Call "user32::GetClassNameW(p $1, p $0, i 64)"
    System::Call "*$0(&w64 .r2)"
    System::Free $0
    ${If} $2 == "msctls_progress32"
      StrCpy $BrandProgBar $1
    ${Else}
      ShowWindow $1 ${SW_HIDE}
    ${EndIf}
    brand_if_next:
    System::Call "user32::GetWindow(p $1, i 2)p .r1"
    Goto brand_if_scan
  brand_if_scan_done:

  StrCpy $BrandPctMax 0
  StrCpy $BrandTxtG ""
  StrCpy $BrandEFlags 0x4025
  StrCpy $BrandRgnDone 0
  StrCpy $BrandActD ""
  StrCpy $BrandActF ""
  StrCpy $BrandSrcBmp 0
  StrCpy $BrandLastSig ""
  StrCpy $BrandActD ""
  StrCpy $BrandActF ""
  StrCpy $BrandDX 90
  StrCpy $BrandDW 320
  StrCpy $BrandDFlags 0x25
  StrCpy $BrandBoxD ""
  StrCpy $BrandBoxF ""
  StrCpy $BrandTxtG ""
  StrCpy $BrandEFlags 0x4025
  StrCpy $BrandChips 0
  StrCpy $BrandActLang ""
  StrCpy $BrandMouseDown 1
  StrCpy $BrandBusy 0
  StrCpy $BrandTxtA ""
  StrCpy $BrandTxtB ""
  StrCpy $BrandTxtC ""
  StrCpy $BrandTxtD ""
  StrCpy $BrandTxtE ""
  StrCpy $BrandTxtF ""

  ; native bar: flat white fill on a dark emerald track (rounded to a pill in the tick)
  System::Call 'uxtheme::SetWindowTheme(p $BrandProgBar, w "", w "")'
  SendMessage $BrandProgBar 0x409 0 0xFFFFFF
  SendMessage $BrandProgBar 0x2001 0 0x465F06

  Call ${PFX}BrandMasterTick
FunctionEnd
!macroend
!insertmacro BRAND_INSTCORE ""

Function BrandInstFilesShow
  SetAutoClose true
  StrCpy $BrandBgPath "$PLUGINSDIR\bg-progress.bmp"
  Call BrandInstFilesCore
FunctionEnd

; 8. Finish page — branded
Page custom BrandFinish BrandFinishLeave

Function BrandFinish
  ${If} $PassiveMode = 1
    Abort
  ${EndIf}

  StrCpy $BrandBtnPath "$PLUGINSDIR\btn-launch.bmp"
  StrCpy $BrandBgPath "$PLUGINSDIR\bg-finish.bmp"

  nsDialogs::Create 1044
  Pop $BrandDialog
  ${IfThen} $(^RTL) = 1 ${|} nsDialogs::SetRTL $(^RTL) ${|}
  StrCpy $BrandPageKind 2
  StrCpy $BrandBgDone 0
  StrCpy $BrandBtnImgDone 0
  StrCpy $BrandBtn 0
  StrCpy $BrandLink1 0
  StrCpy $BrandLbl1 0
  StrCpy $BrandProgBar 0
  StrCpy $BrandPct 0

  ${NSD_CreateBitmap} 0 0 100% 100% ""
  Pop $BrandBg
  ${NSD_SetStretchedImage} $BrandBg $BrandBgPath $BrandBgH

  ; launch button
  nsDialogs::CreateControl BUTTON ${WS_VISIBLE}|${WS_CHILD}|${WS_TABSTOP}|${BS_BITMAP} 0 0 0 10u 10u ""
  Pop $BrandBtn
  ${NSD_OnClick} $BrandBtn BrandLaunchClick
  StrCpy $0 $BrandBtnPath
  System::Call "user32::LoadImage(p 0, t r0, i ${IMAGE_BITMAP}, i 0, i 0, i ${LR_LOADFROMFILE})p .s"
  Pop $BrandBtnImg
  SendMessage $BrandBtn ${BM_SETIMAGE} ${IMAGE_BITMAP} $BrandBtnImg
  SendMessage $BrandDialog 0x128 0x10001 0
  SendMessage $HWNDPARENT 0x128 0x10001 0

  StrCpy $BrandSrcBmp 0
  StrCpy $BrandLastSig ""
  StrCpy $BrandActD ""
  StrCpy $BrandActF ""
  StrCpy $BrandDX 90
  StrCpy $BrandDW 320
  StrCpy $BrandDFlags 0x25
  StrCpy $BrandBoxD ""
  StrCpy $BrandBoxF ""
  StrCpy $BrandTxtG ""
  StrCpy $BrandEFlags 0x4025
  StrCpy $BrandChips 0
  StrCpy $BrandActLang ""
  StrCpy $BrandMouseDown 1
  StrCpy $BrandBusy 0
  StrCpy $BrandTxtA ""
  StrCpy $BrandTxtB ""
  StrCpy $BrandTxtC ""
  StrCpy $BrandTxtE ""

  ; two toggles painted into the background: desktop shortcut (on) and start with Windows (off)
  StrCpy $BrandChecked 1
  StrCpy $BrandAutostart 0
  StrCpy $BrandDX 174
  StrCpy $BrandDW 280
  StrCpy $BrandDFlags 0x24
  StrCpy $BrandBoxD 1
  StrCpy $BrandBoxF 0
  !insertmacro BRAND_TXT $BrandTxtD desktop
  !insertmacro BRAND_TXT $BrandTxtF autostart
  GetFunctionAddress $BrandActD BrandFinToggle
  GetFunctionAddress $BrandActF BrandAutoToggle

  ${NSD_CreateTimer} BrandMasterTick 25

  nsDialogs::Show
FunctionEnd

Function BrandFinToggle
  ${If} $BrandChecked = 1
    StrCpy $BrandChecked 0
  ${Else}
    StrCpy $BrandChecked 1
  ${EndIf}
  StrCpy $BrandBoxD $BrandChecked
FunctionEnd

Function BrandAutoToggle
  ${If} $BrandAutostart = 1
    StrCpy $BrandAutostart 0
  ${Else}
    StrCpy $BrandAutostart 1
  ${EndIf}
  StrCpy $BrandBoxF $BrandAutostart
FunctionEnd

Function BrandLaunchClick
  Call RunMainBinary
  SendMessage $HWNDPARENT ${WM_COMMAND} 1 0
FunctionEnd

Function BrandFinishLeave
  ${If} $BrandChecked = 1
    Call CreateOrUpdateDesktopShortcut
  ${EndIf}
  ${If} $BrandAutostart = 1
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "finance-app" '"$INSTDIR\${MAINBINARYNAME}.exe" --minimized'
  ${EndIf}
FunctionEnd

Function RunMainBinary
  nsis_tauri_utils::RunAsUser "$INSTDIR\${MAINBINARYNAME}.exe" ""
FunctionEnd

; Uninstaller Pages
; 1. Confirm uninstall page
Var DeleteAppDataCheckbox
Var DeleteAppDataCheckboxState
!define /ifndef WS_EX_LAYOUTRTL         0x00400000
; Uninstaller pages — branded one-screen confirm + branded progress
!insertmacro BRAND_TICK "un."
!insertmacro BRAND_RELAYOUT "un."
!insertmacro BRAND_INSTCORE "un."

Function un.BrandConfirm
  ${If} $PassiveMode = 1
    Abort
  ${EndIf}
  Call un.BrandPickScale
  StrCpy $BrandBgPath "$INSTDIR\uninstall-ui\bg-uninstall-$BrandLang-$BrandScale.bmp"
  StrCpy $BrandBtnPath "$INSTDIR\uninstall-ui\btn-uninstall-$BrandLang-$BrandScale.bmp"

  nsDialogs::Create 1044
  Pop $BrandDialog
  ${IfThen} $(^RTL) = 1 ${|} nsDialogs::SetRTL $(^RTL) ${|}
  StrCpy $BrandPageKind 1
  StrCpy $BrandBgDone 0
  StrCpy $BrandBtnImgDone 0
  StrCpy $BrandBtn 0
  StrCpy $BrandLink1 0
  StrCpy $BrandLbl1 0
  StrCpy $BrandProgBar 0
  StrCpy $BrandPct 0

  ${NSD_CreateBitmap} 0 0 100% 100% ""
  Pop $BrandBg
  ${NSD_SetStretchedImage} $BrandBg $BrandBgPath $BrandBgH

  nsDialogs::CreateControl BUTTON ${WS_VISIBLE}|${WS_CHILD}|${WS_TABSTOP}|${BS_BITMAP} 0 0 0 10u 10u ""
  Pop $BrandBtn
  ${NSD_OnClick} $BrandBtn un.BrandUninstallClick
  StrCpy $0 $BrandBtnPath
  System::Call "user32::LoadImage(p 0, t r0, i ${IMAGE_BITMAP}, i 0, i 0, i ${LR_LOADFROMFILE})p .s"
  Pop $BrandBtnImg
  SendMessage $BrandBtn ${BM_SETIMAGE} ${IMAGE_BITMAP} $BrandBtnImg
  SendMessage $BrandDialog 0x128 0x10001 0
  SendMessage $HWNDPARENT 0x128 0x10001 0

  StrCpy $BrandSrcBmp 0
  StrCpy $BrandLastSig ""
  StrCpy $BrandActD ""
  StrCpy $BrandActF ""
  StrCpy $BrandDX 90
  StrCpy $BrandDW 320
  StrCpy $BrandDFlags 0x25
  StrCpy $BrandBoxD ""
  StrCpy $BrandBoxF ""
  StrCpy $BrandTxtG ""
  StrCpy $BrandEFlags 0x4025
  StrCpy $BrandChips 0
  StrCpy $BrandActLang ""
  StrCpy $BrandMouseDown 1
  StrCpy $BrandBusy 0
  StrCpy $BrandTxtA ""
  StrCpy $BrandTxtB ""
  StrCpy $BrandTxtC ""
  StrCpy $BrandTxtE ""
  StrCpy $BrandTxtF ""
  StrCpy $BrandLink2 0
  StrCpy $BrandChecked 0
  StrCpy $BrandDX 174
  StrCpy $BrandDW 280
  StrCpy $BrandDFlags 0x24
  StrCpy $BrandBoxD 0
  !insertmacro BRAND_TXT $BrandTxtD delData
  StrCpy $BrandChips 1
  GetFunctionAddress $BrandActLang un.BrandLangSwitch
  GetFunctionAddress $BrandActD un.BrandUnToggle

  ${NSD_CreateTimer} un.BrandMasterTick 25
  nsDialogs::Show
FunctionEnd

Function un.BrandLangSwitch
  StrCpy $LANGUAGE $BrandNewLang
  Call un.BrandPickScale
  StrCpy $BrandBgPath "$INSTDIR\uninstall-ui\bg-uninstall-$BrandLang-$BrandScale.bmp"
  StrCpy $BrandBtnPath "$INSTDIR\uninstall-ui\btn-uninstall-$BrandLang-$BrandScale.bmp"
  StrCpy $BrandBgDone 0
  StrCpy $BrandBtnImgDone 0
  !insertmacro BRAND_TXT $BrandTxtD delData
FunctionEnd

Function un.BrandUnToggle
  ${If} $BrandChecked = 1
    StrCpy $BrandChecked 0
  ${Else}
    StrCpy $BrandChecked 1
  ${EndIf}
  StrCpy $BrandBoxD $BrandChecked
FunctionEnd

Function un.BrandUninstallClick
  SendMessage $HWNDPARENT ${WM_COMMAND} 1 0
FunctionEnd

Function un.BrandConfirmLeave
  StrCpy $DeleteAppDataCheckboxState $BrandChecked
  StrCpy $BrandPageKind 0
FunctionEnd

UninstPage custom un.BrandConfirm un.BrandConfirmLeave

Function un.BrandInstFilesShow
  SetAutoClose true
  Call un.BrandPickScale
  StrCpy $BrandBgPath "$INSTDIR\uninstall-ui\bg-uninstalling-$BrandLang-$BrandScale.bmp"
  Call un.BrandInstFilesCore
FunctionEnd

Function un.BrandInstFilesLeave
  StrCpy $BrandPageKind 0
FunctionEnd

!define MUI_PAGE_CUSTOMFUNCTION_SHOW un.BrandInstFilesShow
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE un.BrandInstFilesLeave
!insertmacro MUI_UNPAGE_INSTFILES

;Languages
{{#each languages}}
!insertmacro MUI_LANGUAGE "{{this}}"
{{/each}}
!insertmacro MUI_RESERVEFILE_LANGDLL
{{#each language_files}}
  !include "{{this}}"
{{/each}}

; Branded installer UI strings


Function .onInit
  ${GetOptions} $CMDLINE "/P" $PassiveMode
  ${IfNot} ${Errors}
    StrCpy $PassiveMode 1
  ${EndIf}

  ${GetOptions} $CMDLINE "/NS" $NoShortcutMode
  ${IfNot} ${Errors}
    StrCpy $NoShortcutMode 1
  ${EndIf}

  ${GetOptions} $CMDLINE "/UPDATE" $UpdateMode
  ${IfNot} ${Errors}
    StrCpy $UpdateMode 1
  ${EndIf}

  !if "${DISPLAYLANGUAGESELECTOR}" == "true"
    !insertmacro MUI_LANGDLL_DISPLAY
  !endif

  !insertmacro SetContext

  ${If} $INSTDIR == "${PLACEHOLDER_INSTALL_DIR}"
    ; Set default install location
    !if "${INSTALLMODE}" == "perMachine"
      ${If} ${RunningX64}
        !if "${ARCH}" == "x64"
          StrCpy $INSTDIR "$PROGRAMFILES64\${PRODUCTNAME}"
        !else if "${ARCH}" == "arm64"
          StrCpy $INSTDIR "$PROGRAMFILES64\${PRODUCTNAME}"
        !else
          StrCpy $INSTDIR "$PROGRAMFILES\${PRODUCTNAME}"
        !endif
      ${Else}
        StrCpy $INSTDIR "$PROGRAMFILES\${PRODUCTNAME}"
      ${EndIf}
    !else if "${INSTALLMODE}" == "currentUser"
      StrCpy $INSTDIR "$LOCALAPPDATA\${PRODUCTNAME}"
    !endif

    Call RestorePreviousInstallLocation
  ${EndIf}


  !if "${INSTALLMODE}" == "both"
    !insertmacro MULTIUSER_INIT
  !endif

  Call DetectExistingInstall
  Call BrandExtractAssets
FunctionEnd


Section EarlyChecks
  ; Abort silent installer if downgrades is disabled
  !if "${ALLOWDOWNGRADES}" == "false"
  ${If} ${Silent}
    ; If downgrading
    ${If} $R0 = -1
      System::Call 'kernel32::AttachConsole(i -1)i.r0'
      ${If} $0 <> 0
        System::Call 'kernel32::GetStdHandle(i -11)i.r0'
        System::call 'kernel32::SetConsoleTextAttribute(i r0, i 0x0004)' ; set red color
        FileWrite $0 "$(silentDowngrades)"
      ${EndIf}
      Abort
    ${EndIf}
  ${EndIf}
  !endif

SectionEnd

Section WebView2
  ; Check if Webview2 is already installed and skip this section
  ${If} ${RunningX64}
    ReadRegStr $4 HKLM "SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\${WEBVIEW2APPGUID}" "pv"
  ${Else}
    ReadRegStr $4 HKLM "SOFTWARE\Microsoft\EdgeUpdate\Clients\${WEBVIEW2APPGUID}" "pv"
  ${EndIf}
  ${If} $4 == ""
    ReadRegStr $4 HKCU "SOFTWARE\Microsoft\EdgeUpdate\Clients\${WEBVIEW2APPGUID}" "pv"
  ${EndIf}

  ${If} $4 == ""
    ; Webview2 installation
    ;
    ; Skip if updating
    ${If} $UpdateMode <> 1
      !if "${INSTALLWEBVIEW2MODE}" == "downloadBootstrapper"
        Delete "$TEMP\MicrosoftEdgeWebview2Setup.exe"
        DetailPrint "$(webview2Downloading)"
        NSISdl::download "https://go.microsoft.com/fwlink/p/?LinkId=2124703" "$TEMP\MicrosoftEdgeWebview2Setup.exe"
        Pop $0
        ${If} $0 == "success"
          DetailPrint "$(webview2DownloadSuccess)"
        ${Else}
          DetailPrint "$(webview2DownloadError)"
          Abort "$(webview2AbortError)"
        ${EndIf}
        StrCpy $6 "$TEMP\MicrosoftEdgeWebview2Setup.exe"
        Goto install_webview2
      !endif

      !if "${INSTALLWEBVIEW2MODE}" == "embedBootstrapper"
        Delete "$TEMP\MicrosoftEdgeWebview2Setup.exe"
        File "/oname=$TEMP\MicrosoftEdgeWebview2Setup.exe" "${WEBVIEW2BOOTSTRAPPERPATH}"
        DetailPrint "$(installingWebview2)"
        StrCpy $6 "$TEMP\MicrosoftEdgeWebview2Setup.exe"
        Goto install_webview2
      !endif

      !if "${INSTALLWEBVIEW2MODE}" == "offlineInstaller"
        Delete "$TEMP\MicrosoftEdgeWebView2RuntimeInstaller.exe"
        File "/oname=$TEMP\MicrosoftEdgeWebView2RuntimeInstaller.exe" "${WEBVIEW2INSTALLERPATH}"
        DetailPrint "$(installingWebview2)"
        StrCpy $6 "$TEMP\MicrosoftEdgeWebView2RuntimeInstaller.exe"
        Goto install_webview2
      !endif

      Goto webview2_done

      install_webview2:
        DetailPrint "$(installingWebview2)"
        ; $6 holds the path to the webview2 installer
        ExecWait "$6 ${WEBVIEW2INSTALLERARGS} /install" $1
        ${If} $1 = 0
          DetailPrint "$(webview2InstallSuccess)"
        ${Else}
          DetailPrint "$(webview2InstallError)"
          Abort "$(webview2AbortError)"
        ${EndIf}
      webview2_done:
    ${EndIf}
  ${Else}
    !if "${MINIMUMWEBVIEW2VERSION}" != ""
      ${VersionCompare} "${MINIMUMWEBVIEW2VERSION}" "$4" $R0
      ${If} $R0 = 1
        update_webview:
          DetailPrint "$(installingWebview2)"
          ${If} ${RunningX64}
            ReadRegStr $R1 HKLM "SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate" "path"
          ${Else}
            ReadRegStr $R1 HKLM "SOFTWARE\Microsoft\EdgeUpdate" "path"
          ${EndIf}
          ${If} $R1 == ""
            ReadRegStr $R1 HKCU "SOFTWARE\Microsoft\EdgeUpdate" "path"
          ${EndIf}
          ${If} $R1 != ""
            ; Chromium updater docs: https://source.chromium.org/chromium/chromium/src/+/main:docs/updater/user_manual.md
            ; Modified from "HKEY_LOCAL_MACHINE\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\Microsoft EdgeWebView\ModifyPath"
            ExecWait `"$R1" /install appguid=${WEBVIEW2APPGUID}&needsadmin=true` $1
            ${If} $1 = 0
              DetailPrint "$(webview2InstallSuccess)"
            ${Else}
              MessageBox MB_ICONEXCLAMATION|MB_ABORTRETRYIGNORE "$(webview2InstallError)" IDIGNORE ignore IDRETRY update_webview
              Quit
              ignore:
            ${EndIf}
          ${EndIf}
      ${EndIf}
    !endif
  ${EndIf}
SectionEnd

Section Install
  Call BrandRelayout
  SetOutPath $INSTDIR

  !ifmacrodef NSIS_HOOK_PREINSTALL
    !insertmacro NSIS_HOOK_PREINSTALL
  !endif

  !if "${INSTALLMODE}" == "currentUser"
    nsis_tauri_utils::FindProcessCurrentUser "${MAINBINARYNAME}.exe"
  !else
    nsis_tauri_utils::FindProcess "${MAINBINARYNAME}.exe"
  !endif
  Pop $R0
  ${If} $R0 = 0
  ${AndIfNot} ${Silent}
  ${AndIf} $PassiveMode <> 1
    nsis_tauri_utils::StrReplace "$(appRunningOkKill)" "{{product_name}}" "${PRODUCTNAME}"
    Pop $R2
    MessageBox MB_OKCANCEL|MB_ICONQUESTION $R2 IDOK brand_app_kill_ok
    Quit
    brand_app_kill_ok:
    !if "${INSTALLMODE}" == "currentUser"
      nsis_tauri_utils::KillProcessCurrentUser "${MAINBINARYNAME}.exe"
    !else
      nsis_tauri_utils::KillProcess "${MAINBINARYNAME}.exe"
    !endif
    Pop $R0
    Sleep 500
  ${EndIf}

  !insertmacro CheckIfAppIsRunning "${MAINBINARYNAME}.exe" "${PRODUCTNAME}"

  !insertmacro BRAND_STAGE stageFiles tip1
  ; Copy main executable
  File "${MAINBINARYSRCPATH}"

  ; Copy resources
  {{#each resources_dirs}}
    CreateDirectory "$INSTDIR\\{{this}}"
  {{/each}}
  {{#each resources}}
    File /a "/oname={{this.[1]}}" "{{no-escape @key}}"
  {{/each}}

  ; Copy external binaries
  {{#each binaries}}
    File /a "/oname={{this}}" "{{no-escape @key}}"
  {{/each}}

  ; Create file associations
  {{#each file_associations as |association| ~}}
    {{#each association.ext as |ext| ~}}
       !insertmacro APP_ASSOCIATE "{{ext}}" "{{or association.name ext}}" "{{association-description association.description ext}}" "$INSTDIR\${MAINBINARYNAME}.exe,0" "Open with ${PRODUCTNAME}" "$INSTDIR\${MAINBINARYNAME}.exe $\"%1$\""
    {{/each}}
  {{/each}}

  ; Register deep links
  {{#each deep_link_protocols as |protocol| ~}}
    WriteRegStr SHCTX "Software\Classes\\{{protocol}}" "URL Protocol" ""
    WriteRegStr SHCTX "Software\Classes\\{{protocol}}" "" "URL:${BUNDLEID} protocol"
    WriteRegStr SHCTX "Software\Classes\\{{protocol}}\DefaultIcon" "" "$\"$INSTDIR\${MAINBINARYNAME}.exe$\",0"
    WriteRegStr SHCTX "Software\Classes\\{{protocol}}\shell\open\command" "" "$\"$INSTDIR\${MAINBINARYNAME}.exe$\" $\"%1$\""
  {{/each}}

  !insertmacro BRAND_STAGE stageRegister tip2
  ; Create uninstaller
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateDirectory "$INSTDIR\uninstall-ui"
  !insertmacro BRAND_UNINST_FILES

  ; Save $INSTDIR in registry for future installations
  WriteRegStr SHCTX "${MANUPRODUCTKEY}" "" $INSTDIR

  !if "${INSTALLMODE}" == "both"
    ; Save install mode to be selected by default for the next installation such as updating
    ; or when uninstalling
    WriteRegStr SHCTX "${UNINSTKEY}" $MultiUser.InstallMode 1
  !endif

  ; Remove old main binary if it doesn't match new main binary name
  ReadRegStr $OldMainBinaryName SHCTX "${UNINSTKEY}" "MainBinaryName"
  ${If} $OldMainBinaryName != ""
  ${AndIf} $OldMainBinaryName != "${MAINBINARYNAME}.exe"
    Delete "$INSTDIR\$OldMainBinaryName"
  ${EndIf}

  ; Save current MAINBINARYNAME for future updates
  WriteRegStr SHCTX "${UNINSTKEY}" "MainBinaryName" "${MAINBINARYNAME}.exe"

  ; Registry information for add/remove programs
  WriteRegStr SHCTX "${UNINSTKEY}" "DisplayName" "${PRODUCTNAME}"
  WriteRegStr SHCTX "${UNINSTKEY}" "DisplayIcon" "$\"$INSTDIR\${MAINBINARYNAME}.exe$\""
  WriteRegStr SHCTX "${UNINSTKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr SHCTX "${UNINSTKEY}" "Publisher" "${MANUFACTURER}"
  WriteRegStr SHCTX "${UNINSTKEY}" "InstallLocation" "$\"$INSTDIR$\""
  WriteRegStr SHCTX "${UNINSTKEY}" "UninstallString" "$\"$INSTDIR\uninstall.exe$\""
  WriteRegDWORD SHCTX "${UNINSTKEY}" "NoModify" "1"
  WriteRegDWORD SHCTX "${UNINSTKEY}" "NoRepair" "1"

  ${GetSize} "$INSTDIR" "/M=uninstall.exe /S=0K /G=0" $0 $1 $2
  IntOp $0 $0 + ${ESTIMATEDSIZE}
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD SHCTX "${UNINSTKEY}" "EstimatedSize" "$0"

  !if "${HOMEPAGE}" != ""
    WriteRegStr SHCTX "${UNINSTKEY}" "URLInfoAbout" "${HOMEPAGE}"
    WriteRegStr SHCTX "${UNINSTKEY}" "URLUpdateInfo" "${HOMEPAGE}"
    WriteRegStr SHCTX "${UNINSTKEY}" "HelpLink" "${HOMEPAGE}"
  !endif

  !insertmacro BRAND_STAGE stageShortcuts tip3
  ; Create start menu shortcut
  !insertmacro MUI_STARTMENU_WRITE_BEGIN Application
    Call CreateOrUpdateStartMenuShortcut
  !insertmacro MUI_STARTMENU_WRITE_END

  ; Create desktop shortcut for silent and passive installers
  ; because finish page will be skipped
  ${If} $PassiveMode = 1
  ${OrIf} ${Silent}
    Call CreateOrUpdateDesktopShortcut
  ${EndIf}

  !ifmacrodef NSIS_HOOK_POSTINSTALL
    !insertmacro NSIS_HOOK_POSTINSTALL
  !endif

  !insertmacro BRAND_STAGE stageDone tip4
  ; Auto close this page for passive mode
  ${If} $PassiveMode = 1
    SetAutoClose true
  ${EndIf}
SectionEnd

Function .onInstSuccess
  ; Check for `/R` flag only in silent and passive installers because
  ; GUI installer has a toggle for the user to (re)start the app
  ${If} $PassiveMode = 1
  ${OrIf} ${Silent}
    ${GetOptions} $CMDLINE "/R" $R0
    ${IfNot} ${Errors}
      ${GetOptions} $CMDLINE "/ARGS" $R0
      nsis_tauri_utils::RunAsUser "$INSTDIR\${MAINBINARYNAME}.exe" "$R0"
    ${EndIf}
  ${EndIf}
FunctionEnd

Function un.onInit
  !insertmacro SetContext

  !if "${INSTALLMODE}" == "both"
    !insertmacro MULTIUSER_UNINIT
  !endif

  !insertmacro MUI_UNGETLANGUAGE

  ${GetOptions} $CMDLINE "/P" $PassiveMode
  ${IfNot} ${Errors}
    StrCpy $PassiveMode 1
  ${EndIf}

  ${GetOptions} $CMDLINE "/UPDATE" $UpdateMode
  ${IfNot} ${Errors}
    StrCpy $UpdateMode 1
  ${EndIf}
FunctionEnd

Section Uninstall
  !insertmacro BRAND_TXT $BrandStageText stageRemove
  Call un.BrandRelayout

  !ifmacrodef NSIS_HOOK_PREUNINSTALL
    !insertmacro NSIS_HOOK_PREUNINSTALL
  !endif

  !insertmacro CheckIfAppIsRunning "${MAINBINARYNAME}.exe" "${PRODUCTNAME}"

  ; Delete the app directory and its content from disk
  ; Copy main executable
  Delete "$INSTDIR\${MAINBINARYNAME}.exe"

  ; Delete resources
  {{#each resources}}
    Delete "$INSTDIR\\{{this.[1]}}"
  {{/each}}

  ; Delete external binaries
  {{#each binaries}}
    Delete "$INSTDIR\\{{this}}"
  {{/each}}

  ; Delete app associations
  {{#each file_associations as |association| ~}}
    {{#each association.ext as |ext| ~}}
      !insertmacro APP_UNASSOCIATE "{{ext}}" "{{or association.name ext}}"
    {{/each}}
  {{/each}}

  ; Delete deep links
  {{#each deep_link_protocols as |protocol| ~}}
    ReadRegStr $R7 SHCTX "Software\Classes\\{{protocol}}\shell\open\command" ""
    ${If} $R7 == "$\"$INSTDIR\${MAINBINARYNAME}.exe$\" $\"%1$\""
      DeleteRegKey SHCTX "Software\Classes\\{{protocol}}"
    ${EndIf}
  {{/each}}


  ; Delete uninstaller
  Delete "$INSTDIR\uninstall.exe"
  RMDir /r "$INSTDIR\uninstall-ui"

  {{#each resources_ancestors}}
  RMDir /REBOOTOK "$INSTDIR\\{{this}}"
  {{/each}}
  RMDir "$INSTDIR"

  ; Remove shortcuts if not updating
  ${If} $UpdateMode <> 1
    !insertmacro DeleteAppUserModelId

    ; Remove start menu shortcut
    !insertmacro MUI_STARTMENU_GETFOLDER Application $AppStartMenuFolder
    !insertmacro IsShortcutTarget "$SMPROGRAMS\$AppStartMenuFolder\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    Pop $0
    ${If} $0 = 1
      !insertmacro UnpinShortcut "$SMPROGRAMS\$AppStartMenuFolder\${PRODUCTNAME}.lnk"
      Delete "$SMPROGRAMS\$AppStartMenuFolder\${PRODUCTNAME}.lnk"
      RMDir "$SMPROGRAMS\$AppStartMenuFolder"
    ${EndIf}
    !insertmacro IsShortcutTarget "$SMPROGRAMS\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    Pop $0
    ${If} $0 = 1
      !insertmacro UnpinShortcut "$SMPROGRAMS\${PRODUCTNAME}.lnk"
      Delete "$SMPROGRAMS\${PRODUCTNAME}.lnk"
    ${EndIf}

    ; Remove desktop shortcuts
    !insertmacro IsShortcutTarget "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    Pop $0
    ${If} $0 = 1
      !insertmacro UnpinShortcut "$DESKTOP\${PRODUCTNAME}.lnk"
      Delete "$DESKTOP\${PRODUCTNAME}.lnk"
    ${EndIf}
  ${EndIf}

  ; Remove registry information for add/remove programs
  !if "${INSTALLMODE}" == "both"
    DeleteRegKey SHCTX "${UNINSTKEY}"
  !else if "${INSTALLMODE}" == "perMachine"
    DeleteRegKey HKLM "${UNINSTKEY}"
  !else
    DeleteRegKey HKCU "${UNINSTKEY}"
  !endif

  ; Removes the Autostart entry for ${PRODUCTNAME} from the HKCU Run key if it exists.
  ; This ensures the program does not launch automatically after uninstallation if it exists.
  ; If it doesn't exist, it does nothing.
  ; We do this when not updating (to preserve the registry value on updates)
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "finance-app"
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCTNAME}"
  ${EndIf}

  ; Delete app data if the checkbox is selected
  ; and if not updating
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    ; Clear the install location $INSTDIR from registry
    DeleteRegKey SHCTX "${MANUPRODUCTKEY}"
    DeleteRegKey /ifempty SHCTX "${MANUKEY}"

    ; Clear the install language from registry
    DeleteRegValue HKCU "${MANUPRODUCTKEY}" "Installer Language"
    DeleteRegKey /ifempty HKCU "${MANUPRODUCTKEY}"
    DeleteRegKey /ifempty HKCU "${MANUKEY}"

    SetShellVarContext current
    RmDir /r "$APPDATA\${BUNDLEID}"
    RmDir /r "$LOCALAPPDATA\${BUNDLEID}"
  ${EndIf}

  !ifmacrodef NSIS_HOOK_POSTUNINSTALL
    !insertmacro NSIS_HOOK_POSTUNINSTALL
  !endif

  ; Auto close if passive mode or updating
  ${If} $PassiveMode = 1
  ${OrIf} $UpdateMode = 1
    SetAutoClose true
  ${EndIf}
SectionEnd

Function RestorePreviousInstallLocation
  ReadRegStr $4 SHCTX "${MANUPRODUCTKEY}" ""
  StrCmp $4 "" +2 0
    StrCpy $INSTDIR $4
FunctionEnd

Function Skip
  Abort
FunctionEnd

Function SkipIfPassive
  ${IfThen} $PassiveMode = 1  ${|} Abort ${|}
FunctionEnd
Function un.SkipIfPassive
  ${IfThen} $PassiveMode = 1  ${|} Abort ${|}
FunctionEnd

Function CreateOrUpdateStartMenuShortcut
  ; We used to use product name as MAINBINARYNAME
  ; migrate old shortcuts to target the new MAINBINARYNAME
  StrCpy $R0 0

  !insertmacro IsShortcutTarget "$SMPROGRAMS\$AppStartMenuFolder\${PRODUCTNAME}.lnk" "$INSTDIR\$OldMainBinaryName"
  Pop $0
  ${If} $0 = 1
    !insertmacro SetShortcutTarget "$SMPROGRAMS\$AppStartMenuFolder\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    StrCpy $R0 1
  ${EndIf}

  !insertmacro IsShortcutTarget "$SMPROGRAMS\${PRODUCTNAME}.lnk" "$INSTDIR\$OldMainBinaryName"
  Pop $0
  ${If} $0 = 1
    !insertmacro SetShortcutTarget "$SMPROGRAMS\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    StrCpy $R0 1
  ${EndIf}

  ${If} $R0 = 1
    Return
  ${EndIf}

  ; Skip creating shortcut if in update mode or no shortcut mode
  ; but always create if migrating from wix
  ${If} $WixMode = 0
    ${If} $UpdateMode = 1
    ${OrIf} $NoShortcutMode = 1
      Return
    ${EndIf}
  ${EndIf}

  !if "${STARTMENUFOLDER}" != ""
    CreateDirectory "$SMPROGRAMS\$AppStartMenuFolder"
    CreateShortcut "$SMPROGRAMS\$AppStartMenuFolder\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    !insertmacro SetLnkAppUserModelId "$SMPROGRAMS\$AppStartMenuFolder\${PRODUCTNAME}.lnk"
  !else
    CreateShortcut "$SMPROGRAMS\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    !insertmacro SetLnkAppUserModelId "$SMPROGRAMS\${PRODUCTNAME}.lnk"
  !endif
FunctionEnd

Function CreateOrUpdateDesktopShortcut
  ; We used to use product name as MAINBINARYNAME
  ; migrate old shortcuts to target the new MAINBINARYNAME
  !insertmacro IsShortcutTarget "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\$OldMainBinaryName"
  Pop $0
  ${If} $0 = 1
    !insertmacro SetShortcutTarget "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    Return
  ${EndIf}

  ; Skip creating shortcut if in update mode or no shortcut mode
  ; but always create if migrating from wix
  ${If} $WixMode = 0
    ${If} $UpdateMode = 1
    ${OrIf} $NoShortcutMode = 1
      Return
    ${EndIf}
  ${EndIf}

  CreateShortcut "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
  !insertmacro SetLnkAppUserModelId "$DESKTOP\${PRODUCTNAME}.lnk"
FunctionEnd
