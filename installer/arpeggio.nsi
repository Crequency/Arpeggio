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

!ifndef APP_NAME
  !define APP_NAME "Arpeggio"
!endif
!ifndef APP_VERSION
  !define APP_VERSION "0.2.1"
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
    !define TEST_ROOT "D:\Projects\.meta\crequency\arpeggio\installer-flow\sandbox"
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

LangString InstallTypeIntro ${LANG_English} "Select the installation scope. To change it later, uninstall Arpeggio and run the installer again."
LangString InstallTypeIntro ${LANG_SimpChinese} "请选择安装范围。之后如需更改，请先卸载 Arpeggio，再重新运行安装程序。"
LangString InstallTypeIntro ${LANG_Japanese} "インストール範囲を選択してください。後から変更するには、Arpeggio をアンインストールしてからインストーラーを再実行してください。"
LangString InstallTypeIntro ${LANG_Korean} "설치 범위를 선택하세요. 나중에 변경하려면 Arpeggio를 제거한 후 설치 프로그램을 다시 실행하세요."
LangString InstallTypeIntro ${LANG_French} "Sélectionnez la portée de l’installation. Pour la modifier plus tard, désinstallez Arpeggio puis relancez l’installateur."
LangString InstallTypeIntro ${LANG_German} "Wählen Sie den Installationsbereich. Um ihn später zu ändern, deinstallieren Sie Arpeggio und starten Sie das Installationsprogramm erneut."
LangString InstallTypeIntro ${LANG_Spanish} "Seleccione el alcance de la instalación. Para cambiarlo más adelante, desinstale Arpeggio y vuelva a ejecutar el instalador."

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

LangString OtherScopeInstalled ${LANG_English} "Arpeggio is already installed in the other installation scope:"
LangString OtherScopeInstalled ${LANG_SimpChinese} "Arpeggio 已在另一个安装范围中安装："
LangString OtherScopeInstalled ${LANG_Japanese} "Arpeggio は別のインストール範囲に既にインストールされています:"
LangString OtherScopeInstalled ${LANG_Korean} "Arpeggio가 다른 설치 범위에 이미 설치되어 있습니다:"
LangString OtherScopeInstalled ${LANG_French} "Arpeggio est déjà installé dans l’autre portée d’installation :"
LangString OtherScopeInstalled ${LANG_German} "Arpeggio ist bereits im anderen Installationsbereich installiert:"
LangString OtherScopeInstalled ${LANG_Spanish} "Arpeggio ya está instalado en el otro alcance de instalación:"

LangString OtherScopeHint ${LANG_English} "Installing in both scopes at once is not recommended. To switch scopes, uninstall the existing copy first. If you continue, both installations share the desktop shortcut and the startup entry. Continue anyway?"
LangString OtherScopeHint ${LANG_SimpChinese} "不建议同时在两个范围中安装。如需切换范围，请先卸载现有安装。若继续，两个安装将共用桌面快捷方式和自启动项。仍要继续吗？"
LangString OtherScopeHint ${LANG_Japanese} "両方の範囲に同時にインストールすることはおすすめしません。範囲を切り替えるには、既存のインストールを先にアンインストールしてください。続行すると、両方のインストールがデスクトップのショートカットとスタートアップ エントリを共有します。このまま続行しますか？"
LangString OtherScopeHint ${LANG_Korean} "두 범위에 동시에 설치하는 것은 권장하지 않습니다. 설치 범위를 변경하려면 기존 설치를 먼저 제거하세요. 계속하면 두 설치가 바탕 화면 바로 가기와 시작 항목을 공유합니다. 계속하시겠습니까?"
LangString OtherScopeHint ${LANG_French} "L’installation simultanée dans les deux portées n’est pas recommandée. Pour changer de portée, désinstallez d’abord la copie existante. Si vous continuez, les deux installations partageront le raccourci du bureau et l’entrée de démarrage. Voulez-vous continuer ?"
LangString OtherScopeHint ${LANG_German} "Eine gleichzeitige Installation in beiden Bereichen wird nicht empfohlen. Um den Bereich zu wechseln, deinstallieren Sie zuerst die vorhandene Kopie. Wenn Sie fortfahren, teilen sich beide Installationen die Desktop-Verknüpfung und den Autostart-Eintrag. Möchten Sie trotzdem fortfahren?"
LangString OtherScopeHint ${LANG_Spanish} "No se recomienda instalar en ambos alcances a la vez. Para cambiar de alcance, desinstale primero la copia existente. Si continúa, ambas instalaciones compartirán el acceso directo del escritorio y la entrada de inicio. ¿Desea continuar de todos modos?"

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

