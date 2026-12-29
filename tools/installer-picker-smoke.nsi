; Disposable native UI fixture: no installation, registry or profile writes.
Unicode true
RequestExecutionLevel user
!include "nsDialogs.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "setup-folder-picker.nsh"
Name "Evalvium Picker QA"
!ifndef PICKER_OUT
  !define PICKER_OUT "picker-smoke.exe"
!endif
OutFile "${PICKER_OUT}"
Page custom PickerPage
Page instfiles
Var hEdit
Var hBrowse
Function PickerPage
  nsDialogs::Create 1018
  Pop $0
  ${NSD_CreateLabel} 0 0 100% 20u "Disposable folder picker test"
  Pop $0
  ${NSD_CreateDirRequest} 0 30u -70u 14u "$EXEDIR\missing\child"
  Pop $hEdit
  ${NSD_CreateBrowseButton} -60u 30u 60u 15u "Browse"
  Pop $hBrowse
  ${NSD_OnClick} $hBrowse TestBrowse
  nsDialogs::Show
FunctionEnd
Function TestBrowse
  Pop $0
  ${NSD_GetText} $hEdit $0
  Push "Choose test folder"
  Push "$0"
  Call SetupPickFolder
  Pop $0
  ${If} $0 != ""
    ${NSD_SetText} $hEdit "$0"
  ${EndIf}
  FileOpen $1 "$EXEDIR\picker-result.txt" w
  FileWriteUTF16LE /BOM $1 "$0"
  FileClose $1
FunctionEnd
Section
SectionEnd
