; Установщик Evalvium (NSIS, собирается в GitHub Actions).
; Три разных EXE. Только full содержит оба модуля и даёт выбирать режим.
; Права установки не связаны с вариантом программы:
;   • только для меня — без прав администратора, по умолчанию в %LOCALAPPDATA%\Programs;
;   • для всех пользователей — в Program Files, установщик сам запрашивает права администратора.
; Папку программы и папку данных (задания, работы, журналы) можно выбрать.
; Тихая установка: /S [/ALLUSERS] [/DATA=папка] [/D=папка программы — последним параметром].
; Программа удаления: может сохранить копию данных в «Документы» и удаляет все данные.
Unicode true
!define APP "Evalvium"
; Legacy registry and singleton identity retained for coexistence prevention.
!define LEGACY_APP "Проверка заданий"
!define LEGACY_EXE "Проверка заданий.exe"
!define UNINSTALL "Evalvium-Uninstall.exe"
!define LEGACY_UNINSTALL "Удалить.exe"
!define AUMID "com.spezio.proverka"
!define SITE "https://github.com/ASpezio/Evalvium"
!define REGKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\ProverkaZadaniy"
!ifndef VERSION
  !define VERSION "1.0.0"
!endif

!ifndef EDITION
  !define EDITION "full"
!endif
!if "${EDITION}" == "full"
  OutFile "..\dist\Evalvium-Setup.exe"
  !define PAYLOAD "Evalvium.exe"
  !define EXE "${PAYLOAD}"
  !define MANUAL "..\ИНСТРУКЦИЯ.md"
  !define BRAND_ICON "..\src-tauri\icons\icon.ico"
  !define SHORTCUT_ICON "$INSTDIR\${EXE}"
  !define TITLE "${APP}"
  !define INTRO "При первой установке выберите, с чем работать: журнал, проверка заданий или все возможности."
  !define DETAILS "Режим можно изменить в настройках без переустановки. При обновлении сохраняются прежний режим и данные."
!else if "${EDITION}" == "journal"
  OutFile "..\dist\Evalvium-Journal-Setup.exe"
  !define PAYLOAD "Evalvium-Journal.exe"
  !define EXE "${PAYLOAD}"
  !define MANUAL "..\docs\editions\journal.md"
  !define BRAND_ICON "..\src-tauri\icons\journal\icon.ico"
  !define ICON_FILE "Evalvium-Journal.ico"
  !define SHORTCUT_ICON "$INSTDIR\${ICON_FILE}"
  !define TITLE "${APP} — Журнал"
  !define INTRO "Только журнал: группы, посещаемость, оценки и ведомости. Модуль проверки работ в этот файл не входит."
!else if "${EDITION}" == "checking"
  OutFile "..\dist\Evalvium-Checking-Setup.exe"
  !define PAYLOAD "Evalvium-Checking.exe"
  !define EXE "${PAYLOAD}"
  !define MANUAL "..\docs\editions\checking.md"
  !define BRAND_ICON "..\src-tauri\icons\checking\icon.ico"
  !define ICON_FILE "Evalvium-Checking.ico"
  !define SHORTCUT_ICON "$INSTDIR\${ICON_FILE}"
  !define TITLE "${APP} — Проверка"
  !define INTRO "Только проверка: задания, работы студентов и отзывы. Журнал в этот файл не входит."
!else
  !error "EDITION: full, journal, checking"
!endif

!ifndef DETAILS
  !define DETAILS "Если приложение уже установлено, этот вариант заменит его. Ваши данные сохранятся. Для работы с обоими модулями установите полную версию поверх этой."
!endif

Name "${TITLE}"
InstallDir "$LOCALAPPDATA\Programs\${APP}"
RequestExecutionLevel user
SetCompressor /SOLID lzma
BrandingText "Spezio · Telegram @ASpezio"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${TITLE}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "CompanyName" "Spezio"
VIAddVersionKey "FileDescription" "Установка — ${TITLE}"
VIAddVersionKey "LegalCopyright" "Spezio"

!include "MUI2.nsh"
!include "nsDialogs.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "x64.nsh"
!include "setup-folder-picker.nsh"
!if "${EDITION}" != "journal"
  !include "..\src-tauri\nsis\subject-runtime.nsh"
!endif

Var AllUsers        ; 1 — для всех пользователей
Var IsAdmin         ; 1 — процесс уже с правами администратора
Var DirGiven        ; 1 — папку программы задали параметром /D
Var DataCustom      ; 1 — данные в своей папке
Var DataDir         ; своя папка данных
Var Failed          ; 1 — установка не завершена
Var Edition         ; начальный режим, а не настройка уже существующего профиля
Var Upgrade         ; предыдущая программа или её файлы в папке установки
Var HasProfile      ; существующий профиль, в том числе после удаления программы
Var PreviousDir     ; зарегистрированная предыдущая установка той же области
Var Bridge          ; подтверждённое обновление 2.6.4 → 3.0
Var Stage           ; уникальный временный каталог на том же диске
Var Prepared        ; все новые файлы полностью распакованы
Var RegTouched
Var HadRegistration
Var DeskTouched
Var StartTouched
Var DeskHad
Var StartHad
Var InstallError
Var ExistingExe
Var LegacyPsUninstall
Var SetupMutex
Var UserData        ; %APPDATA% пользователя даже при SetShellVarContext all
!if "${EDITION}" == "full"
  Var hFull
  Var hJournal
  Var hChecking
!endif
; элементы страниц
Var hModeMe
Var hModeAll
Var hInstallPath
Var hInstallBrowse
Var hDataStd
Var hDataOwn
Var hDataPath
Var hDataBrowse
Var hDataNote
; программа удаления
Var UnAll
Var BackupPath

!define MUI_ICON "${BRAND_ICON}"
!define MUI_UNICON "${BRAND_ICON}"
!define MUI_ABORTWARNING
!define MUI_ABORTWARNING_TEXT "Прервать установку «${APP}»? Приложение не будет установлено."
!define MUI_WELCOMEPAGE_TITLE "Установка «${TITLE}» ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "${INTRO}$\r$\n$\r$\n${DETAILS}"
!define MUI_COMPONENTSPAGE_SMALLDESC
!define MUI_INSTFILESPAGE_FINISHHEADER_TEXT "Готово"
!define MUI_INSTFILESPAGE_FINISHHEADER_SUBTEXT "Приложение установлено."
!define MUI_INSTFILESPAGE_ABORTHEADER_TEXT "Установка не завершена"
!define MUI_INSTFILESPAGE_ABORTHEADER_SUBTEXT "Приложение не установлено. Подробности — в списке выше."
!define MUI_FINISHPAGE_TITLE "«${APP}» установлено"
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "Запустить приложение"
!if "${EDITION}" == "journal"
  !define MUI_FINISHPAGE_RUN_FUNCTION LaunchJournal
!endif
!define MUI_FINISHPAGE_SHOWREADME ""
!define MUI_FINISHPAGE_SHOWREADME_TEXT "Посетить страницу проекта"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION OpenSite
!define MUI_FINISHPAGE_NOREBOOTSUPPORT

!insertmacro MUI_PAGE_WELCOME
Page custom ModePage ModeLeave
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipBridge
!insertmacro MUI_PAGE_COMPONENTS
Page custom DirectoryPage DirLeave
Page custom DataPage DataLeave
!if "${EDITION}" == "full"
  Page custom EditionPage EditionLeave
!endif
!insertmacro MUI_PAGE_INSTFILES
!define MUI_PAGE_CUSTOMFUNCTION_PRE FinishPre
!if "${EDITION}" != "journal"
  !insertmacro NSIS_HOOK_PREFINISHPAGE
!endif
!insertmacro MUI_PAGE_FINISH

!define MUI_UNCONFIRMPAGE_TEXT_TOP "«${APP}» будет удалено с этого компьютера. На следующем шаге можно сохранить копию данных и выбрать, удалять ли сами данные."
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_COMPONENTS
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Russian"

