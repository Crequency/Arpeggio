; Arpeggio NSIS installer (NSIS 3, Unicode).
;
; Flow: language dialog -> Installation type -> Welcome -> Options -> Directory
;       -> Install -> Finish.
;
; User Installation: per-user, no elevation. Global Installation: per-machine,
; the Installation Type page relaunches this installer elevated ("runas") when
; needed. The install scope is stored in "$INSTDIR\install-scope.txt" so the
; uninstaller knows which registry root and shell context to use.
;
; Startup entry: the installer and the app both use the current user's
; HKCU\Software\Microsoft\Windows\CurrentVersion\Run value "Arpeggio"
; (quoted Arpeggio.exe path), in both install scopes. That keeps the app's own
; auto-start toggle compatible; the uninstaller only removes the value when it
; still points at this installation.
Unicode true

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "x64.nsh"
!include "nsDialogs.nsh"
!include "WinMessages.nsh"

!ifndef APP_NAME
  !define APP_NAME "Arpeggio"
!endif
!ifndef APP_VERSION
  !define APP_VERSION "0.3.0"
!endif
!ifndef APP_EXE
  !define APP_EXE "..\target\release\arpeggio.exe"
!endif
!ifndef ICON
  !define ICON "..\ui\assets\icon.ico"
!endif
!ifndef OUTFILE
  !define OUTFILE "..\Arpeggio_${APP_VERSION}_windows_x64-setup.exe"
!endif

; ---------------------------------------------------------------------------
; TEST_MODE (compile-time only, never set for release builds)
;
; Redirects every registry key and shortcut directory into an isolated HKCU
; test tree / TEST_ROOT folder, and enables command-line switches to select
; scope and options without UI:
;   /mode=user|global  /startmenu=0|1  /desktop=0|1  /autostart=0|1
; The test build never elevates and never touches real Arpeggio keys.
; ---------------------------------------------------------------------------
!ifdef TEST_MODE
  !ifndef TEST_ROOT
    !define TEST_ROOT "D:\Projects\.meta\crequency\arpeggio\installer-flow-v2\sandbox"
  !endif
  !define REG_USER_PREFIX "Software\ArpeggioInstallerTest\User\"
  !define REG_GLOBAL_PREFIX "Software\ArpeggioInstallerTest\Global\"
  !define REG_GLOBAL_ROOT HKCU
  !define RUN_REG_KEY "Software\ArpeggioInstallerTest\Shared\Run"
  !define LANG_REG_KEY "Software\ArpeggioInstallerTest\Shared\InstallerLanguage"
!else
  !define REG_USER_PREFIX ""
  !define REG_GLOBAL_PREFIX ""
  !define REG_GLOBAL_ROOT HKLM
  !define RUN_REG_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
  !define LANG_REG_KEY "Software\Arpeggio\Installer"
!endif

; The main window looked for by FindWindow. TEST_MODE uses a distinct test
; window so a real running Arpeggio instance is never detected or terminated
; by the isolated harness or test builds.
!ifdef TEST_MODE
  !define ARPEGGIO_WINDOW_CLASS "ArpeggioInstallerTest Window Class"
  !define ARPEGGIO_WINDOW_TITLE "ArpeggioInstallerTest"
!else
  !define ARPEGGIO_WINDOW_CLASS "Window Class"
  !define ARPEGGIO_WINDOW_TITLE "Arpeggio"
!endif

!define APP_KEY_USER "${REG_USER_PREFIX}Software\Arpeggio"
!define APP_KEY_GLOBAL "${REG_GLOBAL_PREFIX}Software\Arpeggio"
!define UNINSTALL_KEY_USER "${REG_USER_PREFIX}Software\Microsoft\Windows\CurrentVersion\Uninstall\Arpeggio"
!define UNINSTALL_KEY_GLOBAL "${REG_GLOBAL_PREFIX}Software\Microsoft\Windows\CurrentVersion\Uninstall\Arpeggio"

Name "${APP_NAME} ${APP_VERSION}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\Arpeggio"
; User installs never request elevation. Choosing Global Installation on the
; Installation Type page relaunches the installer with "runas" instead.
RequestExecutionLevel user
ShowInstDetails show
ShowUninstDetails show
BrandingText "Arpeggio"

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_ABORTWARNING

; Remember the last chosen installer language (pre-selects the dialog).
!define MUI_LANGDLL_REGISTRY_ROOT HKCU
!define MUI_LANGDLL_REGISTRY_KEY "${LANG_REG_KEY}"
!define MUI_LANGDLL_REGISTRY_VALUENAME "Language"
; Always offer the language dialog at startup; the registry value only
; preselects the last used language.
!define MUI_LANGDLL_ALWAYSSHOW

; ---------------------------------------------------------------------------
; Pages
; ---------------------------------------------------------------------------
!insertmacro MUI_PAGE_INIT

; Installation type comes before the welcome and directory pages.
Page custom InstallTypePageShow InstallTypePageLeave

; The elevated relaunch (Global Installation) starts again from the top; it
; already has the language and scope, so skip the Welcome page there.
!define MUI_PAGE_CUSTOMFUNCTION_PRE WelcomePagePre
!insertmacro MUI_PAGE_WELCOME

Page custom OptionsPageShow OptionsPageLeave

!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
; MUI checks the Run checkbox by default; only define MUI_FINISHPAGE_RUN_NOTCHECKED
; to opt out. The app itself is located at $INSTDIR for either installation scope.
!define MUI_FINISHPAGE_RUN "$INSTDIR\Arpeggio.exe"
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

; English is inserted first, so it is the default/fallback language.
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "Japanese"
!insertmacro MUI_LANGUAGE "Korean"
!insertmacro MUI_LANGUAGE "French"
!insertmacro MUI_LANGUAGE "German"
!insertmacro MUI_LANGUAGE "Spanish"

; MUI prepends every inserted language to its LangDLL list. Override the list
; once so the language dialog shows the languages in the documented order.
!undef MUI_LANGDLL_LANGUAGES
!undef MUI_LANGDLL_LANGUAGES_CP
!define MUI_LANGDLL_LANGUAGES '"简体中文" "2052" "English" "1033" "日本語" "1041" "한국어" "1042" "Français" "1036" "Deutsch" "1031" "Español" "1034"'
!define MUI_LANGDLL_LANGUAGES_CP '"简体中文" "2052" "936" "English" "1033" "1252" "日本語" "1041" "932" "한국어" "1042" "949" "Français" "1036" "1252" "Deutsch" "1031" "1252" "Español" "1034" "1252"'

; ---------------------------------------------------------------------------
; Custom UI strings (all 7 languages; keep the groups in sync)
; ---------------------------------------------------------------------------

; -- Installation type page --
LangString InstallTypeTitle ${LANG_English} "Installation type"
LangString InstallTypeTitle ${LANG_SimpChinese} "安装类型"
LangString InstallTypeTitle ${LANG_Japanese} "インストールの種類"
LangString InstallTypeTitle ${LANG_Korean} "설치 유형"
LangString InstallTypeTitle ${LANG_French} "Type d’installation"
LangString InstallTypeTitle ${LANG_German} "Installationsart"
LangString InstallTypeTitle ${LANG_Spanish} "Tipo de instalación"

LangString InstallTypeSubtitle ${LANG_English} "Choose whether Arpeggio is installed for you or for everyone who uses this computer."
LangString InstallTypeSubtitle ${LANG_SimpChinese} "选择仅为当前用户安装 Arpeggio，还是为使用这台电脑的所有人安装。"
LangString InstallTypeSubtitle ${LANG_Japanese} "Arpeggio を現在のユーザーだけにインストールするか、このコンピューターのすべてのユーザーにインストールするかを選択してください。"
LangString InstallTypeSubtitle ${LANG_Korean} "Arpeggio를 현재 사용자만을 위해 설치할지, 이 컴퓨터를 사용하는 모든 사용자를 위해 설치할지 선택하세요."
LangString InstallTypeSubtitle ${LANG_French} "Choisissez si Arpeggio doit être installé pour vous seul ou pour tous les utilisateurs de cet ordinateur."
LangString InstallTypeSubtitle ${LANG_German} "Wählen Sie, ob Arpeggio nur für Sie oder für alle Benutzer dieses Computers installiert werden soll."
LangString InstallTypeSubtitle ${LANG_Spanish} "Elija si Arpeggio se instalará solo para usted o para todos los usuarios de este equipo."

LangString InstallTypeIntro ${LANG_English} "Select the installation scope for Arpeggio."
LangString InstallTypeIntro ${LANG_SimpChinese} "请选择 Arpeggio 的安装范围。"
LangString InstallTypeIntro ${LANG_Japanese} "Arpeggio のインストール範囲を選択してください。"
LangString InstallTypeIntro ${LANG_Korean} "Arpeggio의 설치 범위를 선택하세요."
LangString InstallTypeIntro ${LANG_French} "Sélectionnez la portée d’installation pour Arpeggio."
LangString InstallTypeIntro ${LANG_German} "Wählen Sie den Installationsbereich für Arpeggio."
LangString InstallTypeIntro ${LANG_Spanish} "Seleccione el alcance de instalación de Arpeggio."

LangString InstallTypeSubtitleLocked ${LANG_English} "Arpeggio is already installed. The installation type is locked to match the existing installation."
LangString InstallTypeSubtitleLocked ${LANG_SimpChinese} "Arpeggio 已安装。安装类型已锁定为与现有安装一致。"
LangString InstallTypeSubtitleLocked ${LANG_Japanese} "Arpeggio は既にインストールされています。インストールの種類は既存のインストールに合わせてロックされています。"
LangString InstallTypeSubtitleLocked ${LANG_Korean} "Arpeggio가 이미 설치되어 있습니다. 설치 유형이 기존 설치에 맞게 잠겨 있습니다."
LangString InstallTypeSubtitleLocked ${LANG_French} "Arpeggio est déjà installé. Le type d’installation est verrouillé pour correspondre à l’installation existante."
LangString InstallTypeSubtitleLocked ${LANG_German} "Arpeggio ist bereits installiert. Die Installationsart ist passend zur vorhandenen Installation gesperrt."
LangString InstallTypeSubtitleLocked ${LANG_Spanish} "Arpeggio ya está instalado. El tipo de instalación está bloqueado para coincidir con la instalación existente."

LangString InstalledHere ${LANG_English} "Arpeggio is already installed here:"
LangString InstalledHere ${LANG_SimpChinese} "Arpeggio 已安装在此范围："
LangString InstalledHere ${LANG_Japanese} "Arpeggio はこの範囲に既にインストールされています:"
LangString InstalledHere ${LANG_Korean} "Arpeggio가 이 범위에 이미 설치되어 있습니다:"
LangString InstalledHere ${LANG_French} "Arpeggio est déjà installé ici :"
LangString InstalledHere ${LANG_German} "Arpeggio ist hier bereits installiert:"
LangString InstalledHere ${LANG_Spanish} "Arpeggio ya está instalado aquí:"