; Warn (Yes/No) when the other scope already has Arpeggio installed.
; Aborts the page leave callback so the user can go back and change scope.
Function WarnExistingInstalls
  StrCpy $1 ""
  ${If} $InstallMode == "global"
    ReadRegStr $0 HKCU "${UNINSTALL_KEY_USER}" "InstallLocation"
  ${Else}
    ReadRegStr $0 ${REG_GLOBAL_ROOT} "${UNINSTALL_KEY_GLOBAL}" "InstallLocation"
  ${EndIf}
  ${If} $0 != ""
    StrCpy $1 "$(OtherScopeInstalled)$\r$\n$0$\r$\n$\r$\n$(OtherScopeHint)"
    MessageBox MB_YESNO|MB_ICONEXCLAMATION $1 IDYES warn_other_scope_yes
    Abort
    warn_other_scope_yes:
  ${EndIf}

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
  !endif

  ${If} $RelaunchFromUser != "1"
    !insertmacro MUI_LANGDLL_DISPLAY
  ${EndIf}
  ; An explicit language id wins over the registry default read by MUI.
  ${If} $LangOverride != ""
    StrCpy $LANGUAGE $LangOverride
  ${EndIf}

  Call ApplyInstallMode
FunctionEnd

; ---------------------------------------------------------------------------
; Installation Type page (nsDialogs)
; ---------------------------------------------------------------------------
Function InstallTypePageShow
  ${If} $RelaunchFromUser == "1"
    Abort
  ${EndIf}

  !insertmacro MUI_HEADER_TEXT "$(InstallTypeTitle)" "$(InstallTypeSubtitle)"

  nsDialogs::Create 1018
  Pop $InstallTypePage
  ${If} $InstallTypePage == error
    Abort
  ${EndIf}

  ${NSD_CreateLabel} 0 0 100% 40u "$(InstallTypeIntro)"
  Pop $0

  ${NSD_CreateRadioButton} 0 44u 100% 12u "$(InstallTypeUser)"
  Pop $InstallTypeUserRadio
  ${NSD_CreateLabel} 14u 58u -14u 30u "$(InstallTypeUserDesc)"
  Pop $0

  ${NSD_CreateRadioButton} 0 94u 100% 12u "$(InstallTypeGlobal)"
  Pop $InstallTypeGlobalRadio
  ${NSD_CreateLabel} 14u 108u -14u 30u "$(InstallTypeGlobalDesc)"
  Pop $0

  ${If} $InstallMode == "global"
    ${NSD_Check} $InstallTypeGlobalRadio
  ${Else}
    ${NSD_Check} $InstallTypeUserRadio
  ${EndIf}

  nsDialogs::Show
FunctionEnd

Function InstallTypePageLeave
  ${NSD_GetState} $InstallTypeGlobalRadio $0
  ${If} $0 == ${BST_CHECKED}
    StrCpy $InstallMode "global"
  ${Else}
    StrCpy $InstallMode "user"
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
  Call WarnExistingInstalls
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
  FileWrite $0 "version=${APP_VERSION}$\r$\n"
  FileClose $0
  FileOpen $9 "${TEST_ROOT}\lang-probe-$LANGUAGE.txt" w
  FileWriteUTF16LE $9 "$LANGUAGE|$(InstallTypeTitle)|$(InstallTypeUser)|$(InstallTypeGlobal)|$(OptionsTitle)|$(OptionStartMenu)|$(OptionDesktop)|$(OptionAutoStart)|$(ElevationFailed)$\r$\n"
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

  Delete "$INSTDIR\Arpeggio.exe"
  Delete "$INSTDIR\Uninstall.exe"
  Delete "$INSTDIR\install-scope.txt"
  RMDir "$INSTDIR"

  !ifdef TEST_MODE
  FileOpen $0 "${TEST_ROOT}\last-uninstall.txt" w
  FileWrite $0 "mode=$InstallMode$\r$\n"
  FileWrite $0 "other_scope=$OtherScopePresent$\r$\n"
  FileWrite $0 "instdir=$INSTDIR$\r$\n"
  FileClose $0
  !endif
SectionEnd