Function DirectoryPre
  ${If} $Bridge == 1
    Abort
  ${EndIf}
  ${If} $AllUsers == 1
    ReadRegStr $R2 HKLM "${REGKEY}" "InstallLocation"
  ${Else}
    ReadRegStr $R2 HKCU "${REGKEY}" "InstallLocation"
  ${EndIf}
  ${If} $R2 != ""
    ; Existing registered paths cannot be moved by an upgrade. If /D was
    ; explicitly different, the section will refuse before any file writes.
    ${If} $DirGiven == 0
      StrCpy $INSTDIR "$R2"
    ${EndIf}
    Abort
  ${EndIf}
FunctionEnd

Function SkipBridge
  ${If} $Bridge == 1
    Abort
  ${EndIf}
FunctionEnd

!if "${EDITION}" == "journal"
Function LaunchJournal
  ${If} $AllUsers == 1
  ${OrIf} $IsAdmin == 1
    MessageBox MB_ICONINFORMATION "Откройте Evalvium из меню «Пуск» обычным способом после завершения установки."
    Return
  ${EndIf}
  Exec '"$INSTDIR\${EXE}"'
FunctionEnd
!endif

Function OpenSite
  ExecShell "open" "${SITE}"
FunctionEnd

; права администратора у текущего процесса (с учётом UAC: обычный запуск у администратора — «User»)
!macro CheckAdmin RESULT
  ; Проверяется текущий повышенный токен, без создания/удаления папок Program Files.
  System::Call 'shell32::IsUserAnAdmin() i .r9'
  StrCpy ${RESULT} $9
!macroend

!macro EnsureClosed BINARY
  ${If} ${FileExists} "${BINARY}"
    ClearErrors
    ; Проверка записи без изменения файла. Работающий образ Windows не допускает запись.
    FileOpen $R8 "${BINARY}" a
    ${If} ${Errors}
      SetErrorLevel 1618
      Abort "Закройте приложение (в том числе из трея) перед установкой/удалением."
    ${EndIf}
    FileClose $R8
  ${EndIf}
!macroend

; Compare directory identities, including directories not created yet. NSIS
; GetFullPathName performs an extra filesystem lookup: two missing leaves can
; both become "". Do not create the directories just to perform this check.
; Input and result on the stack; $0..$5 are scratch. No write handles.
Function SetupDirectoryKey
  Pop $0
  System::Call 'kernel32::GetFullPathNameW(w r0, i ${NSIS_MAX_STRLEN}, w .r1, p 0) i .r2'
  ${If} $2 < 4
  ${OrIf} $2 >= ${NSIS_MAX_STRLEN}
    Goto path_key_invalid
  ${EndIf}
  ; Drop trailing separators and refuse normalized drive roots.
  ${Do}
    StrLen $2 $1
    ${If} $2 < 4
      Goto path_key_invalid
    ${EndIf}
    StrCpy $4 $1 1 -1
    ${If} $4 != "\"
      ${ExitDo}
    ${EndIf}
    StrCpy $1 $1 -1
  ${Loop}
  StrCpy $3 ""
  ${Do}
    System::Call 'kernel32::GetFileAttributesW(w r1) i .r4 ?e'
    Pop $2
    ${If} $4 <> -1
      IntOp $4 $4 & 0x10 ; FILE_ATTRIBUTE_DIRECTORY
      ${If} $4 == 0
        Goto path_key_invalid
      ${EndIf}
      ${ExitDo}
    ${EndIf}
    ; Only a missing file/path is a prospective directory. Access denied or
    ; a missing drive is not evidence that two paths are distinct.
    ${If} $2 != 2
    ${AndIf} $2 != 3
      Goto path_key_invalid
    ${EndIf}
    StrLen $2 $1
    ${If} $2 < 4
      Goto path_key_invalid
    ${EndIf}
    ${GetFileName} "$1" $0
    StrCpy $4 $0 1 -1
    ${If} $0 == ""
    ${OrIf} $4 == "."
    ${OrIf} $4 == " "
      Goto path_key_invalid
    ${EndIf}
    StrCpy $3 "\$0$3"
    ${GetParent} "$1" $1
    StrLen $2 $1
    ${If} $2 == 2
      StrCpy $1 "$1\"
    ${EndIf}
  ${Loop}
  ; Resolve the nearest existing directory (including 8.3 and junction aliases)
  ; then append the missing components. Compare without changing the user path.
  System::Call 'kernel32::CreateFileW(w r1, i 0, i 7, p 0, i 3, i 0x02000000, p 0) p .r0'
  ${If} $0 P= -1
    Goto path_key_invalid
  ${EndIf}
  System::Call 'kernel32::GetFinalPathNameByHandleW(p r0, w .r1, i ${NSIS_MAX_STRLEN}, i 0) i .r2'
  System::Call 'kernel32::CloseHandle(p r0)'
  ${If} $2 <= 0
  ${OrIf} $2 >= ${NSIS_MAX_STRLEN}
    Goto path_key_invalid
  ${EndIf}
  StrCpy $4 $1 1 -1
  ${If} $4 == "\"
    StrCpy $1 $1 -1
    IntOp $2 $2 - 1
  ${EndIf}
  StrLen $4 $3
  IntOp $5 $2 + $4
  ${If} $5 >= ${NSIS_MAX_STRLEN}
    Goto path_key_invalid
  ${EndIf}
  Push "$1$3"
  Return
  path_key_invalid:
    SetErrorLevel 87
    Abort "Не удалось безопасно определить полный путь к отдельной папке."
FunctionEnd

Function .onInit
  ; установщик 32-битный: без этого записи HKLM уходят в WOW6432Node
  SetRegView 64
  ReadRegDWORD $R9 HKLM "Software\Spezio\Proverka" "MsiLauncher"
  ${If} $R9 == 1
    SetErrorLevel 87
    Abort "Обнаружена управляемая MSI-установка. Не используйте NSIS поверх MSI."
  ${EndIf}
  StrCpy $Edition "${EDITION}"
  StrCpy $UserData "$APPDATA"
  StrCpy $Failed 0
  StrCpy $Bridge 0
  StrCpy $Stage ""
  StrCpy $Prepared 0
  StrCpy $RegTouched 0
  StrCpy $DeskTouched 0
  StrCpy $StartTouched 0
  StrCpy $DataCustom 0
  StrCpy $AllUsers 0
  !insertmacro CheckAdmin $IsAdmin
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/EVALVIUMBRIDGE" $R1
  ${IfNot} ${Errors}
    StrCpy $Bridge 1
  ${EndIf}
  ClearErrors
  ${GetOptions} $R0 "/ALLUSERS" $R1
  ${IfNot} ${Errors}
    StrCpy $AllUsers 1
  ${EndIf}
  ClearErrors
  ${GetOptions} $R0 "/DATA=" $R1
  ${IfNot} ${Errors}
  ${AndIf} $R1 != ""
    StrCpy $DataCustom 1
    StrCpy $DataDir $R1
    StrCpy $R2 $DataDir 2 1
    StrLen $R3 $DataDir
    ${If} $R2 != ":\"
    ${OrIf} $R3 < 4
      SetErrorLevel 87
      Abort "Укажите отдельную абсолютную папку /DATA, не корень диска."
    ${EndIf}
  ${EndIf}
  ${If} $AllUsers == 1
  ${AndIf} $DataCustom == 1
    SetErrorLevel 87
    Abort "Для общей установки используйте отдельные профили пользователей; /ALLUSERS и /DATA несовместимы."
  ${EndIf}
  ; /D=… задан: NSIS уже положил его в $INSTDIR
  StrCpy $DirGiven 0
  ${If} "$INSTDIR" != "$LOCALAPPDATA\Programs\${APP}"
    StrCpy $DirGiven 1
  ${EndIf}
  ${If} $Bridge == 1
    StrCpy $DirGiven 1
    ${If} $DataCustom == 1
      SetErrorLevel 87
      Abort "Для перехода на Evalvium требуется точный путь зарегистрированной установки, без /DATA."
    ${EndIf}
  ${EndIf}
  ; повторная установка: та же папка, что в прошлый раз
  ${If} $DirGiven == 0
    ReadRegStr $R2 HKLM "${REGKEY}" "InstallLocation"
    ${If} $R2 != ""
    ${AndIf} $AllUsers == 1
      StrCpy $INSTDIR $R2
    ${EndIf}
    ReadRegStr $R2 HKCU "${REGKEY}" "InstallLocation"
    ${If} $R2 != ""
    ${AndIf} $AllUsers == 0
      StrCpy $INSTDIR $R2
    ${EndIf}
  ${EndIf}
  ${If} $AllUsers == 1
    ${If} $IsAdmin == 0
      ${If} ${Silent}
        SetErrorLevel 740
        Abort
      ${EndIf}
      MessageBox MB_ICONEXCLAMATION "Для установки для всех пользователей нужны права администратора. Запустите установщик ещё раз и подтвердите запрос Windows."
      Abort
    ${EndIf}
    Call UseAllUsers
  ${Else}
    SetShellVarContext current
  ${EndIf}
  ${If} $Bridge == 1
    Call DetectExisting
  ${EndIf}