LangString InstallTypeChange ${LANG_English} "Change installation type…"
LangString InstallTypeChange ${LANG_SimpChinese} "更改安装类型…"
LangString InstallTypeChange ${LANG_Japanese} "インストールの種類を変更…"
LangString InstallTypeChange ${LANG_Korean} "설치 유형 변경…"
LangString InstallTypeChange ${LANG_French} "Modifier le type d’installation…"
LangString InstallTypeChange ${LANG_German} "Installationsart ändern…"
LangString InstallTypeChange ${LANG_Spanish} "Cambiar el tipo de instalación…"

LangString InstallTypeChangeConfirm ${LANG_English} "The existing Arpeggio installation will be uninstalled first (your configuration and clipboard data are kept), and then you can choose a new installation type. Continue?"
LangString InstallTypeChangeConfirm ${LANG_SimpChinese} "将先卸载现有的 Arpeggio 安装（保留配置和剪贴板数据），然后你可以选择新的安装类型。继续吗？"
LangString InstallTypeChangeConfirm ${LANG_Japanese} "既存の Arpeggio を先にアンインストールし（設定とクリップボードのデータは保持されます）、その後、新しいインストールの種類を選択できます。続行しますか？"
LangString InstallTypeChangeConfirm ${LANG_Korean} "기존 Arpeggio 설치를 먼저 제거하며(설정과 클립보드 데이터는 유지됩니다) 그다음 새 설치 유형을 선택할 수 있습니다. 계속하시겠습니까?"
LangString InstallTypeChangeConfirm ${LANG_French} "L’installation existante d’Arpeggio sera d’abord désinstallée (votre configuration et les données du presse-papiers sont conservées), puis vous pourrez choisir un nouveau type d’installation. Continuer ?"
LangString InstallTypeChangeConfirm ${LANG_German} "Die vorhandene Arpeggio-Installation wird zuerst deinstalliert (Ihre Konfiguration und die Zwischenablagendaten bleiben erhalten). Anschließend können Sie eine neue Installationsart wählen. Fortfahren?"
LangString InstallTypeChangeConfirm ${LANG_Spanish} "Primero se desinstalará la instalación existente de Arpeggio (se conservan la configuración y los datos del portapapeles) y después podrá elegir un nuevo tipo de instalación. ¿Desea continuar?"

LangString InstallTypeChangeDone ${LANG_English} "The existing Arpeggio installation was removed. Choose the installation type you want, then click Next to install."
LangString InstallTypeChangeDone ${LANG_SimpChinese} "现有 Arpeggio 安装已卸载。请选择所需的安装类型，然后点击“下一步”安装。"
LangString InstallTypeChangeDone ${LANG_Japanese} "既存の Arpeggio を削除しました。インストールの種類を選択し、[次へ] をクリックしてインストールしてください。"
LangString InstallTypeChangeDone ${LANG_Korean} "기존 Arpeggio 설치를 제거했습니다. 설치 유형을 선택한 다음 [다음]을 클릭하여 설치하세요."
LangString InstallTypeChangeDone ${LANG_French} "L’installation existante d’Arpeggio a été supprimée. Choisissez le type d’installation souhaité, puis cliquez sur Suivant pour installer."
LangString InstallTypeChangeDone ${LANG_German} "Die vorhandene Arpeggio-Installation wurde entfernt. Wählen Sie die gewünschte Installationsart und klicken Sie dann auf Weiter, um zu installieren."
LangString InstallTypeChangeDone ${LANG_Spanish} "Se eliminó la instalación existente de Arpeggio. Elija el tipo de instalación que desea y haga clic en Siguiente para instalar."

LangString InstallTypeChangeFailed ${LANG_English} "Arpeggio could not be uninstalled, so the installation type stays locked. The uninstall may have been cancelled, timed out, or failed. You can try again."
LangString InstallTypeChangeFailed ${LANG_SimpChinese} "无法卸载 Arpeggio，安装类型仍保持锁定。卸载可能被取消、超时或失败。你可以重试。"
LangString InstallTypeChangeFailed ${LANG_Japanese} "Arpeggio をアンインストールできなかったため、インストールの種類はロックされたままです。キャンセル、タイムアウト、または失敗した可能性があります。再試行できます。"
LangString InstallTypeChangeFailed ${LANG_Korean} "Arpeggio를 제거하지 못해 설치 유형이 계속 잠겨 있습니다. 취소, 시간 초과 또는 실패였을 수 있습니다. 다시 시도할 수 있습니다."
LangString InstallTypeChangeFailed ${LANG_French} "Arpeggio n’a pas pu être désinstallé ; le type d’installation reste donc verrouillé. L’opération a peut-être été annulée, a expiré ou a échoué. Vous pouvez réessayer."
LangString InstallTypeChangeFailed ${LANG_German} "Arpeggio konnte nicht deinstalliert werden; die Installationsart bleibt daher gesperrt. Der Vorgang wurde möglicherweise abgebrochen, hat das Zeitlimit überschritten oder ist fehlgeschlagen. Sie können es erneut versuchen."
LangString InstallTypeChangeFailed ${LANG_Spanish} "No se pudo desinstalar Arpeggio, por lo que el tipo de instalación sigue bloqueado. Es posible que la desinstalación se haya cancelado, haya agotado el tiempo de espera o haya fallado. Puede intentarlo de nuevo."

LangString AppRunningPrompt ${LANG_English} "Arpeggio is still running. It must be closed before continuing. Close it now?"
LangString AppRunningPrompt ${LANG_SimpChinese} "Arpeggio 仍在运行。继续之前必须先关闭它。现在关闭吗？"
LangString AppRunningPrompt ${LANG_Japanese} "Arpeggio が実行中です。続行する前に終了する必要があります。今すぐ終了しますか？"
LangString AppRunningPrompt ${LANG_Korean} "Arpeggio가 실행 중입니다. 계속하기 전에 닫아야 합니다. 지금 닫을까요?"
LangString AppRunningPrompt ${LANG_French} "Arpeggio est toujours en cours d’exécution. Il doit être fermé avant de continuer. Le fermer maintenant ?"
LangString AppRunningPrompt ${LANG_German} "Arpeggio läuft noch. Es muss geschlossen werden, bevor Sie fortfahren können. Jetzt schließen?"
LangString AppRunningPrompt ${LANG_Spanish} "Arpeggio sigue en ejecución. Debe cerrarse antes de continuar. ¿Cerrarlo ahora?"

LangString AppRunningCloseFailed ${LANG_English} "Arpeggio could not be closed. Close it manually (or run the installer as administrator if it was started elevated), then try again."
LangString AppRunningCloseFailed ${LANG_SimpChinese} "无法关闭 Arpeggio。请手动关闭它（如果它以管理员身份运行，请以管理员身份运行安装程序），然后重试。"
LangString AppRunningCloseFailed ${LANG_Japanese} "Arpeggio を終了できませんでした。手動で終了するか（管理者として起動している場合はインストーラーを管理者として実行し）、再試行してください。"
LangString AppRunningCloseFailed ${LANG_Korean} "Arpeggio를 닫지 못했습니다. 수동으로 닫거나(관리자 권한으로 실행 중인 경우 설치 프로그램을 관리자 권한으로 실행) 다시 시도하세요."
LangString AppRunningCloseFailed ${LANG_French} "Impossible de fermer Arpeggio. Fermez-le manuellement (ou exécutez l’installateur en tant qu’administrateur s’il a été lancé avec des droits élevés), puis réessayez."
LangString AppRunningCloseFailed ${LANG_German} "Arpeggio konnte nicht geschlossen werden. Schließen Sie es manuell (oder starten Sie den Installateur als Administrator, wenn es erhöht gestartet wurde) und versuchen Sie es dann erneut."
LangString AppRunningCloseFailed ${LANG_Spanish} "No se pudo cerrar Arpeggio. Ciérrelo manualmente (o ejecute el instalador como administrador si se inició con privilegios elevados) e inténtelo de nuevo."

LangString InstallTypeUser ${LANG_English} "User Installation"
LangString InstallTypeUser ${LANG_SimpChinese} "用户安装（仅当前用户）"
LangString InstallTypeUser ${LANG_Japanese} "ユーザー インストール（現在のユーザーのみ）"
LangString InstallTypeUser ${LANG_Korean} "사용자 설치(현재 사용자만)"
LangString InstallTypeUser ${LANG_French} "Installation pour l’utilisateur"
LangString InstallTypeUser ${LANG_German} "Benutzerinstallation"
LangString InstallTypeUser ${LANG_Spanish} "Instalación de usuario"

LangString InstallTypeUserDesc ${LANG_English} "Only for you. No administrator rights needed. Installs to %LOCALAPPDATA%\Programs\Arpeggio."
LangString InstallTypeUserDesc ${LANG_SimpChinese} "仅安装给当前用户，无需管理员权限。安装到 %LOCALAPPDATA%\Programs\Arpeggio。"
LangString InstallTypeUserDesc ${LANG_Japanese} "現在のユーザーのみ。管理者権限は不要です。%LOCALAPPDATA%\Programs\Arpeggio にインストールします。"
LangString InstallTypeUserDesc ${LANG_Korean} "현재 사용자만을 위한 설치이며 관리자 권한이 필요 없습니다. %LOCALAPPDATA%\Programs\Arpeggio에 설치합니다."
LangString InstallTypeUserDesc ${LANG_French} "Pour vous seul. Aucun droit d’administrateur requis. Installation dans %LOCALAPPDATA%\Programs\Arpeggio."
LangString InstallTypeUserDesc ${LANG_German} "Nur für Sie. Keine Administratorrechte erforderlich. Wird in %LOCALAPPDATA%\Programs\Arpeggio installiert."
LangString InstallTypeUserDesc ${LANG_Spanish} "Solo para usted. No necesita permisos de administrador. Se instala en %LOCALAPPDATA%\Programs\Arpeggio."

LangString InstallTypeGlobal ${LANG_English} "Global Installation"
LangString InstallTypeGlobal ${LANG_SimpChinese} "全局安装（所有用户）"
LangString InstallTypeGlobal ${LANG_Japanese} "グローバル インストール（すべてのユーザー）"
LangString InstallTypeGlobal ${LANG_Korean} "전체 설치(모든 사용자)"
LangString InstallTypeGlobal ${LANG_French} "Installation globale"
LangString InstallTypeGlobal ${LANG_German} "Globale Installation"
LangString InstallTypeGlobal ${LANG_Spanish} "Instalación global"

LangString InstallTypeGlobalDesc ${LANG_English} "For all users. Requires administrator approval (UAC). Installs to Program Files."
LangString InstallTypeGlobalDesc ${LANG_SimpChinese} "为所有用户安装，需要管理员批准（UAC）。安装到 Program Files。"
LangString InstallTypeGlobalDesc ${LANG_Japanese} "すべてのユーザー向け。管理者の承認（UAC）が必要です。Program Files にインストールします。"
LangString InstallTypeGlobalDesc ${LANG_Korean} "모든 사용자를 위한 설치이며 관리자 승인(UAC)이 필요합니다. Program Files에 설치합니다."
LangString InstallTypeGlobalDesc ${LANG_French} "Pour tous les utilisateurs. Nécessite l’approbation d’un administrateur (UAC). Installation dans Program Files."
LangString InstallTypeGlobalDesc ${LANG_German} "Für alle Benutzer. Erfordert eine Administratorbestätigung (UAC). Wird in Program Files installiert."
LangString InstallTypeGlobalDesc ${LANG_Spanish} "Para todos los usuarios. Requiere la aprobación de un administrador (UAC). Se instala en Program Files."

