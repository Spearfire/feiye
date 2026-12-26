; Makes the app show up under "Open with" and in Settings > Default apps. Current user only.
!define FEIYE_PROGID "Feiye.pdf"
!define FEIYE_KEY "Software\Feiye"

!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr SHCTX "Software\Classes\.pdf\OpenWithProgids" "${FEIYE_PROGID}" ""
  WriteRegStr SHCTX "${FEIYE_KEY}\Capabilities" "ApplicationName" "Feiye"
  WriteRegStr SHCTX "${FEIYE_KEY}\Capabilities" "ApplicationDescription" "Fast, private PDF viewer and editor"
  WriteRegStr SHCTX "${FEIYE_KEY}\Capabilities\FileAssociations" ".pdf" "${FEIYE_PROGID}"
  WriteRegStr SHCTX "Software\RegisteredApplications" "Feiye" "${FEIYE_KEY}\Capabilities"
  !insertmacro UPDATEFILEASSOC
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; Leave registration alone while an update replaces the app.
  ${If} $UpdateMode <> 1
    DeleteRegValue SHCTX "Software\Classes\.pdf\OpenWithProgids" "${FEIYE_PROGID}"
    DeleteRegValue SHCTX "Software\RegisteredApplications" "Feiye"
    DeleteRegKey SHCTX "${FEIYE_KEY}\Capabilities"
    DeleteRegKey /ifempty SHCTX "${FEIYE_KEY}"
    ; A reinstall makes the installer remember our own entry as "the previous app". Never leave it behind.
    ReadRegStr $0 SHCTX "Software\Classes\.pdf" ""
    ${If} $0 == "${FEIYE_PROGID}"
      DeleteRegValue SHCTX "Software\Classes\.pdf" ""
    ${EndIf}
    !insertmacro UPDATEFILEASSOC
  ${EndIf}
!macroend