FunctionEnd

Function UseAllUsers
  SetShellVarContext all
  ${If} $DirGiven == 0
    ReadRegStr $R2 HKLM "${REGKEY}" "InstallLocation"
    ${If} $R2 != ""
      StrCpy $INSTDIR $R2
    ${Else}
      StrCpy $INSTDIR "$PROGRAMFILES64\${APP}"
    ${EndIf}
  ${EndIf}
FunctionEnd

Function .onInstFailed
  ${IfNot} ${Silent}
    MessageBox MB_ICONSTOP "Установка не завершена: «${APP}» не установлено.$\r$\n$\r$\nЧаще всего мешает нехватка прав на выбранную папку или антивирус. Попробуйте другую папку или установку для всех пользователей (с правами администратора)."
  ${EndIf}
FunctionEnd

; ---------------------------------------------------------------- для кого
Function ModePage
  ; повторный запуск с правами администратора уже знает ответ
  ${If} $AllUsers == 1
  ${OrIf} $Bridge == 1
    Abort
  ${EndIf}
  !insertmacro MUI_HEADER_TEXT "Для кого установить" "Только для вас или для всех, кто входит в этот компьютер."
  nsDialogs::Create 1018
  Pop $0
  ${NSD_CreateRadioButton} 0 0 100% 14u "Только для меня (права администратора не нужны)"
  Pop $hModeMe
  ${NSD_CreateLabel} 12u 15u -12u 22u "Программа ставится в вашу папку пользователя, значки — только у вас."
  Pop $0
  ${NSD_CreateRadioButton} 0 44u 100% 14u "Для всех пользователей этого компьютера (нужны права администратора)"
  Pop $hModeAll
  ${NSD_CreateLabel} 12u 59u -12u 30u "Программа ставится в Program Files, значки появятся у всех. Windows попросит подтвердить права администратора."
  Pop $0
  ReadRegStr $0 HKLM "${REGKEY}" "InstallLocation"
  ReadRegStr $1 HKCU "${REGKEY}" "InstallLocation"
  ${If} $DirGiven == 0
  ${AndIf} $1 == ""
  ${AndIf} $0 != ""

    ${NSD_Check} $hModeAll
  ${Else}
    ${NSD_Check} $hModeMe
  ${EndIf}
  nsDialogs::Show
FunctionEnd

Function ModeLeave
  ${NSD_GetState} $hModeAll $0
  ${If} $0 == ${BST_CHECKED}
    ${If} $IsAdmin == 1
      StrCpy $AllUsers 1
      Call UseAllUsers
      Return
    ${EndIf}
    ; перезапуск установщика с правами администратора
    ClearErrors
    ExecShell "runas" "$EXEPATH" "/ALLUSERS"
    ${If} ${Errors}
      MessageBox MB_ICONEXCLAMATION "Права администратора не получены — установить для всех пользователей нельзя. Выберите «Только для меня» или запустите установщик от имени администратора."
      Abort
    ${EndIf}
    Quit
  ${EndIf}
  StrCpy $AllUsers 0
  SetShellVarContext current
  ${If} $DirGiven == 0
    ReadRegStr $R2 HKCU "${REGKEY}" "InstallLocation"
    ${If} $R2 != ""
      StrCpy $INSTDIR $R2
    ${Else}
      StrCpy $INSTDIR "$LOCALAPPDATA\Programs\${APP}"
    ${EndIf}
  ${EndIf}
FunctionEnd

; ---------------------------------------------------------------- папка программы
Function DirectoryPage
  Call DirectoryPre
  !insertmacro MUI_HEADER_TEXT "Папка установки" "Папка для самой программы; данные хранятся отдельно."
  nsDialogs::Create 1018
  Pop $0
  ${If} $0 == "error"
    Abort
  ${EndIf}
  ${NSD_CreateLabel} 0 0 100% 30u "Выберите папку программы. Можно указать путь вручную или нажать «Обзор»."
  Pop $0
  ${NSD_CreateDirRequest} 0 38u -70u 13u "$INSTDIR"
  Pop $hInstallPath
  ${NSD_CreateBrowseButton} -60u 37u 60u 15u "Обзор…"
  Pop $hInstallBrowse
  ${NSD_OnClick} $hInstallBrowse InstallBrowse
  nsDialogs::Show
FunctionEnd

Function InstallBrowse
  Pop $0
  ${NSD_GetText} $hInstallPath $0
  Push "Папка программы «${APP}»"
  Push "$0"
  Call SetupPickFolder
  Pop $0
  ${If} $0 != ""
    ; If a drive itself is selected, keep program files in their own folder.
    StrLen $1 $0
    ${If} $1 == 3
      StrCpy $0 "$0${APP}"
    ${EndIf}
    ${NSD_SetText} $hInstallPath "$0"
  ${EndIf}
FunctionEnd

Function DirLeave
  ${NSD_GetText} $hInstallPath $INSTDIR
  StrCpy $1 $INSTDIR 2 1
  StrLen $2 $INSTDIR
  ${If} $1 != ":\"
  ${OrIf} $2 < 4
    MessageBox MB_ICONEXCLAMATION "Укажите отдельную папку программы, например D:\Evalvium."
    Abort
  ${EndIf}
  System::Call 'kernel32::GetFullPathNameW(w "$INSTDIR", i ${NSIS_MAX_STRLEN}, w .r0, p 0) i .r2'
  ${If} $2 < 4
  ${OrIf} $2 >= ${NSIS_MAX_STRLEN}
    MessageBox MB_ICONEXCLAMATION "Укажите полный путь к отдельной папке программы."
    Abort
  ${EndIf}
  StrCpy $INSTDIR $0
  ; проверка записи: без неё установка «прошла», а файлов нет
  ClearErrors
  CreateDirectory "$INSTDIR"
  GetTempFileName $R8 "$INSTDIR"
  FileOpen $0 "$R8" w
  ${If} ${Errors}
    MessageBox MB_ICONEXCLAMATION "Нет доступа на запись в папку:$\r$\n$INSTDIR$\r$\n$\r$\nВыберите другую папку (например, внутри вашей папки пользователя или на диске D:) или установите для всех пользователей с правами администратора."
    Abort
  ${EndIf}
  FileClose $0
  Delete "$R8"
FunctionEnd

; Ищем только признаки профиля. Его настройки (в том числе зашифрованные)
; читает приложение, установщик их никогда не изменяет.
Function CheckProfile
  ${If} ${FileExists} "$R3\profile-mode.txt"
  ${OrIf} ${FileExists} "$R3\settings.json"
  ${OrIf} ${FileExists} "$R3\journal.json"
  ${OrIf} ${FileExists} "$R3\session.json"
  ${OrIf} ${FileExists} "$R3\vault.json"
  ${OrIf} ${FileExists} "$R3\moved_to.txt"
    StrCpy $HasProfile 1
  ${EndIf}