; -- Older (pre-NSIS) Arpeggio installation warning --
LangString LegacyInstalled ${LANG_English} "An older Arpeggio installation was found (managed by a different installer):"
LangString LegacyInstalled ${LANG_SimpChinese} "检测到旧版 Arpeggio 安装（由另一个安装程序管理）："
LangString LegacyInstalled ${LANG_Japanese} "旧バージョンの Arpeggio が見つかりました（別のインストーラーで管理されています）:"
LangString LegacyInstalled ${LANG_Korean} "이전 버전의 Arpeggio가 발견되었습니다(다른 설치 프로그램에서 관리됨):"
LangString LegacyInstalled ${LANG_French} "Une installation plus ancienne d’Arpeggio a été trouvée (gérée par un autre installateur) :"
LangString LegacyInstalled ${LANG_German} "Eine ältere Arpeggio-Installation wurde gefunden (sie wird von einem anderen Installationsprogramm verwaltet):"
LangString LegacyInstalled ${LANG_Spanish} "Se encontró una instalación anterior de Arpeggio (gestionada por otro instalador):"

LangString LegacyHint ${LANG_English} "This installer does not remove or update that installation. Uninstall it first from Settings > Apps, then install this version. If you continue, its shortcuts may be replaced. Continue anyway?"
LangString LegacyHint ${LANG_SimpChinese} "本安装程序不会移除或更新该安装。请先在“设置 > 应用”中卸载它，再安装此版本。若继续，其快捷方式可能会被替换。仍要继续吗？"
LangString LegacyHint ${LANG_Japanese} "このインストーラーはそのインストールを削除または更新しません。先に [設定] > [アプリ] からアンインストールしてから、このバージョンをインストールしてください。続行すると、そのショートカットが置き換えられる場合があります。このまま続行しますか？"
LangString LegacyHint ${LANG_Korean} "이 설치 프로그램은 해당 설치를 제거하거나 업데이트하지 않습니다. 먼저 설정 > 앱에서 제거한 다음 이 버전을 설치하세요. 계속하면 해당 바로 가기가 바뀔 수 있습니다. 계속하시겠습니까?"
LangString LegacyHint ${LANG_French} "Cet installateur ne supprime pas et ne met pas à jour cette installation. Désinstallez-la d’abord dans Paramètres > Applications, puis installez cette version. Si vous continuez, ses raccourcis peuvent être remplacés. Voulez-vous continuer ?"
LangString LegacyHint ${LANG_German} "Dieses Installationsprogramm entfernt oder aktualisiert diese Installation nicht. Deinstallieren Sie sie zuerst unter Einstellungen > Apps und installieren Sie dann diese Version. Wenn Sie fortfahren, können ihre Verknüpfungen ersetzt werden. Möchten Sie trotzdem fortfahren?"
LangString LegacyHint ${LANG_Spanish} "Este instalador no elimina ni actualiza esa instalación. Desinstálela primero en Configuración > Aplicaciones y después instale esta versión. Si continúa, sus accesos directos podrían reemplazarse. ¿Desea continuar de todos modos?"

; -- Options page --
LangString OptionsTitle ${LANG_English} "Additional options"
LangString OptionsTitle ${LANG_SimpChinese} "附加选项"
LangString OptionsTitle ${LANG_Japanese} "追加オプション"
LangString OptionsTitle ${LANG_Korean} "추가 옵션"
LangString OptionsTitle ${LANG_French} "Options supplémentaires"
LangString OptionsTitle ${LANG_German} "Zusätzliche Optionen"
LangString OptionsTitle ${LANG_Spanish} "Opciones adicionales"

LangString OptionsSubtitle ${LANG_English} "Choose the shortcuts and startup option you want."
LangString OptionsSubtitle ${LANG_SimpChinese} "选择要创建的快捷方式和开机启动选项。"
LangString OptionsSubtitle ${LANG_Japanese} "作成するショートカットとスタートアップのオプションを選択してください。"
LangString OptionsSubtitle ${LANG_Korean} "만들 바로 가기와 시작 프로그램 옵션을 선택하세요."
LangString OptionsSubtitle ${LANG_French} "Choisissez les raccourcis et l’option de démarrage souhaités."
LangString OptionsSubtitle ${LANG_German} "Wählen Sie die gewünschten Verknüpfungen und die Startoption."
LangString OptionsSubtitle ${LANG_Spanish} "Elija los accesos directos y la opción de inicio que desea."

LangString OptionsIntro ${LANG_English} "Tick the items to apply. By default only the Start menu shortcut is selected; the desktop shortcut and automatic startup are off. You can change them later by running the installer again (or automatic startup in Arpeggio’s settings)."
LangString OptionsIntro ${LANG_SimpChinese} "勾选要启用的项目。默认仅勾选开始菜单快捷方式，桌面快捷方式和开机自动启动默认不勾选。之后可再次运行安装程序更改快捷方式，或在 Arpeggio 的设置中更改开机自启动。"
LangString OptionsIntro ${LANG_Japanese} "適用する項目にチェックを入れてください。既定ではスタート メニューのショートカットのみがオンで、デスクトップのショートカットと自動起動はオフです。ショートカットはインストーラーを再実行して、自動起動は Arpeggio の設定から後で変更できます。"
LangString OptionsIntro ${LANG_Korean} "적용할 항목을 선택하세요. 기본적으로 시작 메뉴 바로 가기만 선택되어 있으며 바탕 화면 바로 가기와 자동 시작은 선택되어 있지 않습니다. 바로 가기는 설치 프로그램을 다시 실행하여, 자동 시작은 Arpeggio 설정에서 나중에 변경할 수 있습니다."
LangString OptionsIntro ${LANG_French} "Cochez les éléments à appliquer. Par défaut, seul le raccourci du menu Démarrer est coché ; le raccourci du bureau et le démarrage automatique ne le sont pas. Vous pourrez les modifier plus tard en relançant l’installateur (ou le démarrage automatique dans les paramètres d’Arpeggio)."
LangString OptionsIntro ${LANG_German} "Markieren Sie die gewünschten Elemente. Standardmäßig ist nur die Startmenü-Verknüpfung aktiviert; die Desktop-Verknüpfung und der automatische Start sind deaktiviert. Sie können dies später ändern, indem Sie das Installationsprogramm erneut ausführen (oder den automatischen Start in den Arpeggio-Einstellungen)."
LangString OptionsIntro ${LANG_Spanish} "Marque los elementos que quiera aplicar. De forma predeterminada, solo está marcado el acceso directo del menú Inicio; el acceso directo del escritorio y el inicio automático no lo están. Puede cambiarlos más adelante volviendo a ejecutar el instalador (o el inicio automático en la configuración de Arpeggio)."

LangString OptionStartMenu ${LANG_English} "Create a Start menu shortcut"
LangString OptionStartMenu ${LANG_SimpChinese} "创建开始菜单快捷方式"
LangString OptionStartMenu ${LANG_Japanese} "スタート メニューにショートカットを作成する"
LangString OptionStartMenu ${LANG_Korean} "시작 메뉴 바로 가기 만들기"
LangString OptionStartMenu ${LANG_French} "Créer un raccourci dans le menu Démarrer"
LangString OptionStartMenu ${LANG_German} "Verknüpfung im Startmenü erstellen"
LangString OptionStartMenu ${LANG_Spanish} "Crear un acceso directo en el menú Inicio"

LangString OptionDesktop ${LANG_English} "Create a desktop shortcut"
LangString OptionDesktop ${LANG_SimpChinese} "创建桌面快捷方式"
LangString OptionDesktop ${LANG_Japanese} "デスクトップにショートカットを作成する"
LangString OptionDesktop ${LANG_Korean} "바탕 화면 바로 가기 만들기"
LangString OptionDesktop ${LANG_French} "Créer un raccourci sur le Bureau"
LangString OptionDesktop ${LANG_German} "Verknüpfung auf dem Desktop erstellen"
LangString OptionDesktop ${LANG_Spanish} "Crear un acceso directo en el escritorio"

LangString OptionAutoStart ${LANG_English} "Start Arpeggio automatically when I sign in"
LangString OptionAutoStart ${LANG_SimpChinese} "登录 Windows 时自动启动 Arpeggio"
LangString OptionAutoStart ${LANG_Japanese} "サインイン時に Arpeggio を自動的に起動する"
LangString OptionAutoStart ${LANG_Korean} "로그인할 때 Arpeggio 자동 시작"
LangString OptionAutoStart ${LANG_French} "Démarrer Arpeggio automatiquement à l’ouverture de ma session"
LangString OptionAutoStart ${LANG_German} "Arpeggio bei der Anmeldung automatisch starten"
LangString OptionAutoStart ${LANG_Spanish} "Iniciar Arpeggio automáticamente al iniciar sesión"

LangString OptionAutoStartNote ${LANG_English} "This writes the startup entry for the current Windows user (HKCU\Software\Microsoft\Windows\CurrentVersion\Run, value “Arpeggio”), the same entry Arpeggio’s own setting uses. It is removed when Arpeggio is uninstalled."
LangString OptionAutoStartNote ${LANG_SimpChinese} "此选项会写入当前 Windows 用户的启动项（HKCU\Software\Microsoft\Windows\CurrentVersion\Run，值名“Arpeggio”），与 Arpeggio 自身设置使用的是同一项。卸载 Arpeggio 时会一并移除。"
LangString OptionAutoStartNote ${LANG_Japanese} "このオプションは現在の Windows ユーザーのスタートアップ エントリ（HKCU\Software\Microsoft\Windows\CurrentVersion\Run、値名「Arpeggio」）を書き込みます。Arpeggio 本体の設定と同じエントリです。Arpeggio のアンインストール時に削除されます。"
LangString OptionAutoStartNote ${LANG_Korean} "이 옵션은 현재 Windows 사용자의 시작 항목(HKCU\Software\Microsoft\Windows\CurrentVersion\Run, 값 이름 “Arpeggio”)을 기록하며 Arpeggio 자체 설정과 같은 항목을 사용합니다. Arpeggio를 제거하면 함께 삭제됩니다."
LangString OptionAutoStartNote ${LANG_French} "Cette option écrit l’entrée de démarrage de l’utilisateur Windows actuel (HKCU\Software\Microsoft\Windows\CurrentVersion\Run, valeur « Arpeggio »), la même entrée que celle utilisée par les paramètres d’Arpeggio. Elle est supprimée lors de la désinstallation d’Arpeggio."
LangString OptionAutoStartNote ${LANG_German} "Diese Option schreibt den Autostart-Eintrag für den aktuellen Windows-Benutzer (HKCU\Software\Microsoft\Windows\CurrentVersion\Run, Wert „Arpeggio“), denselben Eintrag, den auch die Einstellungen von Arpeggio verwenden. Er wird bei der Deinstallation von Arpeggio entfernt."
LangString OptionAutoStartNote ${LANG_Spanish} "Esta opción escribe la entrada de inicio del usuario actual de Windows (HKCU\Software\Microsoft\Windows\CurrentVersion\Run, valor «Arpeggio»), la misma que usa la configuración de Arpeggio. Se elimina al desinstalar Arpeggio."

