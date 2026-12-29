!define CLASSES "Software\Classes"
!define WINDOWS "Software\Microsoft\Windows\CurrentVersion"

; Only ever names what is Feiye's own: people may install into a folder that holds other things.
!macro REMOVE_PROGRAM DIR
  Delete "${DIR}\${MAINBINARYNAME}.exe"
  Delete "${DIR}\uninstall.exe"
  ${If} ${FileExists} "${DIR}\dependencies\licenses\Feiye.txt"
    RMDir /r "${DIR}\dependencies"
  ${EndIf}
  !insertmacro REMOVE_OLD_LAYOUT "${DIR}"
!macroend

!macro REMOVE_OLD_LAYOUT DIR
  ${If} ${FileExists} "${DIR}\licenses\Feiye.txt"
    RMDir /r "${DIR}\licenses"
    Delete "${DIR}\pdfium.dll"
  ${EndIf}
!macroend

!macro REMOVE_CACHE DIR
  StrCpy $R1 0
  ${Do}
    RMDir /r "${DIR}\data\window"
    RMDir /r "${DIR}\data\engine"
    ${IfNot} ${FileExists} "${DIR}\data\window"
    ${AndIfNot} ${FileExists} "${DIR}\data\engine"
      ${ExitDo}
    ${EndIf}
    Sleep 250
    IntOp $R1 $R1 + 1
  ${LoopUntil} $R1 >= 40
  RMDir "${DIR}\data"
!macroend

!macro REMOVE_DATA DIR
  !insertmacro REMOVE_CACHE "${DIR}"
  RMDir /r "${DIR}\data\recovery"
  RMDir "${DIR}\data"
  Delete "${DIR}\settings.json"
  Delete "${DIR}\settings.json.feiye-tmp"
  Delete "${DIR}\settings.unreadable.json"
!macroend

!macro REMOVE_DOWNLOADS
  FindFirst $R1 $R2 "$TEMP\${PRODUCTNAME}-*-updater-*"
  ${DoWhile} $R2 != ""
    RMDir /r "$TEMP\$R2"
    FindNext $R1 $R2
  ${Loop}
  FindClose $R1
!macroend

!macro REMOVE_PUBLISHER_KEY
  DeleteRegKey SHCTX "${MANUPRODUCTKEY}"
  DeleteRegKey /ifnosubkeys /ifnovalues SHCTX "${MANUKEY}"
!macroend

; What Windows itself noted down about the app.
!macro FORGET_USE PROGRAM
  DeleteRegValue HKCU "${WINDOWS}\Explorer\FileExts\.pdf\OpenWithProgids" "${PRODUCTNAME}.pdf"
  DeleteRegValue HKCU "${WINDOWS}\ApplicationAssociationToasts" "${PRODUCTNAME}.pdf_.pdf"
  DeleteRegValue HKCU "${WINDOWS}\Explorer\FeatureUsage\AppSwitched" "${BUNDLEID}"
  DeleteRegValue HKCU "${WINDOWS}\Explorer\FeatureUsage\AppSwitched" "${PROGRAM}"
  DeleteRegValue HKCU "${WINDOWS}\Search\JumplistData" "${BUNDLEID}"
  DeleteRegKey HKCU "${WINDOWS}\Start\TileProperties\W~${BUNDLEID}"
  DeleteRegValue HKCU "${CLASSES}\Local Settings\Software\Microsoft\Windows\Shell\MuiCache" "${PROGRAM}.FriendlyAppName"
  DeleteRegValue HKCU "${CLASSES}\Local Settings\Software\Microsoft\Windows\Shell\MuiCache" "${PROGRAM}.ApplicationCompany"
  DeleteRegValue HKCU "Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Compatibility Assistant\Store" "${PROGRAM}"
!macroend

!macro NSIS_HOOK_PREINSTALL
  Call GetPreviousInstallLocation
!macroend