FunctionEnd

Function DetectExisting
  StrCpy $Upgrade 0
  StrCpy $HasProfile 0
  StrCpy $PreviousDir ""
  StrCpy $ExistingExe ""
  StrCpy $LegacyPsUninstall 0
  ${If} $AllUsers == 1
    ReadRegStr $PreviousDir HKLM "${REGKEY}" "InstallLocation"
    ReadRegStr $ExistingExe HKLM "${REGKEY}" "ExecutableName"
    ReadRegStr $R2 HKCU "${REGKEY}" "InstallLocation"
  ${Else}
    ReadRegStr $PreviousDir HKCU "${REGKEY}" "InstallLocation"
    ReadRegStr $ExistingExe HKCU "${REGKEY}" "ExecutableName"
    ReadRegStr $R2 HKLM "${REGKEY}" "InstallLocation"
  ${EndIf}
  ; A different scope may contain another user's install: never overwrite it.
  ${If} $R2 != ""
    SetErrorLevel 87
    Abort "Обнаружена установка в другой области. Обновите программу в прежнем режиме установки."
  ${EndIf}
  ${If} $PreviousDir != ""
    GetFullPathName $PreviousDir "$PreviousDir"
    GetFullPathName $R2 "$INSTDIR"
    ${If} $PreviousDir != $R2
      SetErrorLevel 87
      Abort "Для безопасного обновления используйте прежнюю папку приложения. Данные не переносятся установщиком."
    ${EndIf}
    ${If} $ExistingExe == ""
      StrCpy $ExistingExe "${LEGACY_EXE}"
      ${IfNot} ${FileExists} "$PreviousDir\${LEGACY_EXE}"
        ${If} ${FileExists} "$PreviousDir\ProverkaZadaniy.exe"
          StrCpy $ExistingExe "ProverkaZadaniy.exe"
        ${EndIf}
      ${EndIf}
    ${EndIf}
    ; Only these exact program filenames may be replaced/retired from a
    ; verified registry location. Never interpret registry text as a path.
    ${If} $ExistingExe != "${LEGACY_EXE}"
    ${AndIf} $ExistingExe != "ProverkaZadaniy.exe"
    ${AndIf} $ExistingExe != "Evalvium.exe"
    ${AndIf} $ExistingExe != "Evalvium-Checking.exe"
    ${AndIf} $ExistingExe != "Evalvium-Journal.exe"
      SetErrorLevel 87
      Abort "Неизвестный зарегистрированный файл программы."
    ${EndIf}
    ${IfNot} ${FileExists} "$PreviousDir\$ExistingExe"
      SetErrorLevel 87
      Abort "Зарегистрированный файл программы не найден."
    ${EndIf}
    ${If} $Bridge == 1
    ${AndIf} $ExistingExe != "${LEGACY_EXE}"
    ${AndIf} $ExistingExe != "ProverkaZadaniy.exe"
      SetErrorLevel 87
      Abort "Переходный установщик предназначен только для прежней версии."
    ${EndIf}
    ${If} $AllUsers == 1
      ${IfNot} ${FileExists} "$PreviousDir\allusers.flag"
        SetErrorLevel 87
        Abort "Несовпадение области установки."
      ${EndIf}
    ${ElseIf} ${FileExists} "$PreviousDir\allusers.flag"
      SetErrorLevel 87
      Abort "Несовпадение области установки."
    ${EndIf}
    ${If} $AllUsers == 0
      ReadRegStr $R7 HKCU "${REGKEY}" "UninstallString"
      ${If} $R7 == 'powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$PreviousDir\uninstall.ps1" -Uninstall'
        StrCpy $LegacyPsUninstall 1
      ${EndIf}
    ${EndIf}
    StrCpy $Upgrade 1
  ${Else}
    ${If} $Bridge == 1
      SetErrorLevel 87
      Abort "Предыдущая установка не найдена в реестре."
    ${EndIf}
    ${If} ${FileExists} "$INSTDIR\${LEGACY_EXE}"
    ${OrIf} ${FileExists} "$INSTDIR\ProverkaZadaniy.exe"
    ${OrIf} ${FileExists} "$INSTDIR\Evalvium.exe"
    ${OrIf} ${FileExists} "$INSTDIR\Evalvium-Checking.exe"
    ${OrIf} ${FileExists} "$INSTDIR\Evalvium-Journal.exe"
    ${OrIf} ${FileExists} "$INSTDIR\data_location.txt"
    ${OrIf} ${FileExists} "$INSTDIR\proverka-mode.txt"
      SetErrorLevel 87
      Abort "Папка содержит незарегистрированную программу или настройки. Выберите отдельную папку."
    ${EndIf}
  ${EndIf}
  StrCpy $R3 "$UserData\evalvium"
  Call CheckProfile
  StrCpy $R3 "$UserData\proverka"
  Call CheckProfile
  StrCpy $R3 "$UserData\ru.pspu.proverka"
  Call CheckProfile
  StrCpy $R3 "$INSTDIR\Данные"
  Call CheckProfile
  ${If} $DataCustom == 1
    StrCpy $R3 $DataDir
    Call CheckProfile
  ${EndIf}
  ClearErrors
FunctionEnd

!if "${EDITION}" == "full"
Function EditionPage
  Call DetectExisting
  ${If} $Upgrade == 1
  ${OrIf} $HasProfile == 1
    Abort
  ${EndIf}
  !insertmacro MUI_HEADER_TEXT "Режим работы" "В любой момент можно изменить в настройках без потери данных."
  nsDialogs::Create 1018
  Pop $0
  ${NSD_CreateRadioButton} 0 0 100% 14u "Полная версия"
  Pop $hFull
  ${NSD_CreateLabel} 12u 16u -12u 24u "Проверка работ и журнал группы вместе. Можно переносить оценки из результатов в журнал."
  Pop $0
  ${NSD_CreateRadioButton} 0 44u 100% 14u "Только журнал"
  Pop $hJournal
  ${NSD_CreateLabel} 12u 60u -12u 24u "Группы, посещаемость, оценки и ведомости. Без настройки нейросети и среды проверки."
  Pop $0
  ${NSD_CreateRadioButton} 0 88u 100% 14u "Только проверка"
  Pop $hChecking
  ${NSD_CreateLabel} 12u 104u -12u 24u "Задания, работы, проверка и отзывы. Без журнала и переноса оценок."
  Pop $0
  ${If} $Edition == "journal"
    ${NSD_Check} $hJournal
  ${ElseIf} $Edition == "checking"
    ${NSD_Check} $hChecking
  ${Else}
    ${NSD_Check} $hFull
  ${EndIf}
  nsDialogs::Show
FunctionEnd

Function EditionLeave
  ${NSD_GetState} $hJournal $0
  ${NSD_GetState} $hChecking $1
  ${If} $0 == ${BST_CHECKED}
    StrCpy $Edition "journal"
  ${ElseIf} $1 == ${BST_CHECKED}
    StrCpy $Edition "checking"
  ${Else}
    StrCpy $Edition "full"
  ${EndIf}
FunctionEnd
!endif