; -- Elevation failure messages --
LangString ElevationFailed ${LANG_English} "Administrator approval is required for a Global Installation. The installer will stay open so you can try again."
LangString ElevationFailed ${LANG_SimpChinese} "全局安装需要管理员批准。安装程序会保持打开，以便重试。"
LangString ElevationFailed ${LANG_Japanese} "グローバル インストールには管理者の承認が必要です。再試行できるよう、インストーラーは開いたままになります。"
LangString ElevationFailed ${LANG_Korean} "전체 설치에는 관리자 승인이 필요합니다. 다시 시도할 수 있도록 설치 프로그램이 열린 상태로 유지됩니다."
LangString ElevationFailed ${LANG_French} "L’approbation d’un administrateur est requise pour une installation globale. L’installateur reste ouvert pour que vous puissiez réessayer."
LangString ElevationFailed ${LANG_German} "Für eine globale Installation ist eine Administratorbestätigung erforderlich. Das Installationsprogramm bleibt geöffnet, damit Sie es erneut versuchen können."
LangString ElevationFailed ${LANG_Spanish} "Se requiere la aprobación de un administrador para una instalación global. El instalador seguirá abierto para que pueda intentarlo de nuevo."

LangString ElevationFailedUninstall ${LANG_English} "Administrator approval is required to uninstall the Global Installation. The uninstaller will stay open so you can try again."
LangString ElevationFailedUninstall ${LANG_SimpChinese} "卸载全局安装需要管理员批准。卸载程序会保持打开，以便重试。"
LangString ElevationFailedUninstall ${LANG_Japanese} "グローバル インストールをアンインストールするには管理者の承認が必要です。再試行できるよう、アンインストーラーは開いたままになります。"
LangString ElevationFailedUninstall ${LANG_Korean} "전체 설치를 제거하려면 관리자 승인이 필요합니다. 다시 시도할 수 있도록 제거 프로그램이 열린 상태로 유지됩니다."
LangString ElevationFailedUninstall ${LANG_French} "L’approbation d’un administrateur est requise pour désinstaller l’installation globale. Le désinstallateur reste ouvert pour que vous puissiez réessayer."
LangString ElevationFailedUninstall ${LANG_German} "Für die Deinstallation der globalen Installation ist eine Administratorbestätigung erforderlich. Das Deinstallationsprogramm bleibt geöffnet, damit Sie es erneut versuchen können."
LangString ElevationFailedUninstall ${LANG_Spanish} "Se requiere la aprobación de un administrador para desinstalar la instalación global. El desinstalador seguirá abierto para que pueda intentarlo de nuevo."

; ---------------------------------------------------------------------------
; State
; ---------------------------------------------------------------------------
Var InstallMode          ; "user" or "global"
Var RelaunchFromUser     ; "1" when this process was started elevated by the type page
Var LangOverride         ; language id passed on the command line
Var OptStartMenu
Var OptDesktop
Var OptAutoStart
Var OtherScopePresent
Var IsAdmin

Var InstallTypePage
Var InstallTypeUserRadio
Var InstallTypeGlobalRadio

Var OptionsPage
Var OptStartMenuCheck
Var OptDesktopCheck
Var OptAutoStartCheck

; Shortcut directories: $DESKTOP / $SMPROGRAMS for real installs, sandboxed
; paths in TEST_MODE (the built-in shell variables themselves are read-only).
Var DesktopDir
Var StartMenuDir

; Existing installation detection and Installation Type lock.
Var ExistingUser
Var ExistingGlobal
Var ExistingLocationUser
Var ExistingLocationGlobal
Var ExistingRecordedModeUser
Var ExistingRecordedModeGlobal
Var ExistingUninstallUser
Var ExistingUninstallGlobal
Var ExistingMode
Var ExistingStatusText
Var InstallLocked
Var JustChanged
Var UiRadiosEnabled
Var UiChangeVisible
Var CheckScope
Var CheckPresent
Var CheckLocation
Var CheckRecordedMode
Var CheckUninstall
Var ChangeResult
Var ChangeFailed
Var ChangeUserWas
Var ChangeGlobalWas
Var ChangeUserDir
Var ChangeGlobalDir
Var WaitScope
Var WaitDir
Var WaitOk
Var WaitTime
Var WaitTimeoutMs
Var ArpeggioHwnd
Var ArpeggioPid
Var ArpeggioCheck
Var InstallTypeIntroLabel
Var InstallTypeChangeButton
!ifdef TEST_MODE
Var TestIgnoreLock
Var TestChangeTo
Var TestRequestedMode
Var TestChangeOk
Var TestChangeFailReason
Var TestBeforeLocked
Var TestBeforeMode
Var TestBeforeInstallMode
Var TestBeforeUser
Var TestBeforeGlobal
!endif

; ---------------------------------------------------------------------------
; Helpers
; ---------------------------------------------------------------------------

; Sets $INSTDIR to the default (or the existing install location) for the
; current scope, switches the shell context and isolates test builds.
Function ApplyInstallMode
  ${If} $InstallMode == "global"
    !ifdef TEST_MODE
      StrCpy $INSTDIR "${TEST_ROOT}\global\Program Files\Arpeggio"
    !else
      ${If} ${RunningX64}
        StrCpy $INSTDIR "$PROGRAMFILES64\Arpeggio"
      ${Else}
        StrCpy $INSTDIR "$PROGRAMFILES\Arpeggio"
      ${EndIf}
    !endif
    SetShellVarContext all
    ReadRegStr $0 ${REG_GLOBAL_ROOT} "${UNINSTALL_KEY_GLOBAL}" "InstallLocation"
    ${If} $0 != ""
      StrCpy $INSTDIR $0
    ${EndIf}
  ${Else}
    !ifdef TEST_MODE
      StrCpy $INSTDIR "${TEST_ROOT}\user\Programs\Arpeggio"
    !else
      StrCpy $INSTDIR "$LOCALAPPDATA\Programs\Arpeggio"
    !endif
    SetShellVarContext current
    ReadRegStr $0 HKCU "${UNINSTALL_KEY_USER}" "InstallLocation"
    ${If} $0 != ""
      StrCpy $INSTDIR $0
    ${EndIf}
  ${EndIf}
  StrCpy $DesktopDir "$DESKTOP"
  StrCpy $StartMenuDir "$SMPROGRAMS"
  !ifdef TEST_MODE
    StrCpy $DesktopDir "${TEST_ROOT}\$InstallMode\Desktop"
    StrCpy $StartMenuDir "${TEST_ROOT}\$InstallMode\Start Menu\Programs"
  !endif
FunctionEnd

Function CheckAdmin
  StrCpy $IsAdmin "0"
  System::Call 'shell32::IsUserAnAdmin()i .r0'
  ${If} $0 != "0"
    StrCpy $IsAdmin "1"
  ${EndIf}
FunctionEnd
; ---------------------------------------------------------------------------
; Existing installation detection (both registry scopes)
; ---------------------------------------------------------------------------

; Reads one scope's uninstall registry key. Sets $CheckPresent,
; $CheckLocation, $CheckRecordedMode and $CheckUninstall.
; Requires $CheckScope ("user" or "global").
Function CheckScopeInstall
  StrCpy $CheckPresent "0"
  StrCpy $CheckLocation ""
  StrCpy $CheckRecordedMode ""
  StrCpy $CheckUninstall ""
  ${If} $CheckScope == "global"
    ReadRegStr $CheckLocation ${REG_GLOBAL_ROOT} "${UNINSTALL_KEY_GLOBAL}" "InstallLocation"
    ReadRegStr $CheckRecordedMode ${REG_GLOBAL_ROOT} "${UNINSTALL_KEY_GLOBAL}" "InstallMode"
    ReadRegStr $CheckUninstall ${REG_GLOBAL_ROOT} "${UNINSTALL_KEY_GLOBAL}" "UninstallString"
  ${Else}
    ReadRegStr $CheckLocation HKCU "${UNINSTALL_KEY_USER}" "InstallLocation"
    ReadRegStr $CheckRecordedMode HKCU "${UNINSTALL_KEY_USER}" "InstallMode"
    ReadRegStr $CheckUninstall HKCU "${UNINSTALL_KEY_USER}" "UninstallString"
  ${EndIf}
  ${If} $CheckLocation != ""
  ${OrIf} $CheckRecordedMode != ""
  ${OrIf} $CheckUninstall != ""
    StrCpy $CheckPresent "1"
    ${If} $CheckLocation == ""
      ; InstallLocation is missing: fall back to the default path of this scope.
      ${If} $CheckScope == "global"
        !ifdef TEST_MODE
          StrCpy $CheckLocation "${TEST_ROOT}\global\Program Files\Arpeggio"
        !else
          ${If} ${RunningX64}
            StrCpy $CheckLocation "$PROGRAMFILES64\Arpeggio"
          ${Else}
            StrCpy $CheckLocation "$PROGRAMFILES\Arpeggio"
          ${EndIf}
        !endif
      ${Else}
        !ifdef TEST_MODE
          StrCpy $CheckLocation "${TEST_ROOT}\user\Programs\Arpeggio"
        !else
          StrCpy $CheckLocation "$LOCALAPPDATA\Programs\Arpeggio"
        !endif
      ${EndIf}
    ${EndIf}
  ${EndIf}
FunctionEnd

; Reads both scopes. When at least one existing installation is found the
; installation type is locked to it: one scope -> that scope; both -> user
; (and Change removes both before unlocking).
Function DetectExistingInstalls
  StrCpy $CheckScope "user"
  Call CheckScopeInstall
  StrCpy $ExistingUser $CheckPresent
  StrCpy $ExistingLocationUser $CheckLocation
  StrCpy $ExistingRecordedModeUser $CheckRecordedMode
  StrCpy $ExistingUninstallUser $CheckUninstall

  StrCpy $CheckScope "global"
  Call CheckScopeInstall
  StrCpy $ExistingGlobal $CheckPresent
  StrCpy $ExistingLocationGlobal $CheckLocation
  StrCpy $ExistingRecordedModeGlobal $CheckRecordedMode
  StrCpy $ExistingUninstallGlobal $CheckUninstall

  StrCpy $InstallLocked "0"
  StrCpy $ExistingMode "none"
  ${If} $ExistingUser == "1"
  ${AndIf} $ExistingGlobal == "1"
    StrCpy $InstallLocked "1"
    StrCpy $ExistingMode "both"
    StrCpy $InstallMode "user"
  ${ElseIf} $ExistingUser == "1"
    StrCpy $InstallLocked "1"
    StrCpy $ExistingMode "user"
    StrCpy $InstallMode "user"
  ${ElseIf} $ExistingGlobal == "1"
    StrCpy $InstallLocked "1"
    StrCpy $ExistingMode "global"
    StrCpy $InstallMode "global"
  ${EndIf}

  ; Localized status text shown instead of InstallTypeIntro while locked.
  StrCpy $ExistingStatusText ""
  ${If} $InstallLocked == "1"
    StrCpy $ExistingStatusText "$(InstalledHere)"
    ${If} $ExistingUser == "1"
      StrCpy $ExistingStatusText "$ExistingStatusText$\r$\n$(InstallTypeUser): $ExistingLocationUser"
    ${EndIf}
    ${If} $ExistingGlobal == "1"
      StrCpy $ExistingStatusText "$ExistingStatusText$\r$\n$(InstallTypeGlobal): $ExistingLocationGlobal"
    ${EndIf}
  ${EndIf}
