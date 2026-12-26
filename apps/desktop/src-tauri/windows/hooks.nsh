; Makes the app show up under "Open with" and in Settings > Default apps. Current user only.
!define SONG_PROGID "SongPDFViewer.pdf"
!define SONG_KEY "Software\SongPDFViewer"

!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr SHCTX "Software\Classes\.pdf\OpenWithProgids" "${SONG_PROGID}" ""
  WriteRegStr SHCTX "${SONG_KEY}\Capabilities" "ApplicationName" "Song PDF Viewer"
  WriteRegStr SHCTX "${SONG_KEY}\Capabilities" "ApplicationDescription" "Fast, private PDF viewer and editor"
  WriteRegStr SHCTX "${SONG_KEY}\Capabilities\FileAssociations" ".pdf" "${SONG_PROGID}"
  WriteRegStr SHCTX "Software\RegisteredApplications" "Song PDF Viewer" "${SONG_KEY}\Capabilities"
  !insertmacro UPDATEFILEASSOC
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; Leave registration alone while an update replaces the app.
  ${If} $UpdateMode <> 1
    DeleteRegValue SHCTX "Software\Classes\.pdf\OpenWithProgids" "${SONG_PROGID}"
    DeleteRegValue SHCTX "Software\RegisteredApplications" "Song PDF Viewer"
    DeleteRegKey SHCTX "${SONG_KEY}\Capabilities"
    DeleteRegKey /ifempty SHCTX "${SONG_KEY}"
    ; A reinstall makes the installer remember our own entry as "the previous app". Never leave it behind.
    ReadRegStr $0 SHCTX "Software\Classes\.pdf" ""
    ${If} $0 == "${SONG_PROGID}"
      DeleteRegValue SHCTX "Software\Classes\.pdf" ""
    ${EndIf}
    !insertmacro UPDATEFILEASSOC
  ${EndIf}
!macroend