; ---------------------------------------------------------------- папка данных
Function DataPage
  Call DetectExisting
  ${If} $Upgrade == 1
  ${OrIf} $HasProfile == 1
  ${OrIf} $AllUsers == 1
    Abort
  ${EndIf}
  !insertmacro MUI_HEADER_TEXT "Где хранить данные" "Задания, работы студентов, журналы, результаты проверки и настройки."
  nsDialogs::Create 1018
  Pop $0
  ${If} $AllUsers == 1
    ${NSD_CreateRadioButton} 0 0 100% 14u "У каждого пользователя своя папка (%APPDATA%\evalvium) — рекомендуется"
  ${Else}
    ${NSD_CreateRadioButton} 0 0 100% 14u "В папке пользователя (%APPDATA%\evalvium) — рекомендуется"
  ${EndIf}
  Pop $hDataStd
  ${NSD_CreateRadioButton} 0 20u 100% 14u "В своей папке:"
  Pop $hDataOwn
  ${If} $DataDir == ""
    StrCpy $DataDir "D:\Evalvium — данные"
  ${EndIf}
  ${NSD_CreateDirRequest} 12u 36u -70u 13u "$DataDir"
  Pop $hDataPath
  ${NSD_OnChange} $hDataPath DataPathChanged
  ${NSD_CreateBrowseButton} -54u 35u 54u 15u "Обзор…"
  Pop $hDataBrowse
  ${NSD_OnClick} $hDataBrowse DataBrowse
  ${If} $AllUsers == 1
    ${NSD_CreateLabel} 0 58u 100% 60u "Для общей установки каждому пользователю нужен свой профиль. Данные не копируются и не объединяются при обновлении."
  ${Else}
    ${NSD_CreateLabel} 0 58u 100% 60u "Удобно, если на диске C: мало места или данные нужно хранить на другом диске. Папку и потом можно сменить в приложении: «Настройки → О программе → Сменить папку». При обычном удалении данные сохраняются; удалить их можно только явным выбором."
  ${EndIf}
  Pop $hDataNote
  ${If} $DataCustom == 1
    ${NSD_Check} $hDataOwn
  ${Else}
    ${NSD_Check} $hDataStd
  ${EndIf}
  nsDialogs::Show
FunctionEnd

Function DataPathChanged
  Pop $0
  ${NSD_Check} $hDataOwn
  ${NSD_Uncheck} $hDataStd
FunctionEnd

Function DataBrowse
  Pop $0
  ${NSD_GetText} $hDataPath $0
  Push "Папка для данных «${APP}»"
  Push "$0"
  Call SetupPickFolder
  Pop $0
  ${If} $0 != ""
    StrLen $1 $0
    ${If} $1 == 3
      StrCpy $0 "$0${APP} — данные"
    ${EndIf}
    ${NSD_SetText} $hDataPath "$0"
    ${NSD_Check} $hDataOwn
    ${NSD_Uncheck} $hDataStd
  ${EndIf}
FunctionEnd

Function DataLeave
  ${NSD_GetState} $hDataOwn $0
  ${If} $0 == ${BST_CHECKED}
    ${If} $AllUsers == 1
      MessageBox MB_ICONEXCLAMATION "Для установки всем пользователям данные должны оставаться в их отдельных профилях."
      Abort
    ${EndIf}
    ${NSD_GetText} $hDataPath $DataDir
    StrCpy $1 $DataDir 2 1
    StrLen $2 $DataDir
    ${If} $2 < 4
    ${OrIf} $1 != ":\"
      MessageBox MB_ICONEXCLAMATION "Укажите полный путь к папке, например D:\Evalvium — данные"
      Abort
    ${EndIf}
    ClearErrors
    CreateDirectory "$DataDir"
    GetTempFileName $R8 "$DataDir"
    FileOpen $2 "$R8" w
    ${If} ${Errors}
      MessageBox MB_ICONEXCLAMATION "Нет доступа на запись в папку:$\r$\n$DataDir$\r$\n$\r$\nВыберите другую."
      Abort
    ${EndIf}
    FileClose $2
    Delete "$R8"
    StrCpy $DataCustom 1
  ${Else}
    StrCpy $DataCustom 0
  ${EndIf}
FunctionEnd

Function FinishPre
  ${If} $Failed == 1
    Abort
  ${EndIf}
FunctionEnd

; ---------------------------------------------------------------- установка
; Snapshot only installation registry metadata, not settings, data or secrets.
!macro SnapshotValue ROOT NAME TYPE
  ClearErrors
  ReadReg${TYPE} $R7 ${ROOT} "${REGKEY}" "${NAME}"
  ${If} ${Errors}
    ClearErrors
    WriteINIStr "$Stage\registry.ini" "${NAME}" "Present" "0"
  ${Else}
    ClearErrors
    WriteINIStr "$Stage\registry.ini" "${NAME}" "Present" "1"
    WriteINIStr "$Stage\registry.ini" "${NAME}" "Value" "X$R7X"
  ${EndIf}
  ${If} ${Errors}
    StrCpy $InstallError "Не удалось сохранить параметры прежней установки."
    Call RollbackInstall
  ${EndIf}
!macroend
!macro RestoreValue ROOT NAME TYPE
  ReadINIStr $R7 "$Stage\registry.ini" "${NAME}" "Present"
  ${If} $R7 == "1"
    ReadINIStr $R7 "$Stage\registry.ini" "${NAME}" "Value"
    StrCpy $R7 "$R7" -1 1
    WriteReg${TYPE} ${ROOT} "${REGKEY}" "${NAME}" "$R7"
  ${ElseIf} $R7 == "0"
    DeleteRegValue ${ROOT} "${REGKEY}" "${NAME}"
  ${EndIf}
!macroend
!macro RegistryFields ACTION ROOT
  !insertmacro ${ACTION} ${ROOT} "DisplayName" "Str"
  !insertmacro ${ACTION} ${ROOT} "ExecutableName" "Str"
  !insertmacro ${ACTION} ${ROOT} "Edition" "Str"
  !insertmacro ${ACTION} ${ROOT} "DisplayVersion" "Str"
  !insertmacro ${ACTION} ${ROOT} "Publisher" "Str"
  !insertmacro ${ACTION} ${ROOT} "InstallLocation" "Str"
  !insertmacro ${ACTION} ${ROOT} "DisplayIcon" "Str"
  !insertmacro ${ACTION} ${ROOT} "URLInfoAbout" "Str"
  !insertmacro ${ACTION} ${ROOT} "HelpLink" "Str"
  !insertmacro ${ACTION} ${ROOT} "UninstallString" "Str"
  !insertmacro ${ACTION} ${ROOT} "QuietUninstallString" "Str"
  !insertmacro ${ACTION} ${ROOT} "NoModify" "DWORD"
  !insertmacro ${ACTION} ${ROOT} "NoRepair" "DWORD"
  !insertmacro ${ACTION} ${ROOT} "EstimatedSize" "DWORD"
!macroend
!macro WriteRegistration ROOT PARAMS
  WriteRegStr ${ROOT} "${REGKEY}" "DisplayName" "${TITLE}"
  WriteRegStr ${ROOT} "${REGKEY}" "ExecutableName" "${EXE}"
  WriteRegStr ${ROOT} "${REGKEY}" "Edition" "${EDITION}"
  WriteRegStr ${ROOT} "${REGKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr ${ROOT} "${REGKEY}" "Publisher" "Spezio"
  WriteRegStr ${ROOT} "${REGKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr ${ROOT} "${REGKEY}" "DisplayIcon" "${SHORTCUT_ICON},0"
  WriteRegStr ${ROOT} "${REGKEY}" "URLInfoAbout" "${SITE}"
  WriteRegStr ${ROOT} "${REGKEY}" "HelpLink" "https://t.me/ASpezio"
  WriteRegStr ${ROOT} "${REGKEY}" "UninstallString" '"$INSTDIR\${UNINSTALL}" ${PARAMS}'
  WriteRegStr ${ROOT} "${REGKEY}" "QuietUninstallString" '"$INSTDIR\${UNINSTALL}" ${PARAMS} /S'
  WriteRegDWORD ${ROOT} "${REGKEY}" "NoModify" 1
  WriteRegDWORD ${ROOT} "${REGKEY}" "NoRepair" 1
  WriteRegDWORD ${ROOT} "${REGKEY}" "EstimatedSize" "$0"