FunctionEnd

; Installation Type UI state shared by the page and the TEST_MODE probe.
Function ComputeInstallTypeUiState
  ${If} $InstallLocked == "1"
    StrCpy $UiRadiosEnabled "0"
    StrCpy $UiChangeVisible "1"
  ${Else}
    StrCpy $UiRadiosEnabled "1"
    StrCpy $UiChangeVisible "0"
  ${EndIf}
FunctionEnd

; Keeps the radio selection in sync with $InstallMode.
Function SyncInstallTypeRadios
  ${If} $InstallMode == "global"
    ${NSD_SetState} $InstallTypeGlobalRadio ${BST_CHECKED}
    ${NSD_SetState} $InstallTypeUserRadio ${BST_UNCHECKED}
  ${Else}
    ${NSD_SetState} $InstallTypeUserRadio ${BST_CHECKED}
    ${NSD_SetState} $InstallTypeGlobalRadio ${BST_UNCHECKED}
  ${EndIf}
FunctionEnd

; Applies lock/unlock state to the real Installation Type controls. The
; controls must already exist (end of InstallTypePageShow, or after Change).
Function RefreshInstallTypeUi
  Call ComputeInstallTypeUiState
  Call SyncInstallTypeRadios
  ${If} $UiRadiosEnabled == "1"
    EnableWindow $InstallTypeUserRadio 1
    EnableWindow $InstallTypeGlobalRadio 1
  ${Else}
    EnableWindow $InstallTypeUserRadio 0
    EnableWindow $InstallTypeGlobalRadio 0
  ${EndIf}
  ${If} $UiChangeVisible == "1"
    EnableWindow $InstallTypeChangeButton 1
    ShowWindow $InstallTypeChangeButton ${SW_SHOW}
  ${Else}
    ShowWindow $InstallTypeChangeButton ${SW_HIDE}
  ${EndIf}
  ${If} $InstallLocked == "1"
    ${NSD_SetText} $InstallTypeIntroLabel "$ExistingStatusText"
    !insertmacro MUI_HEADER_TEXT "$(InstallTypeTitle)" "$(InstallTypeSubtitleLocked)"
  ${Else}
    ${If} $JustChanged == "1"
      ${NSD_SetText} $InstallTypeIntroLabel "$(InstallTypeChangeDone)"
    ${Else}
      ${NSD_SetText} $InstallTypeIntroLabel "$(InstallTypeIntro)"
    ${EndIf}
    !insertmacro MUI_HEADER_TEXT "$(InstallTypeTitle)" "$(InstallTypeSubtitle)"
  ${EndIf}
FunctionEnd

; ---------------------------------------------------------------------------
; Running-instance handling (shared by installer and uninstaller)
; ---------------------------------------------------------------------------
; Production build looks for the app's main window: Slint creates it with
; class "Window Class" and title "Arpeggio" (ARPEGGIO_WINDOW_CLASS/TITLE above);
; its own single-instance code looks it up the same way. TEST_MODE uses a
; dedicated test class/title so it cannot touch a real running app.
; Silent mode closes it automatically; otherwise the user is asked first.
; Only the PID owning that window is terminated (never every Arpeggio.exe).
!macro ARPEGGIO_RUNNING_FUNCTIONS PREFIX
Function ${PREFIX}FindRunningArpeggio
  StrCpy $ArpeggioHwnd "0"
  StrCpy $ArpeggioPid "0"
  System::Call 'user32::FindWindow(t "${ARPEGGIO_WINDOW_CLASS}", t "${ARPEGGIO_WINDOW_TITLE}") p .r0'
  ${If} $0 != "0"
    StrCpy $ArpeggioHwnd $0
    System::Call 'user32::GetWindowThreadProcessId(p r0, *i .r1) i .r2'
    StrCpy $ArpeggioPid $1
  ${EndIf}
FunctionEnd

Function ${PREFIX}EnsureArpeggioClosed
  StrCpy $ArpeggioCheck "0"
  Call ${PREFIX}FindRunningArpeggio
  ${If} $ArpeggioHwnd == "0"
    Return
  ${EndIf}
  IfSilent ${PREFIX}arpeggio_close
  MessageBox MB_YESNO|MB_ICONEXCLAMATION "$(AppRunningPrompt)" IDYES ${PREFIX}arpeggio_close
  StrCpy $ArpeggioCheck "1"
  Return
  ${PREFIX}arpeggio_close:
  ; Terminate the process that owns the main window. OpenProcess with
  ; PROCESS_TERMINATE fails for an elevated instance when we are not elevated;
  ; the window is still there afterwards and the wait below reports failure.
  ${If} $ArpeggioPid != "0"
    System::Call 'kernel32::OpenProcess(i 0x0001, i 0, i $ArpeggioPid) p .r0'
    ${If} $0 != "0"
      System::Call 'kernel32::TerminateProcess(p r0, i 1) i .r1'
      System::Call 'kernel32::CloseHandle(p r0) i .r2'
    ${EndIf}
  ${EndIf}

  StrCpy $R8 "0"
  ${PREFIX}arpeggio_wait:
    Sleep 200
    Call ${PREFIX}FindRunningArpeggio
    ${If} $ArpeggioHwnd == "0"
      StrCpy $ArpeggioCheck "0"
      Return
    ${EndIf}
    IntOp $R8 $R8 + 200
    ${If} $R8 < "5000"
      Goto ${PREFIX}arpeggio_wait
    ${EndIf}
  StrCpy $ArpeggioCheck "2"
  IfSilent ${PREFIX}arpeggio_failed_done
  MessageBox MB_OK|MB_ICONSTOP "$(AppRunningCloseFailed)"
  ${PREFIX}arpeggio_failed_done:
FunctionEnd
!macroend

!insertmacro ARPEGGIO_RUNNING_FUNCTIONS ""
!insertmacro ARPEGGIO_RUNNING_FUNCTIONS "un."

; ---------------------------------------------------------------------------
; Change installation type: uninstall existing scope(s) first, then unlock
; ---------------------------------------------------------------------------

; Polls until the scope's uninstall registry values and its files are gone.
; Inputs: $WaitScope, $WaitDir. Output: $WaitOk ("1" when gone).
Function WaitForUninstallGone
  StrCpy $WaitOk "0"
  StrCpy $WaitTime "0"
  wait_uninstall_loop:
    StrCpy $CheckScope $WaitScope
    Call CheckScopeInstall
    ${If} $CheckPresent == "0"
      IfFileExists "$WaitDir\Arpeggio.exe" wait_uninstall_more
      IfFileExists "$WaitDir\install-scope.txt" wait_uninstall_more
      IfFileExists "$WaitDir\Uninstall.exe" wait_uninstall_exe_only
      StrCpy $WaitOk "1"
      Return
    ${EndIf}
    Goto wait_uninstall_more
  wait_uninstall_exe_only:
    ; The registry, app exe and scope file are gone, so the uninstaller has
    ; reached its delete stage. If its own Uninstall.exe delete failed (a
    ; scanner can hold the just-written exe), remove the leftover ourselves
    ; and retry the folder; otherwise wait a bit more.
    Delete "$WaitDir\Uninstall.exe"
    RMDir "$WaitDir"
    IfFileExists "$WaitDir\Uninstall.exe" wait_uninstall_more
    StrCpy $WaitOk "1"
    Return
  wait_uninstall_more:
    ${If} $WaitTime >= $WaitTimeoutMs
      Return
    ${EndIf}
    Sleep 400
    IntOp $WaitTime $WaitTime + 400
    Goto wait_uninstall_loop
FunctionEnd

; Runs one scope's Uninstall.exe /S and waits for it to finish.
; Inputs: $WaitScope, $WaitDir. Sets $ChangeFailed on failure.
Function UninstallExistingScope
  IfFileExists "$WaitDir\Uninstall.exe" 0 uninstall_scope_missing
  ClearErrors
  ExecWait '"$WaitDir\Uninstall.exe" /S' $R1
  ${If} ${Errors}
    Goto uninstall_scope_missing
  ${EndIf}
  ; For a Global installation run from a non-elevated installer, the
  ; uninstaller handles UAC itself (runas) and the original process exits
  ; immediately; polling the registry covers that case as well as a cancelled
  ; UAC prompt (which never removes the key).
  Call WaitForUninstallGone
  ${If} $WaitOk != "1"
    StrCpy $ChangeFailed "1"
  ${EndIf}
  Return
uninstall_scope_missing:
  StrCpy $ChangeFailed "1"
FunctionEnd

; Uninstalls every existing scope (one or both), then re-detects the state.
; Sets $ChangeResult "0" when no installation remains, "1" otherwise.
; No message boxes and no UI updates here: both the Change button handler and
; the TEST_MODE command drive this same function.
Function ChangeInstallTypeCore
  StrCpy $ChangeResult "1"
  StrCpy $ChangeFailed "0"
  Call DetectExistingInstalls
  ${If} $InstallLocked != "1"
    StrCpy $ChangeResult "0"
    Return
  ${EndIf}

  StrCpy $ChangeUserWas $ExistingUser
  StrCpy $ChangeGlobalWas $ExistingGlobal
  StrCpy $ChangeUserDir $ExistingLocationUser
  StrCpy $ChangeGlobalDir $ExistingLocationGlobal

  ${If} $ChangeUserWas == "1"
    StrCpy $WaitScope "user"
    StrCpy $WaitDir $ChangeUserDir
    Call UninstallExistingScope
  ${EndIf}
  ${If} $ChangeFailed == "0"
  ${AndIf} $ChangeGlobalWas == "1"
    StrCpy $WaitScope "global"
    StrCpy $WaitDir $ChangeGlobalDir
    Call UninstallExistingScope
  ${EndIf}

  ; The registry is the source of truth. A partially-uninstalled dual-scope
  ; state stays locked to whatever scope remains, so Change can be retried.
  Call DetectExistingInstalls
  ${If} $InstallLocked == "0"
    StrCpy $ChangeResult "0"
  ${Else}
    StrCpy $ChangeResult "1"
  ${EndIf}
FunctionEnd

; "Change installation type…" button handler.
Function InstallTypeChangeOnClick
  Pop $0
  ${If} $InstallLocked != "1"
    Return
  ${EndIf}
  MessageBox MB_YESNO|MB_ICONQUESTION "$(InstallTypeChangeConfirm)" IDYES install_type_change_yes
  Return
install_type_change_yes:
  Call EnsureArpeggioClosed
  ${If} $ArpeggioCheck == "1"
    Return
  ${ElseIf} $ArpeggioCheck == "2"
    ; EnsureArpeggioClosed already showed the localized error.
    Return
  ${EndIf}
  ; Prevent a second click while the uninstall is running.
  EnableWindow $InstallTypeChangeButton 0
  Call ChangeInstallTypeCore
  ${If} $ChangeResult == "0"
    StrCpy $JustChanged "1"
    Call RefreshInstallTypeUi
  ${Else}
    StrCpy $JustChanged "0"
    Call RefreshInstallTypeUi
    MessageBox MB_OK|MB_ICONSTOP "$(InstallTypeChangeFailed)"
  ${EndIf}