!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr SHCTX "${CLASSES}\${PRODUCTNAME}.pdf" "" "PDF Document"
  WriteRegStr SHCTX "${CLASSES}\${PRODUCTNAME}.pdf\DefaultIcon" "" '"$INSTDIR\${MAINBINARYNAME}.exe",0'
  WriteRegStr SHCTX "${CLASSES}\${PRODUCTNAME}.pdf\shell" "" "open"
  WriteRegStr SHCTX "${CLASSES}\${PRODUCTNAME}.pdf\shell\open" "" "Open with ${PRODUCTNAME}"
  WriteRegStr SHCTX "${CLASSES}\${PRODUCTNAME}.pdf\shell\open\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" "%1"'
  WriteRegStr SHCTX "${CLASSES}\.pdf\OpenWithProgids" "${PRODUCTNAME}.pdf" ""
  ; Installing takes PDF files over and remembers whose they were. Updating leaves a choice made since then alone.
  ${If} $UpdateMode <> 1
    ReadRegStr $R0 SHCTX "${CLASSES}\.pdf" ""
    ${If} $R0 != "${PRODUCTNAME}.pdf"
      WriteRegStr SHCTX "${CLASSES}\.pdf" "${PRODUCTNAME}.pdf_backup" "$R0"
      WriteRegStr SHCTX "${CLASSES}\.pdf" "" "${PRODUCTNAME}.pdf"
    ${EndIf}
  ${EndIf}
  WriteRegStr SHCTX "Software\${PRODUCTNAME}\Capabilities" "ApplicationName" "${PRODUCTNAME}"
  WriteRegStr SHCTX "Software\${PRODUCTNAME}\Capabilities" "ApplicationDescription" "Fast, private PDF viewer and editor"
  WriteRegStr SHCTX "Software\${PRODUCTNAME}\Capabilities\FileAssociations" ".pdf" "${PRODUCTNAME}.pdf"
  WriteRegStr SHCTX "Software\RegisteredApplications" "${PRODUCTNAME}" "Software\${PRODUCTNAME}\Capabilities"
  !insertmacro UPDATEFILEASSOC

  !insertmacro REMOVE_PUBLISHER_KEY
  !insertmacro REMOVE_OLD_LAYOUT "$INSTDIR"
  !insertmacro REMOVE_DOWNLOADS

  ${If} $PreviousInstallDir != ""
  ${AndIf} $PreviousInstallDir != $INSTDIR
  ${AndIf} ${FileExists} "$PreviousInstallDir\*"
    !insertmacro CheckIfAppIsRunning "$PreviousInstallDir\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
    ${If} ${FileExists} "$PreviousInstallDir\settings.json"
    ${AndIfNot} ${FileExists} "$INSTDIR\settings.json"
      ClearErrors
      CreateDirectory "$INSTDIR\data"
      CopyFiles /SILENT "$PreviousInstallDir\settings.json" "$INSTDIR"
      ${If} ${FileExists} "$PreviousInstallDir\data\recovery\*"
        CopyFiles /SILENT "$PreviousInstallDir\data\recovery" "$INSTDIR\data"
      ${EndIf}
      ${IfNot} ${Errors}
        !insertmacro REMOVE_DATA "$PreviousInstallDir"
      ${EndIf}
    ${EndIf}
    !insertmacro REMOVE_PROGRAM "$PreviousInstallDir"
    RMDir "$PreviousInstallDir"
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    ReadRegStr $R0 SHCTX "${CLASSES}\.pdf" ""
    ReadRegStr $R1 SHCTX "${CLASSES}\.pdf" "${PRODUCTNAME}.pdf_backup"
    ${If} $R0 == "${PRODUCTNAME}.pdf"
      ${If} $R1 == ""
      ${OrIf} $R1 == "${PRODUCTNAME}.pdf"
        DeleteRegValue SHCTX "${CLASSES}\.pdf" ""
      ${Else}
        WriteRegStr SHCTX "${CLASSES}\.pdf" "" "$R1"
      ${EndIf}
    ${EndIf}
    DeleteRegValue SHCTX "${CLASSES}\.pdf" "${PRODUCTNAME}.pdf_backup"
    DeleteRegValue SHCTX "${CLASSES}\.pdf\OpenWithProgids" "${PRODUCTNAME}.pdf"
    DeleteRegKey /ifnosubkeys /ifnovalues SHCTX "${CLASSES}\.pdf\OpenWithProgids"
    DeleteRegKey /ifnosubkeys /ifnovalues SHCTX "${CLASSES}\.pdf"
    DeleteRegKey SHCTX "${CLASSES}\${PRODUCTNAME}.pdf"
    DeleteRegKey SHCTX "${CLASSES}\Applications\${MAINBINARYNAME}.exe"
    DeleteRegValue SHCTX "Software\RegisteredApplications" "${PRODUCTNAME}"
    DeleteRegKey SHCTX "Software\${PRODUCTNAME}"
    !insertmacro REMOVE_PUBLISHER_KEY

    !insertmacro FORGET_USE "$INSTDIR\${MAINBINARYNAME}.exe"
    !insertmacro UPDATEFILEASSOC

    !insertmacro REMOVE_OLD_LAYOUT "$INSTDIR"
    !insertmacro REMOVE_DOWNLOADS
    ${If} $DeleteAppDataCheckboxState = 1
      !insertmacro REMOVE_DATA "$INSTDIR"
    ${Else}
      !insertmacro REMOVE_CACHE "$INSTDIR"
      !insertmacro REMOVE_CACHE "$APPDATA\${BUNDLEID}"
    ${EndIf}
    RMDir "$INSTDIR"
  ${EndIf}
!macroend
