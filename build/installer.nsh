; The installer ends the background service together with the app. Start it again, also after an
; update that installs when the app quits. Without the task this does nothing.
!macro customInstall
  nsExec::Exec 'schtasks /Run /TN "Flecten\flectend"'
  Pop $0
!macroend