FunctionEnd

!ifdef TEST_MODE
; TEST_MODE only: /test-change-to=user|global drives the Change flow without a
; UI. It runs the same EnsureArpeggioClosed + ChangeInstallTypeCore calls as
; the button handler, then simulates the user picking the new radio value.
Function TestRunChangeInstallType
  StrCpy $TestChangeOk "0"
  StrCpy $TestChangeFailReason ""
  StrCpy $TestBeforeLocked $InstallLocked
  StrCpy $TestBeforeMode $ExistingMode
  StrCpy $TestBeforeInstallMode $InstallMode
  StrCpy $TestBeforeUser $ExistingUser
  StrCpy $TestBeforeGlobal $ExistingGlobal

  Call EnsureArpeggioClosed
  ${If} $ArpeggioCheck != "0"
    StrCpy $TestChangeFailReason "running"
    Goto test_change_write
  ${EndIf}
  Call ChangeInstallTypeCore
  ${If} $ChangeResult == "0"
    ; The UI handler calls RefreshInstallTypeUi here; these two values are what
    ; that function derives for the just-unlocked state.
    StrCpy $TestChangeOk "1"
    StrCpy $InstallMode $TestChangeTo
  ${Else}
    StrCpy $TestChangeFailReason "uninstall"
  ${EndIf}
  Call ComputeInstallTypeUiState

  test_change_write:
  CreateDirectory "${TEST_ROOT}"
  FileOpen $9 "${TEST_ROOT}\last-change.txt" w
  FileWrite $9 "trigger=test-command$\r$\n"
  FileWrite $9 "locked_before=$TestBeforeLocked$\r$\n"
  FileWrite $9 "existing_before=$TestBeforeMode$\r$\n"
  FileWrite $9 "existing_user_before=$TestBeforeUser$\r$\n"
  FileWrite $9 "existing_global_before=$TestBeforeGlobal$\r$\n"
  FileWrite $9 "lock_before_mode=$TestBeforeInstallMode$\r$\n"
  FileWrite $9 "running_result=$ArpeggioCheck$\r$\n"
  FileWrite $9 "result=$ChangeResult$\r$\n"
  FileWrite $9 "fail_reason=$TestChangeFailReason$\r$\n"
  FileWrite $9 "chosen_after=$TestChangeTo$\r$\n"
  FileWrite $9 "locked_after=$InstallLocked$\r$\n"
  FileWrite $9 "existing_mode_after=$ExistingMode$\r$\n"
  FileWrite $9 "existing_user_after=$ExistingUser$\r$\n"
  FileWrite $9 "existing_global_after=$ExistingGlobal$\r$\n"
  FileWrite $9 "result_mode=$InstallMode$\r$\n"
  FileWrite $9 "ui_radios_enabled=$UiRadiosEnabled$\r$\n"
  FileWrite $9 "ui_change_visible=$UiChangeVisible$\r$\n"
  FileClose $9
FunctionEnd
!endif


; Older Go/Wails installer warning. An existing NSIS installation is handled
; by DetectExistingInstalls (locked scope + Change installation type) instead.
; Warn (Yes/No); Aborts the page leave callback to stay on the type page.
Function WarnLegacyInstall
  !ifndef TEST_MODE
  ; Older Go/Wails installer: HKLM ...\Uninstall\DynesshelyArpeggio, usually at
  ; "C:\Program Files\Dynesshely\Arpeggio". Warn, never uninstall it silently.
  StrCpy $2 ""
  ReadRegStr $3 HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\DynesshelyArpeggio" "InstallLocation"
  ${If} $3 == ""
    ReadRegStr $3 HKLM "Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\DynesshelyArpeggio" "InstallLocation"
  ${EndIf}
  ${If} $3 == ""
    ReadRegStr $3 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\DynesshelyArpeggio" "InstallLocation"
  ${EndIf}
  ${If} $3 != ""
    StrCpy $2 $3
  ${Else}
    IfFileExists "$PROGRAMFILES64\Dynesshely\Arpeggio\Arpeggio.exe" 0 +2
      StrCpy $2 "$PROGRAMFILES64\Dynesshely\Arpeggio"
  ${EndIf}
  ${If} $2 != ""
    StrCpy $1 "$(LegacyInstalled)$\r$\n$2$\r$\n$\r$\n$(LegacyHint)"
    MessageBox MB_YESNO|MB_ICONEXCLAMATION $1 IDYES warn_legacy_yes
    Abort
    warn_legacy_yes:
  ${EndIf}
  !endif
FunctionEnd

; Is Arpeggio also registered in the other scope? Sets $OtherScopePresent.
Function DetectOtherScope
  StrCpy $OtherScopePresent "0"
  ${If} $InstallMode == "global"
    ReadRegStr $0 HKCU "${UNINSTALL_KEY_USER}" "InstallLocation"
  ${Else}
    ReadRegStr $0 ${REG_GLOBAL_ROOT} "${UNINSTALL_KEY_GLOBAL}" "InstallLocation"
  ${EndIf}
  ${If} $0 != ""
    StrCpy $OtherScopePresent "1"
  ${EndIf}
FunctionEnd

; ---------------------------------------------------------------------------
; .onInit (installer)
; ---------------------------------------------------------------------------
Function .onInit
  ${If} ${RunningX64}
    SetRegView 64
  ${EndIf}

  StrCpy $InstallMode "user"
  StrCpy $OptStartMenu "1"
  StrCpy $OptDesktop "0"
  StrCpy $OptAutoStart "0"
  StrCpy $RelaunchFromUser "0"
  StrCpy $LangOverride ""
  StrCpy $WaitTimeoutMs "60000"

  ${GetParameters} $R0

  ; Elevated relaunch from the Installation Type page: the scope is fixed to
  ; global and the language chosen in the first process is passed along.
  ${GetOptions} $R0 "/arpeggio-elevated=" $R1
  ${If} $R1 == "1"
    StrCpy $RelaunchFromUser "1"
    StrCpy $InstallMode "global"
  ${EndIf}

  ${GetOptions} $R0 "/arpeggio-lang=" $R1
  ${If} $R1 == ""
    ${GetOptions} $R0 "/lang=" $R1
  ${EndIf}
  ${If} $R1 != ""
    ${If} $R1 == "1033"
    ${OrIf} $R1 == "2052"
    ${OrIf} $R1 == "1041"
    ${OrIf} $R1 == "1042"
    ${OrIf} $R1 == "1036"
    ${OrIf} $R1 == "1031"
    ${OrIf} $R1 == "1034"
      StrCpy $LangOverride $R1
    ${EndIf}
  ${EndIf}

  !ifdef TEST_MODE
    ${GetOptions} $R0 "/mode=" $R1
    ${If} $R1 == "global"
      StrCpy $InstallMode "global"
    ${ElseIf} $R1 == "user"
      StrCpy $InstallMode "user"
    ${EndIf}
    ${GetOptions} $R0 "/startmenu=" $R1
    ${If} $R1 == "0"
      StrCpy $OptStartMenu "0"
    ${EndIf}
    ${GetOptions} $R0 "/desktop=" $R1
    ${If} $R1 == "1"
      StrCpy $OptDesktop "1"
    ${EndIf}
    ${GetOptions} $R0 "/autostart=" $R1
    ${If} $R1 == "1"
      StrCpy $OptAutoStart "1"
    ${EndIf}
    ${GetOptions} $R0 "/test-ignore-lock=" $R1
    ${If} $R1 == "1"
      StrCpy $TestIgnoreLock "1"
    ${EndIf}
    ${GetOptions} $R0 "/test-change-to=" $R1
    ${If} $R1 == "user"
    ${OrIf} $R1 == "global"
      StrCpy $TestChangeTo $R1
    ${EndIf}
    ; Optional shorter uninstall wait for timeout tests (milliseconds).
    ${GetOptions} $R0 "/test-wait-ms=" $R1
    ${If} $R1 != ""
      StrCpy $WaitTimeoutMs $R1
    ${EndIf}
  !endif

  !ifdef TEST_MODE
  StrCpy $TestRequestedMode $InstallMode
  !endif

  ${If} $RelaunchFromUser != "1"
    !insertmacro MUI_LANGDLL_DISPLAY
  ${EndIf}
  ; An explicit language id wins over the registry default read by MUI.
  ${If} $LangOverride != ""
    StrCpy $LANGUAGE $LangOverride
  ${EndIf}

  ; An existing NSIS installation locks the installation type to its scope.
  Call DetectExistingInstalls

  !ifdef TEST_MODE
  ; /test-ignore-lock=1 lets the harness seed a dual-scope state (allows both
  ; scopes to be installed at once, which the normal UI cannot do anymore).
  ${If} $TestIgnoreLock == "1"
    StrCpy $InstallLocked "0"
    StrCpy $InstallMode $TestRequestedMode
  ${EndIf}
  ; /test-change-to=<scope> drives the Change flow silently and then installs
  ; the chosen scope (the UI stays on the page and waits for the user instead).
  ${If} $TestChangeTo != ""
    Call TestRunChangeInstallType
    ${If} $TestChangeOk != "1"
      SetErrorLevel 3
      Quit
    ${EndIf}
  ${EndIf}
  !endif

  Call ComputeInstallTypeUiState

  Call ApplyInstallMode
FunctionEnd

; ---------------------------------------------------------------------------
; Installation Type page (nsDialogs)
; ---------------------------------------------------------------------------
Function InstallTypePageShow
  ${If} $RelaunchFromUser == "1"
    Abort
  ${EndIf}

  StrCpy $JustChanged "0"

  !insertmacro MUI_HEADER_TEXT "$(InstallTypeTitle)" "$(InstallTypeSubtitle)"

  nsDialogs::Create 1018
  Pop $InstallTypePage
  ${If} $InstallTypePage == error
    Abort
  ${EndIf}

  ${NSD_CreateLabel} 0 0 100% 40u "$(InstallTypeIntro)"
  Pop $InstallTypeIntroLabel

  ; Only visible while an existing installation locks the type.
  ${NSD_CreateButton} 0 41u 130u 14u "$(InstallTypeChange)"
  Pop $InstallTypeChangeButton
  ${NSD_OnClick} $InstallTypeChangeButton InstallTypeChangeOnClick

  ${NSD_CreateRadioButton} 0 57u 100% 12u "$(InstallTypeUser)"
  Pop $InstallTypeUserRadio
  ${NSD_CreateLabel} 14u 69u -14u 24u "$(InstallTypeUserDesc)"
  Pop $0

  ${NSD_CreateRadioButton} 0 96u 100% 12u "$(InstallTypeGlobal)"
  Pop $InstallTypeGlobalRadio
  ${NSD_CreateLabel} 14u 108u -14u 24u "$(InstallTypeGlobalDesc)"
  Pop $0

  ; Checks the right radio, disables both when locked, shows/hides Change
  ; and fills in the locked status text.
  Call RefreshInstallTypeUi

  nsDialogs::Show
FunctionEnd