!macroend
; Rename within the destination volume. Keep any previous file in the unique
; staging directory until commit. Never truncate a prior binary.
!macro CommitFile NAME
  ${If} ${FileExists} "$Stage\${NAME}"
    ClearErrors
    ${If} ${FileExists} "$INSTDIR\${NAME}"
      Rename "$INSTDIR\${NAME}" "$Stage\previous-${NAME}"
      ${If} ${Errors}
        StrCpy $InstallError "Не удалось сохранить прежний файл ${NAME}."
        Call RollbackInstall
      ${EndIf}
    ${EndIf}
    Rename "$Stage\${NAME}" "$INSTDIR\${NAME}"
    ${If} ${Errors}
      StrCpy $InstallError "Не удалось разместить файл ${NAME}."
      Call RollbackInstall
    ${EndIf}
  ${EndIf}
!macroend
!macro RestoreFile NAME
  ${If} ${FileExists} "$Stage\previous-${NAME}"
    Delete "$INSTDIR\${NAME}"
    Rename "$Stage\previous-${NAME}" "$INSTDIR\${NAME}"
  ${ElseIfNot} ${FileExists} "$Stage\${NAME}"
    ; A missing staged file was successfully renamed into place.
    Delete "$INSTDIR\${NAME}"
  ${EndIf}
!macroend

Function RollbackInstall
  StrCpy $Failed 1
  ${If} $RegTouched == 1
    ${If} $HadRegistration == 1
      ${If} $AllUsers == 1
        !insertmacro RegistryFields RestoreValue HKLM
      ${Else}
        !insertmacro RegistryFields RestoreValue HKCU
      ${EndIf}
    ${ElseIf} $AllUsers == 1
      DeleteRegKey HKLM "${REGKEY}"
    ${Else}
      DeleteRegKey HKCU "${REGKEY}"
    ${EndIf}
  ${EndIf}
  ${If} $DeskTouched == 1
    Delete "$DESKTOP\${APP}.lnk"
    ${If} $DeskHad == 1
      CopyFiles /SILENT /FILESONLY "$Stage\desktop\${APP}.lnk" "$DESKTOP"
    ${EndIf}
  ${EndIf}
  ${If} $StartTouched == 1
    Delete "$SMPROGRAMS\${APP}.lnk"
    ${If} $StartHad == 1
      CopyFiles /SILENT /FILESONLY "$Stage\start\${APP}.lnk" "$SMPROGRAMS"
    ${EndIf}
  ${EndIf}
  ${If} $Prepared == 1
    !insertmacro RestoreFile "${EXE}"
    !insertmacro RestoreFile "ИНСТРУКЦИЯ.md"
    !insertmacro RestoreFile "${UNINSTALL}"
    !ifdef ICON_FILE
      !insertmacro RestoreFile "${ICON_FILE}"
    !endif
    ; Pointers are only staged if newly created. A failed upgrade never
    ; touches pre-existing pointers or profile bytes.
    ${If} ${FileExists} "$Stage\new-mode.flag"
      !insertmacro RestoreFile "proverka-mode.txt"
    ${EndIf}
    ${If} ${FileExists} "$Stage\new-data.flag"
      !insertmacro RestoreFile "data_location.txt"
    ${EndIf}
    ${If} ${FileExists} "$Stage\new-allusers.flag"
      !insertmacro RestoreFile "allusers.flag"
    ${EndIf}
  ${EndIf}
  ; Do not erase rollback copies automatically if restoring fails. The
  ; original legacy executable is still untouched and can be launched.
  DetailPrint "$InstallError"
  DetailPrint "Временные файлы восстановления: $Stage"
  SetErrorLevel 1
  Abort "$InstallError"
FunctionEnd

