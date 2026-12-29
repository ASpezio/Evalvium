; Modern Windows folder selection shared by program and data pages.
; Input: title, then initial path on the stack. Output: chosen path or "".
; Browse never creates a folder; the page's ordinary validation does that.
; Uses $0..$9 and $R0..$R1 as scratch.
Function SetupPickFolder
  Pop $0
  Pop $1
  StrCpy $R0 $1 ; title
  ; The typed path may not exist yet. Start at its nearest existing parent
  ; instead of seeding the Shell dialog with an invalid folder.
  StrCpy $2 $0 2 1
  ${If} $2 == ":\"
    System::Call 'kernel32::GetFullPathNameW(w r0, i ${NSIS_MAX_STRLEN}, w .r3, p 0) i .r2'
    ${If} $2 >= 3
    ${AndIf} $2 < ${NSIS_MAX_STRLEN}
      StrCpy $0 $3
    ${Else}
      StrCpy $0 "$PROFILE"
    ${EndIf}
    ${Do}
      System::Call 'kernel32::GetFileAttributesW(w r0) i .r2'
      ${If} $2 <> -1
        IntOp $2 $2 & 0x10
        ${If} $2 <> 0
          ${ExitDo}
        ${EndIf}
      ${EndIf}
      StrLen $2 $0
      ${If} $2 <= 3
        StrCpy $0 "$PROFILE"
        ${ExitDo}
      ${EndIf}
      ${GetParent} "$0" $3
      ${If} $3 == $0
      ${OrIf} $3 == ""
        StrCpy $0 "$PROFILE"
        ${ExitDo}
      ${EndIf}
      StrCpy $0 $3
      StrLen $2 $0
      ${If} $2 == 2
        StrCpy $0 "$0\"
      ${EndIf}
    ${Loop}
  ${Else}
    StrCpy $0 "$PROFILE"
  ${EndIf}
  StrCpy $R1 $0 ; existing initial folder for fallback
  StrCpy $1 0 ; IFileOpenDialog
  StrCpy $5 0 ; IShellItem
  StrCpy $8 0 ; COM-owned output string
  StrCpy $3 "error"
  System::Call 'ole32::CoInitializeEx(p 0, i 2) i .r4'
  ${If} $4 < 0
    Goto picker_fallback
  ${EndIf}
  System::Call 'ole32::CoCreateInstance(g "{DC1C5A9C-E88A-4DDE-A5A1-60F82A20AEF7}", p 0, i 1, g "{D57C7288-D4AD-4768-BE02-9D969532D960}", *p .r1) i .r9'
  ${If} $9 < 0
  ${OrIf} $1 P= 0
    Goto picker_cleanup
  ${EndIf}
  ; IFileDialog::GetOptions / SetOptions; pick real local filesystem folders,
  ; preserve the usual Explorer navigation and avoid changing the process CWD.
  System::Call '$1->10(*i .r6) i .r9'
  ${If} $9 < 0
    Goto picker_cleanup
  ${EndIf}
  IntOp $6 $6 | 0x868
  System::Call '$1->9(i r6) i .r9'
  ${If} $9 < 0
    Goto picker_cleanup
  ${EndIf}
  System::Call '$1->17(w "$R0") i .r9' ; SetTitle
  ; The initial path is a convenience, never a restriction on navigation.
  System::Call 'shell32::SHCreateItemFromParsingName(w "$R1", p 0, g "{43826D1E-E718-42EE-BC55-A1E261C37BFE}", *p .r5) i .r9'
  ${If} $9 >= 0
  ${AndIf} $5 P<> 0
    System::Call '$1->12(p r5) i .r9' ; SetFolder
    System::Call '$5->2() i'
    StrCpy $5 0
  ${EndIf}
  System::Call '$1->3(p $HWNDPARENT) i .r9' ; Show, modal to the installer
  ${If} $9 = -2147023673 ; HRESULT_FROM_WIN32(ERROR_CANCELLED)
    StrCpy $3 ""
    Goto picker_cleanup
  ${EndIf}
  ${If} $9 < 0
    Goto picker_cleanup
  ${EndIf}
  System::Call '$1->20(*p .r5) i .r9' ; GetResult
  ${If} $9 < 0
  ${OrIf} $5 P= 0
    Goto picker_cleanup
  ${EndIf}
  System::Call '$5->5(i 0x80058000, *p .r8) i .r9' ; SIGDN_FILESYSPATH
  ${If} $9 < 0
  ${OrIf} $8 P= 0
    Goto picker_cleanup
  ${EndIf}
  System::Call 'kernel32::lstrlenW(p r8) i .r9'
  ${If} $9 > 0
  ${AndIf} $9 < ${NSIS_MAX_STRLEN}
    System::Call 'kernel32::lstrcpynW(w .r0, p r8, i ${NSIS_MAX_STRLEN}) p'
    StrCpy $3 $0
  ${EndIf}
  picker_cleanup:
    ${If} $8 P<> 0
      System::Call 'ole32::CoTaskMemFree(p r8)'
    ${EndIf}
    ${If} $5 P<> 0
      System::Call '$5->2() i'
    ${EndIf}
    ${If} $1 P<> 0
      System::Call '$1->2() i'
    ${EndIf}
    System::Call 'ole32::CoUninitialize()'
    ${If} $3 != "error"
      Push "$3"
      Return
    ${EndIf}
  picker_fallback:
    ; Legacy Shell dialog as a fallback for an unavailable COM picker; start
    ; at a valid directory. Cancel never changes the original edit field.
    nsDialogs::SelectFolderDialog "$R0" "$R1"
    Pop $3
    ${If} $3 == "error"
      StrCpy $3 ""
    ${EndIf}
    Push "$3"
FunctionEnd