Function InstallTypePageLeave
  ${If} $InstallLocked == "1"
    ; Locked: $InstallMode was set by DetectExistingInstalls. The disabled
    ; radio controls are deliberately not read as user input in this state.
  ${Else}
    ${NSD_GetState} $InstallTypeGlobalRadio $0
    ${If} $0 == ${BST_CHECKED}
      StrCpy $InstallMode "global"
    ${Else}
      StrCpy $InstallMode "user"
    ${EndIf}
  ${EndIf}

  ; A legacy Go/Wails installation warning (never removed automatically).
  Call WarnLegacyInstall

  ; A running Arpeggio must be closed before elevation or before any file is
  ; touched. "No" (or a failed close) aborts this page leave so the page stays.
  Call EnsureArpeggioClosed
  ${If} $ArpeggioCheck != "0"
    Abort
  ${EndIf}

  !ifndef TEST_MODE
  ; Global needs administrator rights. Relaunch this installer elevated with
  ; the already chosen language; the new process skips the type and Welcome
  ; pages and continues at the options page.
  ${If} $InstallMode == "global"
    Call CheckAdmin
    ${If} $IsAdmin == "0"
      ClearErrors
      ExecShell "runas" "$EXEPATH" "/arpeggio-elevated=1 /arpeggio-lang=$LANGUAGE" SW_SHOWNORMAL
      ${If} ${Errors}
        MessageBox MB_OK|MB_ICONSTOP "$(ElevationFailed)"
        Abort
      ${EndIf}
      Quit
    ${EndIf}
  ${EndIf}
  !endif

  Call ApplyInstallMode
FunctionEnd

; ---------------------------------------------------------------------------
; Options page (nsDialogs)
; Defaults come from .onInit: Start menu on, desktop off, auto-start off.
; ---------------------------------------------------------------------------
Function OptionsPageShow
  !insertmacro MUI_HEADER_TEXT "$(OptionsTitle)" "$(OptionsSubtitle)"

  nsDialogs::Create 1018
  Pop $OptionsPage
  ${If} $OptionsPage == error
    Abort
  ${EndIf}

  ${If} $RelaunchFromUser == "1"
    ; The elevated relaunch skipped the type and welcome pages, so this is the
    ; first page; keep Back disabled (it would only hit the skipped pages).
    GetDlgItem $0 $HWNDPARENT 3
    EnableWindow $0 0
  ${EndIf}

  ${NSD_CreateLabel} 0 0 100% 52u "$(OptionsIntro)"
  Pop $0

  ${NSD_CreateCheckbox} 0 56u 100% 12u "$(OptionStartMenu)"
  Pop $OptStartMenuCheck
  ${If} $OptStartMenu == "1"
    ${NSD_Check} $OptStartMenuCheck
  ${EndIf}

  ${NSD_CreateCheckbox} 0 76u 100% 12u "$(OptionDesktop)"
  Pop $OptDesktopCheck
  ${If} $OptDesktop == "1"
    ${NSD_Check} $OptDesktopCheck
  ${EndIf}

  ${NSD_CreateCheckbox} 0 96u 100% 12u "$(OptionAutoStart)"
  Pop $OptAutoStartCheck
  ${If} $OptAutoStart == "1"
    ${NSD_Check} $OptAutoStartCheck
  ${EndIf}

  ${NSD_CreateLabel} 14u 114u -14u 44u "$(OptionAutoStartNote)"
  Pop $0

  nsDialogs::Show
FunctionEnd

Function OptionsPageLeave
  ${NSD_GetState} $OptStartMenuCheck $0
  ${If} $0 == ${BST_CHECKED}
    StrCpy $OptStartMenu "1"
  ${Else}
    StrCpy $OptStartMenu "0"
  ${EndIf}
  ${NSD_GetState} $OptDesktopCheck $0
  ${If} $0 == ${BST_CHECKED}
    StrCpy $OptDesktop "1"
  ${Else}
    StrCpy $OptDesktop "0"
  ${EndIf}
  ${NSD_GetState} $OptAutoStartCheck $0
  ${If} $0 == ${BST_CHECKED}
    StrCpy $OptAutoStart "1"
  ${Else}
    StrCpy $OptAutoStart "0"
  ${EndIf}
FunctionEnd

; Skip the Welcome page only in the elevated relaunch process.
Function WelcomePagePre
  ${If} $RelaunchFromUser == "1"
    Abort
  ${EndIf}
FunctionEnd

; ---------------------------------------------------------------------------
; Install
; ---------------------------------------------------------------------------
Section "Arpeggio" SecMain
  SectionIn RO

  ; Last check before writing files. This also covers the elevated relaunch
  ; (which skips the Installation Type page) and an instance started meanwhile.
  Call EnsureArpeggioClosed
  ${If} $ArpeggioCheck != "0"
    SetErrorLevel 2
    Quit
  ${EndIf}

  SetOutPath "$INSTDIR"
  File "/oname=Arpeggio.exe" "${APP_EXE}"
  WriteUninstaller "$INSTDIR\Uninstall.exe"

  ; Remember the scope for the uninstaller ("user" or "global").
  ${If} $InstallMode == "global"
    FileOpen $0 "$INSTDIR\install-scope.txt" w
    FileWrite $0 "global"
    FileClose $0
  ${Else}
    FileOpen $0 "$INSTDIR\install-scope.txt" w
    FileWrite $0 "user"
    FileClose $0
  ${EndIf}

  ; --- Start menu shortcut (current user or all users per scope) ---
  ${If} $OptStartMenu == "1"
    ; An older installer may have left a shortcut FILE named "Arpeggio.lnk"
    ; in the Start menu Programs folder, which would block our folder.
    IfFileExists "$StartMenuDir\Arpeggio.lnk" 0 +2
      Delete "$StartMenuDir\Arpeggio.lnk"
    CreateDirectory "$StartMenuDir\Arpeggio"
    CreateShortcut "$StartMenuDir\Arpeggio\Arpeggio.lnk" "$INSTDIR\Arpeggio.exe"
    CreateShortcut "$StartMenuDir\Arpeggio\Uninstall Arpeggio.lnk" "$INSTDIR\Uninstall.exe"
  ${Else}
    Delete "$StartMenuDir\Arpeggio\Arpeggio.lnk"
    Delete "$StartMenuDir\Arpeggio\Uninstall Arpeggio.lnk"
    RMDir "$StartMenuDir\Arpeggio"
  ${EndIf}

  ; --- Desktop shortcut (shared location for both scopes) ---
  Call DetectOtherScope
  ${If} $OptDesktop == "1"
    CreateDirectory "$DesktopDir"
    CreateShortcut "$DesktopDir\Arpeggio.lnk" "$INSTDIR\Arpeggio.exe"
  ${Else}
    ; Do not remove a shortcut that may belong to an installation in the
    ; other scope (dual installations are discouraged, but must not break).
    ${If} $OtherScopePresent == "0"
      Delete "$DesktopDir\Arpeggio.lnk"
    ${EndIf}
  ${EndIf}

  ; --- Auto-start: current user's Run key, in both scopes ---
  ; This is the same value the app writes from its own "start at sign-in"
  ; setting, so both remain interchangeable.
  ${If} $OptAutoStart == "1"
    WriteRegStr HKCU "${RUN_REG_KEY}" "Arpeggio" '"$INSTDIR\Arpeggio.exe"'
  ${Else}
    ; Only remove the value when it points at this (or the previous)
    ; installation of this scope, never at another installation's exe.
    ReadRegStr $0 HKCU "${RUN_REG_KEY}" "Arpeggio"
    StrCpy $1 '"$INSTDIR\Arpeggio.exe"'
    ${If} $0 != $1
      StrCpy $2 ""
      ${If} $InstallMode == "global"
        ReadRegStr $2 ${REG_GLOBAL_ROOT} "${UNINSTALL_KEY_GLOBAL}" "InstallLocation"
      ${Else}
        ReadRegStr $2 HKCU "${UNINSTALL_KEY_USER}" "InstallLocation"
      ${EndIf}
      ${If} $2 != ""
        StrCpy $3 '"$2\Arpeggio.exe"'
        ${If} $0 == $3
          StrCpy $0 $1
        ${EndIf}
      ${EndIf}
    ${EndIf}
    ${If} $0 == $1
      DeleteRegValue HKCU "${RUN_REG_KEY}" "Arpeggio"
    ${EndIf}
  ${EndIf}

  ; --- App and uninstall registry entries for the chosen scope ---
  ${If} $InstallMode == "global"
    WriteRegStr ${REG_GLOBAL_ROOT} "${APP_KEY_GLOBAL}" "InstallDir" "$INSTDIR"
    WriteRegStr ${REG_GLOBAL_ROOT} "${APP_KEY_GLOBAL}" "InstallMode" "global"
    WriteRegStr ${REG_GLOBAL_ROOT} "${UNINSTALL_KEY_GLOBAL}" "DisplayName" "${APP_NAME}"
    WriteRegStr ${REG_GLOBAL_ROOT} "${UNINSTALL_KEY_GLOBAL}" "DisplayVersion" "${APP_VERSION}"
    WriteRegStr ${REG_GLOBAL_ROOT} "${UNINSTALL_KEY_GLOBAL}" "Publisher" "Crequency"
    WriteRegStr ${REG_GLOBAL_ROOT} "${UNINSTALL_KEY_GLOBAL}" "InstallLocation" "$INSTDIR"
    WriteRegStr ${REG_GLOBAL_ROOT} "${UNINSTALL_KEY_GLOBAL}" "DisplayIcon" "$INSTDIR\Arpeggio.exe,0"
    WriteRegStr ${REG_GLOBAL_ROOT} "${UNINSTALL_KEY_GLOBAL}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegStr ${REG_GLOBAL_ROOT} "${UNINSTALL_KEY_GLOBAL}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
    WriteRegStr ${REG_GLOBAL_ROOT} "${UNINSTALL_KEY_GLOBAL}" "InstallMode" "global"
    WriteRegDWORD ${REG_GLOBAL_ROOT} "${UNINSTALL_KEY_GLOBAL}" "NoModify" 1
    WriteRegDWORD ${REG_GLOBAL_ROOT} "${UNINSTALL_KEY_GLOBAL}" "NoRepair" 1
  ${Else}
    WriteRegStr HKCU "${APP_KEY_USER}" "InstallDir" "$INSTDIR"
    WriteRegStr HKCU "${APP_KEY_USER}" "InstallMode" "user"
    WriteRegStr HKCU "${UNINSTALL_KEY_USER}" "DisplayName" "${APP_NAME}"
    WriteRegStr HKCU "${UNINSTALL_KEY_USER}" "DisplayVersion" "${APP_VERSION}"
    WriteRegStr HKCU "${UNINSTALL_KEY_USER}" "Publisher" "Crequency"
    WriteRegStr HKCU "${UNINSTALL_KEY_USER}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${UNINSTALL_KEY_USER}" "DisplayIcon" "$INSTDIR\Arpeggio.exe,0"
    WriteRegStr HKCU "${UNINSTALL_KEY_USER}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegStr HKCU "${UNINSTALL_KEY_USER}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
    WriteRegStr HKCU "${UNINSTALL_KEY_USER}" "InstallMode" "user"
    WriteRegDWORD HKCU "${UNINSTALL_KEY_USER}" "NoModify" 1
    WriteRegDWORD HKCU "${UNINSTALL_KEY_USER}" "NoRepair" 1
  ${EndIf}

  !ifdef TEST_MODE
  ; Machine-readable evidence for the isolated test harness only.
  CreateDirectory "${TEST_ROOT}"
  FileOpen $0 "${TEST_ROOT}\last-install.txt" w
  FileWrite $0 "mode=$InstallMode$\r$\n"
  FileWrite $0 "startmenu=$OptStartMenu$\r$\n"
  FileWrite $0 "desktop=$OptDesktop$\r$\n"
  FileWrite $0 "autostart=$OptAutoStart$\r$\n"
  FileWrite $0 "instdir=$INSTDIR$\r$\n"
  FileWrite $0 "desktop_dir=$DesktopDir$\r$\n"
  FileWrite $0 "smprograms=$StartMenuDir$\r$\n"
  FileWrite $0 "language=$LANGUAGE$\r$\n"
  FileWrite $0 "other_scope=$OtherScopePresent$\r$\n"
  FileWrite $0 "existing_user=$ExistingUser$\r$\n"
  FileWrite $0 "existing_global=$ExistingGlobal$\r$\n"
  FileWrite $0 "existing_mode=$ExistingMode$\r$\n"
  FileWrite $0 "locked=$InstallLocked$\r$\n"
  FileWrite $0 "existing_mode_user_recorded=$ExistingRecordedModeUser$\r$\n"
  FileWrite $0 "existing_mode_global_recorded=$ExistingRecordedModeGlobal$\r$\n"
  FileWrite $0 "ui_radios_enabled=$UiRadiosEnabled$\r$\n"
  FileWrite $0 "ui_change_visible=$UiChangeVisible$\r$\n"
  FileWrite $0 "version=${APP_VERSION}$\r$\n"
  FileClose $0
  FileOpen $9 "${TEST_ROOT}\lang-probe-$LANGUAGE.txt" w
  FileWriteUTF16LE $9 "$LANGUAGE|$(InstallTypeTitle)|$(InstallTypeUser)|$(InstallTypeGlobal)|$(OptionsTitle)|$(OptionStartMenu)|$(OptionDesktop)|$(OptionAutoStart)|$(ElevationFailed)$\r$\n"
  FileWriteUTF16LE $9 "$LANGUAGE|$(InstallTypeSubtitleLocked)|$(InstalledHere)|$(InstallTypeChange)|$(InstallTypeChangeConfirm)|$(InstallTypeChangeDone)|$(InstallTypeChangeFailed)|$(AppRunningPrompt)|$(AppRunningCloseFailed)$\r$\n"
  FileClose $9
  !endif