Section "!Приложение" SecMain
  SectionIn RO
  System::Call 'kernel32::CreateMutexW(p 0, i 0, w "Global\Evalvium-Setup-Upgrade") p .r0 ?e'
  Pop $1
  StrCpy $SetupMutex $0
  ${If} $SetupMutex == 0
  ${OrIf} $1 == 183
    SetErrorLevel 1618
    Abort "Уже запущен другой установщик Evalvium."
  ${EndIf}
  ; Reject portable profiles, junctions and a changed registry/path before
  ; extracting files. /S skips wizard pages but not these checks.
  ${If} ${FileExists} "$INSTDIR\evalvium-portable.json"
  ${OrIf} ${FileExists} "$INSTDIR\proverka-portable.json"
  ${OrIf} ${FileExists} "$INSTDIR\portable.txt"
  ${OrIf} ${FileExists} "$INSTDIR\Данные\settings.json"
    SetErrorLevel 87
    Abort "Папка содержит переносную копию. Выберите отдельную папку установки."
  ${EndIf}
  StrCpy $R4 $INSTDIR 2 1
  StrLen $R5 $INSTDIR
  ${If} $R4 != ":\"
  ${OrIf} $R5 < 4
    SetErrorLevel 87
    Abort "Укажите отдельную абсолютную папку программы, не корень диска."
  ${EndIf}
  Call DetectExisting
  ${If} $DataCustom == 1
    Push "$DataDir"
    Call SetupDirectoryKey
    Pop $R4
    Push "$INSTDIR"
    Call SetupDirectoryKey
    Pop $R5
    ${If} $R4 == $R5
      SetErrorLevel 87
      Abort "Папка данных должна отличаться от папки программы."
    ${EndIf}
  ${EndIf}
  ${If} $Upgrade == 1
  ${OrIf} $HasProfile == 1
    StrCpy $Edition "full"
  ${EndIf}
  ${If} $Upgrade == 1
  ${AndIf} $DataCustom == 1
    SetErrorLevel 87
    Abort "При обновлении путь данных не изменяется. Уберите параметр /DATA."
  ${EndIf}
  ; This is a closure check, not process termination: never terminate a running
  ; assessment or an unrelated process. Legacy and new binary may coexist
  ; on disk only while installing, under the same runtime singleton ID.
  ${If} $Upgrade == 1
    !insertmacro EnsureClosed "$INSTDIR\$ExistingExe"
    ; An unexpected second program image is not ours to overwrite. This
    ; catches interrupted/manual copies rather than deleting arbitrary files.
    ${If} $ExistingExe != "${EXE}"
    ${AndIf} ${FileExists} "$INSTDIR\${EXE}"
      SetErrorLevel 87
      Abort "В папке уже есть другой файл Evalvium. Сохраните его отдельно перед обновлением."
    ${EndIf}
  ${EndIf}
  !insertmacro EnsureClosed "$INSTDIR\${EXE}"
  ClearErrors
  CreateDirectory "$INSTDIR"
  System::Call 'kernel32::GetFileAttributesW(w "$INSTDIR") i .r4'
  IntOp $4 $4 & 0x400
  ${If} $4 <> 0
    SetErrorLevel 87
    Abort "Папка программы перенаправлена. Выберите обычный локальный каталог."
  ${EndIf}
  GetTempFileName $Stage "$INSTDIR"
  ${If} ${Errors}
    SetErrorLevel 1
    Abort "Не удалось создать временную папку установки."
  ${EndIf}
  Delete "$Stage"
  CreateDirectory "$Stage"
  ${If} ${Errors}
    SetErrorLevel 1
    Abort "Не удалось создать временную папку установки."
  ${EndIf}
  StrCpy $HadRegistration $Upgrade
  ; Write everything to the stage first. Existing app, metadata, data are
  ; untouched until the payload and the new uninstaller both exist.
  SetOutPath "$Stage"
  ClearErrors
  File "/oname=${EXE}" "..\dist\${PAYLOAD}"
  File "/oname=ИНСТРУКЦИЯ.md" "${MANUAL}"
  !ifdef ICON_FILE
    File "/oname=${ICON_FILE}" "${BRAND_ICON}"
  !endif
  WriteUninstaller "$Stage\${UNINSTALL}"
  ${If} ${Errors}
  ${OrIfNot} ${FileExists} "$Stage\${EXE}"
  ${OrIfNot} ${FileExists} "$Stage\${UNINSTALL}"
    StrCpy $InstallError "Не удалось распаковать программу."
    Call RollbackInstall
  ${EndIf}
  ; No data migration. Preserve legacy mode/data pointers byte for byte.
  ${IfNot} ${FileExists} "$INSTDIR\proverka-mode.txt"
    ClearErrors
    FileOpen $0 "$Stage\new-mode.flag" w
    FileClose $0
    FileOpen $0 "$Stage\proverka-mode.txt" w
    FileWrite $0 "$Edition"
    FileClose $0
    ${If} ${Errors}
      StrCpy $InstallError "Не удалось сохранить начальный режим."
      Call RollbackInstall
    ${EndIf}
  ${EndIf}
  ${If} $Upgrade == 0
  ${AndIf} $DataCustom == 1
    ClearErrors
    CreateDirectory "$DataDir"
    FileOpen $0 "$Stage\new-data.flag" w
    FileClose $0
    FileOpen $0 "$Stage\data_location.txt" w
    FileWriteWord $0 0xFEFF
    FileWriteUTF16LE $0 "$DataDir"
    FileClose $0
    ${If} ${Errors}
      StrCpy $InstallError "Не удалось сохранить путь к данным."
      Call RollbackInstall
    ${EndIf}
  ${EndIf}
  ${If} $AllUsers == 1
  ${AndIfNot} ${FileExists} "$INSTDIR\allusers.flag"
    ClearErrors
    FileOpen $0 "$Stage\new-allusers.flag" w
    FileClose $0
    FileOpen $0 "$Stage\allusers.flag" w
    FileClose $0
    ${If} ${Errors}
      StrCpy $InstallError "Не удалось сохранить область установки."
      Call RollbackInstall
    ${EndIf}
  ${EndIf}
  ${If} $HadRegistration == 1
    ${If} $AllUsers == 1
      !insertmacro RegistryFields SnapshotValue HKLM
    ${Else}
      !insertmacro RegistryFields SnapshotValue HKCU
    ${EndIf}
    ${IfNot} ${FileExists} "$Stage\registry.ini"
      StrCpy $InstallError "Не удалось сохранить параметры прежней установки."
      Call RollbackInstall
    ${EndIf}
  ${EndIf}
  StrCpy $Prepared 1
  SetOutPath "$INSTDIR"
  !insertmacro CommitFile "${EXE}"
  !insertmacro CommitFile "ИНСТРУКЦИЯ.md"
  !insertmacro CommitFile "${UNINSTALL}"
  !ifdef ICON_FILE
    !insertmacro CommitFile "${ICON_FILE}"
  !endif
  !insertmacro CommitFile "proverka-mode.txt"
  !insertmacro CommitFile "data_location.txt"
  !insertmacro CommitFile "allusers.flag"
  ; Register only after the new image exists. No registry key in another
  ; scope gets deleted; the same uninstall identity supports old upgrades.
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  ClearErrors
  StrCpy $RegTouched 1
  ${If} $AllUsers == 1
    !insertmacro WriteRegistration HKLM "/ALLUSERS"
  ${Else}
    !insertmacro WriteRegistration HKCU ""
  ${EndIf}
  ${If} ${Errors}
    StrCpy $InstallError "Не удалось зарегистрировать приложение."
    Call RollbackInstall
  ${EndIf}
  Call CommitShortcuts
  ; Commit point: new EXE, uninstaller, registry and requested shortcuts
  ; exist. Now and only now retire the previously registered image.
  ${If} $Upgrade == 1
    ${If} $ExistingExe != "${EXE}"
      Delete "$INSTDIR\$ExistingExe"
      ${If} ${FileExists} "$INSTDIR\$ExistingExe"
        DetailPrint "Прежний exe занят; сохранён на диске: $ExistingExe"
      ${EndIf}
    ${EndIf}
    Delete "$INSTDIR\${LEGACY_UNINSTALL}"
    ${If} $LegacyPsUninstall == 1
      Delete "$INSTDIR\uninstall.ps1"
      Delete "$INSTDIR\install.json"
    ${EndIf}
    Delete "$INSTDIR\Proverka-Journal.ico"
    Delete "$INSTDIR\Proverka-Checking.ico"
  ${EndIf}
  !if "${EDITION}" != "journal"
    Delete "$INSTDIR\Evalvium-Journal.ico"
  !endif
  !if "${EDITION}" != "checking"
    Delete "$INSTDIR\Evalvium-Checking.ico"
  !endif
  ; Delete only the known files created in the generated stage directory.
  Delete "$Stage\previous-${EXE}"
  Delete "$Stage\previous-ИНСТРУКЦИЯ.md"
  Delete "$Stage\previous-${UNINSTALL}"
  !ifdef ICON_FILE
    Delete "$Stage\previous-${ICON_FILE}"
  !endif
  Delete "$Stage\registry.ini"
  Delete "$Stage\new-mode.flag"
  Delete "$Stage\new-data.flag"
  Delete "$Stage\new-allusers.flag"
  Delete "$Stage\desktop\${APP}.lnk"
  Delete "$Stage\start\${APP}.lnk"
  RMDir "$Stage\desktop"
  RMDir "$Stage\start"
  RMDir "$Stage"
  StrCpy $Stage ""
SectionEnd

; Sections retain the public selection UI; writes happen in one transaction
; above, using their selected state.
Section "Ярлык на рабочем столе" SecDesktop
SectionEnd
Section "Ярлык в меню «Пуск»" SecStart
SectionEnd

Function CommitShortcuts
  SectionGetFlags ${SecDesktop} $0
  IntOp $0 $0 & ${SF_SELECTED}
  ${If} $0 != 0
  ${OrIf} ${FileExists} "$DESKTOP\${LEGACY_APP}.lnk"
  ${OrIf} ${FileExists} "$DESKTOP\${APP}.lnk"
    StrCpy $DeskHad 0
    ${If} ${FileExists} "$DESKTOP\${APP}.lnk"
      ClearErrors
      CreateDirectory "$Stage\desktop"
      CopyFiles /SILENT /FILESONLY "$DESKTOP\${APP}.lnk" "$Stage\desktop"
      ${If} ${Errors}
        StrCpy $InstallError "Не удалось сохранить прежний ярлык рабочего стола."
        Call RollbackInstall
      ${EndIf}
      StrCpy $DeskHad 1
    ${EndIf}
    StrCpy $DeskTouched 1
    ClearErrors
    CreateShortcut "$DESKTOP\${APP}.lnk" "$INSTDIR\${EXE}" "" "${SHORTCUT_ICON}" 0
    ${If} ${Errors}
      StrCpy $InstallError "Не удалось создать ярлык рабочего стола."
      Call RollbackInstall
    ${EndIf}
  ${EndIf}
  SectionGetFlags ${SecStart} $0
  IntOp $0 $0 & ${SF_SELECTED}
  ${If} $0 != 0
  ${OrIf} ${FileExists} "$SMPROGRAMS\${LEGACY_APP}.lnk"
  ${OrIf} ${FileExists} "$SMPROGRAMS\${APP}.lnk"
    StrCpy $StartHad 0
    ${If} ${FileExists} "$SMPROGRAMS\${APP}.lnk"
      ClearErrors
      CreateDirectory "$Stage\start"
      CopyFiles /SILENT /FILESONLY "$SMPROGRAMS\${APP}.lnk" "$Stage\start"
      ${If} ${Errors}
        StrCpy $InstallError "Не удалось сохранить прежний ярлык меню «Пуск»."
        Call RollbackInstall
      ${EndIf}
      StrCpy $StartHad 1
    ${EndIf}
    StrCpy $StartTouched 1
    ClearErrors
    CreateShortcut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\${EXE}" "" "${SHORTCUT_ICON}" 0
    ${If} ${Errors}
      StrCpy $InstallError "Не удалось создать ярлык меню «Пуск»."
      Call RollbackInstall
    ${EndIf}
  ${EndIf}
  ; Legacy shortcuts are retired only after all requested new links exist.
  ${If} $Upgrade == 1
    ${If} $DeskTouched == 1
      Delete "$DESKTOP\${LEGACY_APP}.lnk"
    ${EndIf}
    ${If} $StartTouched == 1
      Delete "$SMPROGRAMS\${LEGACY_APP}.lnk"
    ${EndIf}
  ${EndIf}
FunctionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMain} "Само приложение и инструкция."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} "Значок «${APP}» на рабочем столе."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecStart} "Значок в меню «Пуск» — приложение можно найти поиском Windows."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

; ---------------------------------------------------------------- удаление
Function un.onInit
  SetRegView 64
  StrCpy $UnAll 0
  ${If} ${FileExists} "$INSTDIR\allusers.flag"
    StrCpy $UnAll 1
  ${EndIf}
  ${If} $UnAll == 1
    !insertmacro CheckAdmin $IsAdmin
    ${If} $IsAdmin == 0
      ${If} ${Silent}
        SetErrorLevel 740
        Abort
      ${EndIf}
      ; программа удаления запущена без прав — перезапускаем её с правами администратора
      ClearErrors
      ExecShell "runas" "$INSTDIR\${UNINSTALL}" "/ALLUSERS"
      ${If} ${Errors}
        MessageBox MB_ICONEXCLAMATION "Приложение установлено для всех пользователей — для удаления нужны права администратора."
      ${EndIf}
      Abort
    ${EndIf}
    SetShellVarContext all
  ${Else}
    SetShellVarContext current
  ${EndIf}
  ${If} $UnAll == 1
    ReadRegStr $R2 HKLM "${REGKEY}" "InstallLocation"
    ReadRegStr $R3 HKLM "${REGKEY}" "ExecutableName"
  ${Else}
    ReadRegStr $R2 HKCU "${REGKEY}" "InstallLocation"
    ReadRegStr $R3 HKCU "${REGKEY}" "ExecutableName"
  ${EndIf}
  GetFullPathName $R2 "$R2"
  GetFullPathName $R4 "$INSTDIR"
  ${If} $R2 != $R4
  ${OrIf} $R3 != "${EXE}"
    SetErrorLevel 87
    Abort "Это не программа удаления текущей зарегистрированной версии."
  ${EndIf}
  System::Call 'kernel32::CreateMutexW(p 0, i 0, w "Global\Evalvium-Setup-Upgrade") p .r0 ?e'
  Pop $1
  StrCpy $SetupMutex $0
  ${If} $SetupMutex == 0
  ${OrIf} $1 == 183
    SetErrorLevel 1618
    Abort "Уже запущен другой установщик Evalvium."
  ${EndIf}
FunctionEnd

Section /o "un.Сохранить копию данных в «Документы»" UnSecBackup
  IfSilent un_backup_skip
  ; копию делает само приложение (оно знает, где лежат данные и как их прочитать)
  SetShellVarContext current
  !insertmacro EnsureClosed "$INSTDIR\${EXE}"
  ; свободное имя: «… копия данных», «… копия данных 2», …
  StrCpy $BackupPath "$DOCUMENTS\Evalvium — копия данных"
  StrCpy $1 1
  name_loop:
  ${If} ${FileExists} "$BackupPath.proverka"
  ${OrIf} ${FileExists} "$BackupPath\*.*"
    IntOp $1 $1 + 1
    StrCpy $BackupPath "$DOCUMENTS\Evalvium — копия данных $1"
    IntCmp $1 99 0 name_loop
  ${EndIf}
  DetailPrint "Сохраняю копию данных…"
  ClearErrors
  ExecWait '"$INSTDIR\${EXE}" --backup-data "$BackupPath"' $0
  ${If} ${Errors}
  ${OrIf} $0 != 0
  ${OrIfNot} ${FileExists} "$BackupPath\Состав копии.txt"
    DetailPrint "Копию данных сохранить не удалось (код $0)"
    SetErrorLevel 1
    Abort "Удаление прервано: копия данных не сохранена."
  ${EndIf}
  DetailPrint "Копия данных: $BackupPath"
  ${IfNot} ${Silent}
    MessageBox MB_ICONINFORMATION "Копия данных сохранена:$\r$\n$BackupPath$\r$\n$\r$\nПорядок восстановления указан в файле «Состав копии.txt»."
  ${EndIf}
  ${If} $UnAll == 1
    SetShellVarContext all
  ${EndIf}
  un_backup_skip:
SectionEnd

Section "un.Приложение" UnSecApp
  SectionIn RO
  !insertmacro EnsureClosed "$INSTDIR\${EXE}"
  Delete "$DESKTOP\${APP}.lnk"
  Delete "$SMPROGRAMS\${APP}.lnk"
  Delete "$DESKTOP\${LEGACY_APP}.lnk"
  Delete "$SMPROGRAMS\${LEGACY_APP}.lnk"
SectionEnd

Section /o "un.Удалить все данные: задания, работы, журналы, настройки" UnSecData
  IfSilent un_data_skip
  ; данные этого пользователя (и перенесённую или выбранную папку — только свои файлы) удаляет само приложение
  DetailPrint "Удаляю данные…"
  ClearErrors
  ExecWait '"$INSTDIR\${EXE}" --wipe-data' $0
  ${If} ${Errors}
  ${OrIf} $0 != 0
    SetErrorLevel 1
    Abort "Не удалось удалить данные."
  ${EndIf}
  SetShellVarContext current
  RMDir /r "$LOCALAPPDATA\${AUMID}"
  ; Другие профили не входят в резервную копию текущего пользователя.
  ${If} $UnAll == 1
    SetShellVarContext all
  ${EndIf}
  un_data_skip:
SectionEnd

Section "-un.Файлы программы"
  ; файл может быть ещё занят (только что закрытая программа, антивирус) — повторяем до 10 раз
  StrCpy $0 0
  del_exe:
  Delete "$INSTDIR\${EXE}"
  IfFileExists "$INSTDIR\${EXE}" 0 del_exe_ok
  IntOp $0 $0 + 1
  IntCmp $0 10 del_exe_ok
  Sleep 500
  Goto del_exe
  del_exe_ok:
  Delete "$INSTDIR\${EXE}.old"
  Delete "$INSTDIR\${EXE}.new"
  Delete "$INSTDIR\ИНСТРУКЦИЯ.md"
  Delete "$INSTDIR\Evalvium-Journal.ico"
  Delete "$INSTDIR\Evalvium-Checking.ico"
  Delete "$INSTDIR\data_location.txt"
  Delete "$INSTDIR\proverka-mode.txt"
  Delete "$INSTDIR\allusers.flag"
  Delete "$INSTDIR\${UNINSTALL}"
  ; без /r: если папку выбрали неудачно (например, D:\), чужие файлы не пострадают
  RMDir "$INSTDIR"
  ${If} $UnAll == 1
    DeleteRegKey HKLM "${REGKEY}"
  ${Else}
    DeleteRegKey HKCU "${REGKEY}"
  ${EndIf}
  DeleteRegKey HKCU "Software\Classes\AppUserModelId\${AUMID}"
SectionEnd

!insertmacro MUI_UNFUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${UnSecBackup} "Перед удалением всё — задания, работы, журналы, настройки — сохраняется одним файлом .proverka в «Документы». Его можно загрузить после новой установки."
  !insertmacro MUI_DESCRIPTION_TEXT ${UnSecApp} "Сама программа, ярлыки и запись в «Приложениях»."
  !insertmacro MUI_DESCRIPTION_TEXT ${UnSecData} "Задания, работы студентов, журналы, результаты проверки, настройки и файл ключа шифрования. Без этого пункта данные останутся и подхватятся при новой установке."
!insertmacro MUI_UNFUNCTION_DESCRIPTION_END