SectionEnd

; ---------------------------------------------------------------------------
; Uninstall
; ---------------------------------------------------------------------------
Function un.DetectOtherScope
  StrCpy $OtherScopePresent "0"
  ${If} $InstallMode == "global"
    ReadRegStr $0 HKCU "${UNINSTALL_KEY_USER}" "InstallLocation"
  ${Else}
    ReadRegStr $0 ${REG_GLOBAL_ROOT} "${UNINSTALL_KEY_GLOBAL}" "InstallLocation"
  ${EndIf}
  ${If} $0 != ""
    StrCpy $OtherScopePresent "1"
  ${EndIf}
FunctionEnd

Function un.onInit
  ${If} ${RunningX64}
    SetRegView 64
  ${EndIf}

  ; UI language: reuse the installer's remembered language when present.
  StrCpy $InstallMode "user"
  ReadRegStr $0 HKCU "${LANG_REG_KEY}" "Language"
  ${If} $0 != ""
    StrCpy $LANGUAGE $0
  ${EndIf}

  ; The scope file written by the installer next to Uninstall.exe.
  ClearErrors
  FileOpen $0 "$INSTDIR\install-scope.txt" r
  IfErrors un_scope_fallback
    FileRead $0 $1
    FileClose $0
    ${If} $1 == "global"
      StrCpy $InstallMode "global"
    ${EndIf}
    Goto un_scope_done
  un_scope_fallback:
    ReadRegStr $0 ${REG_GLOBAL_ROOT} "${UNINSTALL_KEY_GLOBAL}" "InstallLocation"
    ${If} $0 == $INSTDIR
      StrCpy $InstallMode "global"
    ${EndIf}
  un_scope_done:

  !ifndef TEST_MODE
  ; The uninstaller inherits RequestExecutionLevel user. A global uninstall
  ; needs administrator rights, so relaunch itself through UAC once.
  ${If} $InstallMode == "global"
    Call un.CheckAdmin
    ${If} $IsAdmin == "0"
      ${GetParameters} $R0
      ${GetOptions} $R0 "/arpeggio-elevated=" $R1
      ${If} $R1 == "1"
        ; Already relaunched but still not elevated: do not loop.
        MessageBox MB_OK|MB_ICONSTOP "$(ElevationFailedUninstall)"
        Quit
      ${EndIf}
      IfSilent un_elev_silent
        ClearErrors
        ExecShell "runas" "$INSTDIR\Uninstall.exe" "/arpeggio-elevated=1" SW_SHOWNORMAL
      Goto un_elev_check
      un_elev_silent:
        ClearErrors
        ExecShell "runas" "$INSTDIR\Uninstall.exe" "/arpeggio-elevated=1 /S" SW_SHOWNORMAL
      un_elev_check:
        IfErrors un_elev_failed
        Quit
      un_elev_failed:
        MessageBox MB_OK|MB_ICONSTOP "$(ElevationFailedUninstall)"
        Quit
    ${EndIf}
  ${EndIf}
  !endif

  ; Running-instance check before the uninstall UI. Place it after the
  ; elevation attempt so an elevated uninstaller can close an elevated app.
  ; Silent /S auto-closes without MessageBox; failure returns a non-zero code.
  Call un.EnsureArpeggioClosed
  ${If} $ArpeggioCheck != "0"
    SetErrorLevel 2
    Quit
  ${EndIf}

  ${If} $InstallMode == "global"
    SetShellVarContext all
  ${Else}
    SetShellVarContext current
  ${EndIf}

  StrCpy $DesktopDir "$DESKTOP"
  StrCpy $StartMenuDir "$SMPROGRAMS"
  !ifdef TEST_MODE
    StrCpy $DesktopDir "${TEST_ROOT}\$InstallMode\Desktop"
    StrCpy $StartMenuDir "${TEST_ROOT}\$InstallMode\Start Menu\Programs"
  !endif
FunctionEnd

Function un.CheckAdmin
  StrCpy $IsAdmin "0"
  System::Call 'shell32::IsUserAnAdmin()i .r0'
  ${If} $0 != "0"
    StrCpy $IsAdmin "1"
  ${EndIf}
FunctionEnd

Section "Uninstall"
  Call un.DetectOtherScope

  ; Desktop shortcut: leave it when the other scope still has an install.
  ${If} $OtherScopePresent == "0"
    Delete "$DesktopDir\Arpeggio.lnk"
  ${EndIf}

  Delete "$StartMenuDir\Arpeggio\Arpeggio.lnk"
  Delete "$StartMenuDir\Arpeggio\Uninstall Arpeggio.lnk"
  RMDir "$StartMenuDir\Arpeggio"

  ; Remove the startup value only when it points at this installation.
  ReadRegStr $0 HKCU "${RUN_REG_KEY}" "Arpeggio"
  StrCpy $1 '"$INSTDIR\Arpeggio.exe"'
  ${If} $0 == $1
    DeleteRegValue HKCU "${RUN_REG_KEY}" "Arpeggio"
  ${EndIf}

  ${If} $InstallMode == "global"
    DeleteRegKey ${REG_GLOBAL_ROOT} "${UNINSTALL_KEY_GLOBAL}"
    DeleteRegKey ${REG_GLOBAL_ROOT} "${APP_KEY_GLOBAL}"
    ${If} $OtherScopePresent == "0"
      ; Only the language preference / leftover key of the global install;
      ; do not touch a remaining user-scope installation.
      DeleteRegKey HKCU "${APP_KEY_USER}"
    ${EndIf}
  ${Else}
    DeleteRegKey HKCU "${UNINSTALL_KEY_USER}"
    DeleteRegKey HKCU "${APP_KEY_USER}"
  ${EndIf}

  ; Remove installed files. A scanner/indexer can briefly hold one of them
  ; (observed: Delete of Uninstall.exe sometimes failed, leaving the folder and
  ; making Change wait for a file that would never disappear). Retry for up to
  ; 40 x 250 ms instead of leaving the folder behind.
  StrCpy $R5 "0"
  un_remove_files_retry:
  ClearErrors
  Delete "$INSTDIR\Arpeggio.exe"
  !ifdef TEST_MODE
    ${If} ${Errors}
      StrCpy $R7 "ERR"
    ${Else}
      StrCpy $R7 "ok"
    ${EndIf}
  !endif
  ClearErrors
  Delete "$INSTDIR\Uninstall.exe"
  !ifdef TEST_MODE
    ${If} ${Errors}
      StrCpy $R8 "ERR"
    ${Else}
      StrCpy $R8 "ok"
    ${EndIf}
  !endif
  ClearErrors
  Delete "$INSTDIR\install-scope.txt"
  !ifdef TEST_MODE
    ${If} ${Errors}
      StrCpy $R9 "ERR"
    ${Else}
      StrCpy $R9 "ok"
    ${EndIf}
  !endif
  ClearErrors
  RMDir "$INSTDIR"
  !ifdef TEST_MODE
    ${If} ${Errors}
      StrCpy $R6 "ERR"
    ${Else}
      StrCpy $R6 "ok"
    ${EndIf}
  !endif
  ; Finished when none of the three files is left (the folder may still be
  ; busy for a moment; RMDir is retried below).
  IfFileExists "$INSTDIR\Arpeggio.exe" un_remove_files_again
  IfFileExists "$INSTDIR\Uninstall.exe" un_remove_files_again
  IfFileExists "$INSTDIR\install-scope.txt" un_remove_files_again
  Goto un_remove_files_done
  un_remove_files_again:
  IntOp $R5 $R5 + 1
  ${If} $R5 < "40"
    Sleep 250
    Goto un_remove_files_retry
  ${EndIf}
  un_remove_files_done:
  ; One last try to drop the now-empty directory.
  RMDir "$INSTDIR"

  !ifdef TEST_MODE
  FileOpen $9 "${TEST_ROOT}\uninstall-trace.txt" a
  FileWrite $9 "$InstallMode attempt=$R5 arpeggio=$R7 uninstall=$R8 scope=$R9 rmdir=$R6"
  IfFileExists "$INSTDIR\Arpeggio.exe" 0 +2
    FileWrite $9 " left:Arpeggio.exe"
  IfFileExists "$INSTDIR\Uninstall.exe" 0 +2
    FileWrite $9 " left:Uninstall.exe"
  IfFileExists "$INSTDIR\install-scope.txt" 0 +2
    FileWrite $9 " left:install-scope.txt"
  FileWrite $9 "$\r$\n"
  FileClose $9
  !endif

  !ifdef TEST_MODE
  FileOpen $0 "${TEST_ROOT}\last-uninstall.txt" w
  FileWrite $0 "mode=$InstallMode$\r$\n"
  FileWrite $0 "other_scope=$OtherScopePresent$\r$\n"
  FileWrite $0 "instdir=$INSTDIR$\r$\n"
  FileClose $0
  !endif
SectionEnd
