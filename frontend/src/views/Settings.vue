<script lang="ts" setup>
import { computed, inject, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import {
  GetSettings,
  UpdateSettings,
  ExportData,
  ExportDataToFile,
  ExportDiagnostics,
  ClearHistory,
  DataDir,
  GetAppVersion,
  GetWebsite,
  CheckForUpdate,
  OpenURL,
} from '../../wailsjs/go/main/App'
import {
  Settings as SettingsIcon, Keyboard, ClipboardList,
  Download, Trash2, Info, Database, X, AlertTriangle,
  Star, FileText, Image as ImageIcon, File as FileIcon,
  Link as LinkIcon, Code2, Puzzle, Smile,
} from 'lucide-vue-next'
import { t, lang } from '../i18n'
import type { Lang } from '../i18n'

const emit = defineEmits<{ (e: 'close'): void }>()

// 父组件 App.vue 提供：在已知会副作用性地把其它进程（如「系统设置」）
// 拉到前台、从而触发主面板 onWindowBlur 自动隐藏的操作前后，包一层即可
// 在窗口失焦的短暂时间窗内禁用自动隐藏。
// 详见 App.vue 中 withSuppressBlur 的定义注释，以及本文件 cmdQBehavior
// 切换 watcher 的注释。
const blurGuard = inject<{ withSuppressBlur: <T>(fn: () => T | Promise<T>, ms?: number) => Promise<T> } | null>('suppressBlurHide', null)

type Tab = 'general' | 'clipboard' | 'shortcut' | 'backup' | 'extensions' | 'about'
const activeTab = ref<Tab>('general')

// 扩展功能里有跨平台项（Emoji 总开关 / 显示完整表情库）和仅 macOS 项
// （Cmd+Q 行为）。扩展入口本身在所有平台都显示；仅平台相关的子区块在
// 模板中按 isMacPlatform 行级隐藏，与 tabModKey 的平台检测方式保持一致。
const isMacPlatform = navigator.platform.toUpperCase().includes('MAC') || navigator.userAgent.includes('Mac')

const navItems = computed(() => [
  { key: 'general' as Tab, label: t('navGeneral'), icon: SettingsIcon },
  { key: 'clipboard' as Tab, label: t('navClipboard'), icon: ClipboardList },
  { key: 'shortcut' as Tab, label: t('navShortcut'), icon: Keyboard },
  { key: 'backup' as Tab, label: t('navBackup'), icon: Database },
  { key: 'extensions' as Tab, label: t('navExtensions'), icon: Puzzle },
  { key: 'about' as Tab, label: t('navAbout'), icon: Info },
])

const form = reactive({
  hotkeyModifiers: [] as string[],
  hotkeyKey: 'V',
  maxItems: 1000,
  maxDays: 30,
  theme: 'dark',
  language: 'zh' as Lang,
  pasteTrigger: 'double' as 'single' | 'double',
  windowPosition: 'center',
  scrollTopOnShow: true,
  resetFilterOnShow: true,
  clearSearchOnShow: true,
  silentStart: false,
  showTrayIcon: true,
  showTaskbarIcon: false,
  trayIconStyle: 'color' as 'color' | 'gray',
  autoStart: false,
  tabHotkeysEnabled: true,
  // 扩展功能 —— Emoji
  emojiEnabled: true,
  extendedEmoji: false,
  // 扩展功能 —— macOS Cmd+Q 防误触
  cmdQBehavior: 'default' as 'default' | 'confirm' | 'disable',
  cmdQConfirmWindow: 1500,
})

const dataDir = ref('')
const saveMsg = ref('')
const recording = ref(false)
// 标记初次 load 完成前不触发自动保存
const loaded = ref(false)

// 关于页：版本号 + 检查更新
const appVersion = ref('0.0.0')
const websiteUrl = ref('https://github.com/Crequency/Arpeggio')
const updateChecking = ref(false)
const updateMsg = ref('')
const updateHasNew = ref(false)
const updateUrl = ref('')

async function onCheckUpdate() {
  if (updateChecking.value) return
  updateChecking.value = true
  updateMsg.value = ''
  updateHasNew.value = false
  updateUrl.value = ''
  try {
    const res: any = await CheckForUpdate()
    if (res && res.hasUpdate) {
      updateHasNew.value = true
      updateUrl.value = res.releaseUrl || ''
      updateMsg.value = t('newVersionAvailable', { v: res.latestVersion || '' })
    } else {
      updateMsg.value = t('upToDate')
    }
  } catch (e) {
    console.error(e)
    updateMsg.value = t('upToDate') // 无网络等错误静默当作"已是最新"
  } finally {
    updateChecking.value = false
  }
}

// 诊断包导出
const diagExporting = ref(false)
const diagMsg = ref('')
const diagMsgIsError = ref(false)

async function onExportDiag() {
  if (diagExporting.value) return
  diagExporting.value = true
  diagMsg.value = ''
  diagMsgIsError.value = false
  try {
    const path = await ExportDiagnostics()
    if (path) {
      diagMsg.value = t('exportDiagDone', { path })
    }
  } catch (e: any) {
    diagMsgIsError.value = true
    diagMsg.value = t('exportDiagFail') + (e?.message ? ': ' + e.message : '')
  } finally {
    diagExporting.value = false
  }
}
async function onOpenRelease() {
  if (updateUrl.value) await OpenURL(updateUrl.value)
}

const hotkeyDisplay = computed(() => {
  const parts = [...form.hotkeyModifiers.map(m => m.charAt(0).toUpperCase() + m.slice(1))]
  parts.push(form.hotkeyKey)
  return parts.join(' + ')
})

// 切换分类的固定快捷键。
// keyDisplay 仅作展示用——实际绑定在后端 hotkey.Manager 与 App.vue 的 onKeyDown 中。
// 与 App.vue 的 typeOptions 顺序保持一致（1..6=收藏/文本/图片/文件/链接/代码）。
// 注：0="全部" 不在此列表 —— 由主热键直接唤起，无需独立分类热键。
// macOS 上 Option(Alt)+数字 被系统拦截，改用 Cmd+数字。
// 复用顶部定义的 isMacPlatform，避免重复检测平台。
const tabModKey = isMacPlatform ? 'Cmd' : 'Alt'
const tabShortcuts = computed(() => [
  { keys: [`${tabModKey} + 1`], label: t('favorite'), icon: Star },
  { keys: [`${tabModKey} + 2`], label: t('text'), icon: FileText },
  { keys: [`${tabModKey} + 3`], label: t('image'), icon: ImageIcon },
  { keys: [`${tabModKey} + 4`], label: t('file'), icon: FileIcon },
  { keys: [`${tabModKey} + 5`], label: t('link'), icon: LinkIcon },
  { keys: [`${tabModKey} + 6`], label: t('code'), icon: Code2 },
])

// 应用内快捷键。仅在主面板有焦点时生效，不参与全局热键注册。
// keys 多按键以 sep（默认 '/'）分隔展示，表示"任一可用"。
// 与 App.vue::onKeyDown 中的实际绑定保持同步，改一处需要同改另一处。
const appShortcuts = computed(() => [
  { label: t('appSwitchTab'),  keys: ['Tab', 'Shift + Tab', '←', '→'] },
  { label: t('appMoveSelect'), keys: ['↑', '↓'] },
  // 空格：在"选择"和"粘贴"之间，用于预览/关闭详情面板。
  // 与 App.vue::onKeyDown 中的实际绑定保持同步——仅当搜索框为空时
  // 才升级为预览快捷键，否则作为普通字符输入。
  { label: t('appPreview'),    keys: ['Space'] },
  // 双击空格：按选中项类型分发到"专属操作"——image→保存、file→在文件夹中显示、link→浏览器打开。
  // text/code 等无专属动作的类型不进双击窗口（见 App.vue::hasPrimaryAction）。
  // 两个 Space 是"先后连按"语义，故用空串 sep（不走默认的"/"任一分隔符）。
  { label: t('appPrimaryAction'), keys: ['Space', 'Space'], sep: '' },
  { label: t('appPaste'),      keys: [t('triggerDouble'), 'Enter'] },
  { label: t('appDelete'),     keys: ['Delete', 'Backspace'] },
  { label: t('appClose'),      keys: ['Esc'] },
])

function setLang(v: Lang) {
  form.language = v
  lang.value = v
}

function setTheme(val: string) {
  form.theme = val
  document.documentElement.setAttribute('data-theme', val)
}

async function load() {
  const s: any = await GetSettings()
  form.hotkeyModifiers = [...(s.hotkeyModifiers || ['ctrl', 'shift'])]
  form.hotkeyKey = s.hotkeyKey || 'V'
  form.maxItems = s.maxItems ?? 1000
  form.maxDays = s.maxDays ?? 30
  form.theme = s.theme || 'dark'
  form.language = (s.language || 'zh') as Lang
  lang.value = form.language
  form.pasteTrigger = (s.pasteTrigger === 'single' ? 'single' : 'double')
  form.windowPosition = s.windowPosition || 'center'
  form.scrollTopOnShow = s.scrollTopOnShow !== false
  form.resetFilterOnShow = s.resetFilterOnShow !== false
  form.clearSearchOnShow = s.clearSearchOnShow !== false
  form.silentStart = !!s.silentStart
  form.showTrayIcon = s.showTrayIcon !== false
  form.showTaskbarIcon = !!s.showTaskbarIcon
  form.trayIconStyle = (s.trayIconStyle === 'gray' ? 'gray' : 'color')
  form.autoStart = !!s.autoStart
  form.tabHotkeysEnabled = s.tabHotkeysEnabled !== false // 缺失/旧配置默认开启
  // 扩展功能 —— Emoji
  form.emojiEnabled = s.emojiEnabled !== false // 缺失/旧配置默认开启
  form.extendedEmoji = !!s.extendedEmoji
  // 扩展功能 —— Cmd+Q 策略。旧配置缺失时默认 "default"。
  form.cmdQBehavior = (['confirm', 'disable'].includes(s.cmdQBehavior) ? s.cmdQBehavior : 'default') as typeof form.cmdQBehavior
  form.cmdQConfirmWindow = (typeof s.cmdQConfirmWindow === 'number' && s.cmdQConfirmWindow > 0) ? s.cmdQConfirmWindow : 1500
  dataDir.value = await DataDir()
  try { appVersion.value = await GetAppVersion() } catch {}
  try { websiteUrl.value = await GetWebsite() } catch {}
  // load 完成后再允许自动保存，避免 watch 初始触发回写
  loaded.value = true
}

// 将当前 form 同步到后端。调用方负责做必要的值校验。
async function autoSave() {
  try {
    await UpdateSettings({
      hotkeyModifiers: form.hotkeyModifiers,
      hotkeyKey: form.hotkeyKey,
      maxItems: Number(form.maxItems),
      maxDays: Number(form.maxDays),
      theme: form.theme,
      language: form.language,
      pasteTrigger: form.pasteTrigger,
      windowPosition: form.windowPosition,
      scrollTopOnShow: form.scrollTopOnShow,
      resetFilterOnShow: form.resetFilterOnShow,
      clearSearchOnShow: form.clearSearchOnShow,
      silentStart: form.silentStart,
      showTrayIcon: form.showTrayIcon,
      showTaskbarIcon: form.showTaskbarIcon,
      trayIconStyle: form.trayIconStyle,
      autoStart: form.autoStart,
      tabHotkeysEnabled: form.tabHotkeysEnabled,
      emojiEnabled: form.emojiEnabled,
      extendedEmoji: form.extendedEmoji,
      cmdQBehavior: form.cmdQBehavior,
      cmdQConfirmWindow: Number(form.cmdQConfirmWindow),
    } as any)
    saveMsg.value = t('saved')
    setTimeout(() => { saveMsg.value = '' }, 1500)
  } catch (e: any) {
    saveMsg.value = t('saveFailed') + (e?.message || e)
  }
}

// 立即保存（用于 toggle/seg-ctrl/hotkey 这类离散变更）
function watchImmediate<T>(getter: () => T) {
  watch(getter, () => { if (loaded.value) autoSave() })
}

// 数值输入失焦时保存：规范化非法值（空/负数 -> 0），避免写入中间态
function onNumberBlur(field: 'maxItems' | 'maxDays') {
  const raw = form[field] as unknown
  let n = Number(raw)
  if (!Number.isFinite(n) || n < 0) n = 0
  n = Math.floor(n)
  form[field] = n
  if (loaded.value) autoSave()
}

// Cmd+Q 确认时间窗：限定 300..10000，避免写入极端值
function onCmdQWindowBlur() {
  let n = Number(form.cmdQConfirmWindow)
  if (!Number.isFinite(n) || n < 300) n = 300
  if (n > 10000) n = 10000
  form.cmdQConfirmWindow = Math.floor(n)
  if (loaded.value) autoSave()
}

// 所有离散字段：变更即写盘
watchImmediate(() => form.theme)
watchImmediate(() => form.language)
watchImmediate(() => form.pasteTrigger)
watchImmediate(() => form.windowPosition)
watchImmediate(() => form.scrollTopOnShow)
watchImmediate(() => form.resetFilterOnShow)
watchImmediate(() => form.clearSearchOnShow)
watchImmediate(() => form.silentStart)
watchImmediate(() => form.showTrayIcon)
watchImmediate(() => form.showTaskbarIcon)
watchImmediate(() => form.trayIconStyle)
watchImmediate(() => form.autoStart)
watchImmediate(() => form.tabHotkeysEnabled)
watchImmediate(() => form.emojiEnabled)
watchImmediate(() => form.extendedEmoji)
watchImmediate(() => form.hotkeyKey)
watchImmediate(() => form.hotkeyModifiers.join('+'))
// 扩展功能：Cmd+Q 策略切换即写盘；时间窗用 number 输入的 blur 触发。
//
// 注意：在 macOS 上，把策略切到 confirm/disable 时，后端会尝试启用 L0
// 全局拦截（CGEventTap）。若用户尚未授予「输入监控」权限，后端可能会
// OpenInputMonitoringPrefs() 把「系统设置」拉到前台 —— 这会让 Arpeggio
// 主面板失去 key window 状态，触发 App.vue 的 onWindowBlur 自动 HideWindow。
// 用户感知是"来回切几下按钮，主界面突然消失了"。
// 这里用 blurGuard 在切换前后压住自动隐藏一段时间窗作为前端兜底；
// 后端也已做"进程内仅引导一次"去重（见 app.go cmdQTapPermGuideOnce）。
watch(() => form.cmdQBehavior, () => {
  if (!loaded.value) return
  if (blurGuard) {
    blurGuard.withSuppressBlur(() => autoSave(), 1200)
  } else {
    autoSave()
  }
})
// 注意：form.maxItems / form.maxDays / form.cmdQConfirmWindow 不使用 watch，
// 改为输入框 blur/回车时触发保存

async function doExport() {
  await ExportDataToFile()
}

async function doClear() {
  if (!(await showConfirm(t('clearConfirm')))) return
  await ClearHistory()
  saveMsg.value = t('cleared')
  setTimeout(() => (saveMsg.value = ''), 2000)
}

// 自定义确认弹窗（替代浏览器原生 window.confirm，保持应用内一致的 UI 风格）
const confirmVisible = ref(false)
const confirmMsg = ref('')
let confirmResolve: ((v: boolean) => void) | null = null

function showConfirm(msg: string): Promise<boolean> {
  confirmMsg.value = msg
  confirmVisible.value = true
  return new Promise(resolve => { confirmResolve = resolve })
}
function onConfirmOk() { confirmVisible.value = false; confirmResolve?.(true) }
function onConfirmCancel() { confirmVisible.value = false; confirmResolve?.(false) }

// 确认弹窗显示期间接管键盘：Enter=确认 / Esc=取消。
// 用 capture 阶段 + stopPropagation 吞掉所有其他键，防止冒到输入框/按钮的原生行为
// （例如弹框时 Delete/Backspace 不应触发数字输入框的清空、Esc 不应触发其他层级的关闭）。
function onConfirmKey(e: KeyboardEvent) {
  if (e.key === 'Enter') {
    e.preventDefault(); e.stopPropagation()
    onConfirmOk()
  } else if (e.key === 'Escape') {
    e.preventDefault(); e.stopPropagation()
    onConfirmCancel()
  } else {
    e.preventDefault(); e.stopPropagation()
  }
}
watch(confirmVisible, (v) => {
  if (v) window.addEventListener('keydown', onConfirmKey, true)
  else window.removeEventListener('keydown', onConfirmKey, true)
})
onBeforeUnmount(() => window.removeEventListener('keydown', onConfirmKey, true))

function startRecording() { recording.value = true }

function onRecordKey(e: KeyboardEvent) {
  e.preventDefault()
  e.stopPropagation()
  const result = normalizeKey(e)
  if (!result) return
  form.hotkeyModifiers = result.mods
  form.hotkeyKey = result.key
  recording.value = false
}

function normalizeKey(e: KeyboardEvent): { mods: string[], key: string } | null {
  const mods: string[] = []
  if (e.ctrlKey) mods.push('ctrl')
  if (e.shiftKey) mods.push('shift')
  if (e.altKey) mods.push('alt')
  if (e.metaKey) mods.push('cmd')
  const ignoredKeys = ['Control', 'Shift', 'Alt', 'Meta']
  if (ignoredKeys.includes(e.key)) return null
  if (mods.length === 0) return null
  let key = e.key
  const keyMap: Record<string, string> = {
    ' ': 'Space', 'ArrowUp': 'Up', 'ArrowDown': 'Down',
    'ArrowLeft': 'Left', 'ArrowRight': 'Right',
    'Enter': 'Enter', 'Return': 'Enter',
    'Escape': 'Escape', 'Esc': 'Escape',
    'Backspace': 'Backspace', 'Delete': 'Delete', 'Tab': 'Tab',
  }
  if (keyMap[key]) key = keyMap[key]
  else if (key.length === 1 && /[a-z]/.test(key)) key = key.toUpperCase()
  else if (/^F(\d+)$/.test(key)) { /* F keys */ }
  else if (key.length === 1) { /* any single char */ }
  else key = key // accept as-is
  return { mods, key }
}

onMounted(load)
</script>

<template>
  <div class="pref">
    <div class="drag-region pref-titlebar">
      <SettingsIcon :size="14" class="titlebar-icon" />
      <span class="titlebar-text">{{ t('settings') }}</span>
      <button class="titlebar-close" @click="emit('close')" :title="t('closeSettings')">
        <X :size="16" />
      </button>
    </div>

    <div class="pref-body">
      <aside class="pref-nav">
        <nav class="nav-list">
          <button v-for="item in navItems" :key="item.key"
            class="nav-item" :class="{ active: activeTab === item.key }"
            @click="activeTab = item.key">
            <component :is="item.icon" :size="16" />
            <span>{{ item.label }}</span>
          </button>
        </nav>
      </aside>

      <main class="pref-content">
      <!-- 通用 -->
      <div v-if="activeTab === 'general'" class="panel">
        <div class="section-title">{{ t('appSettings') }}</div>
        <div class="section-card">
          <div class="card-row">
            <span>{{ t('launchOnLogin') }}</span>
            <label class="tgl"><input type="checkbox" v-model="form.autoStart" /><span class="tgl-slider"></span></label>
          </div>
          <div class="card-row">
            <div class="row-label">
              <span>{{ t('silentStart') }}</span>
              <p class="desc-inline">{{ t('silentStartDesc') }}</p>
            </div>
            <label class="tgl"><input type="checkbox" v-model="form.silentStart" /><span class="tgl-slider"></span></label>
          </div>
          <div class="card-row">
            <div class="row-label">
              <span>{{ t('showTrayIcon') }}</span>
            </div>
            <label class="tgl"><input type="checkbox" v-model="form.showTrayIcon" /><span class="tgl-slider"></span></label>
          </div>
          <div class="card-row">
            <div class="row-label">
              <span>{{ t('showTaskbarIcon') }}</span>
            </div>
            <label class="tgl"><input type="checkbox" v-model="form.showTaskbarIcon" /><span class="tgl-slider"></span></label>
          </div>
        </div>

        <div class="section-title">{{ t('appearSettings') }}</div>
        <div class="section-card">
          <div class="card-row">
            <span>{{ t('language') }}</span>
            <div class="seg-ctrl seg-sm">
              <button :class="{ active: form.language === 'zh' }" @click="setLang('zh')">简体中文</button>
              <button :class="{ active: form.language === 'zh-TW' }" @click="setLang('zh-TW')">繁體中文</button>
              <button :class="{ active: form.language === 'en' }" @click="setLang('en')">English</button>
            </div>
          </div>
          <div class="card-row">
            <span>{{ t('theme') }}</span>
            <div class="seg-ctrl seg-sm">
              <button :class="{ active: form.theme === 'dark' }" @click="setTheme('dark')">{{ t('dark') }}</button>
              <button :class="{ active: form.theme === 'light' }" @click="setTheme('light')">{{ t('light') }}</button>
            </div>
          </div>
          <div class="card-row">
            <span>{{ t('trayIconStyle') }}</span>
            <div class="seg-ctrl seg-sm">
              <button :class="{ active: form.trayIconStyle === 'color' }" @click="form.trayIconStyle = 'color'">{{ t('trayIconColor') }}</button>
              <button :class="{ active: form.trayIconStyle === 'gray' }" @click="form.trayIconStyle = 'gray'">{{ t('trayIconGray') }}</button>
            </div>
          </div>
        </div>

        <div class="section-title">{{ t('updateSettings') }}</div>
        <div class="section-card">
          <div class="card-row">
            <span>{{ t('autoCheckUpdate') }}</span>
            <span class="badge">{{ t('comingSoon') }}</span>
          </div>
          <div class="card-row">
            <span>{{ t('checkUpdate') }}</span>
            <div class="check-update-row">
              <span class="check-update-msg" :class="{ 'has-update': updateHasNew }">
                {{ updateMsg }}
                <button v-if="updateHasNew && updateUrl" class="btn-link" @click="onOpenRelease">{{ t('download') }}</button>
              </span>
              <button class="btn-outline btn-sm" :disabled="updateChecking" @click="onCheckUpdate">
                {{ updateChecking ? t('checking') : t('checkUpdate') }}
              </button>
            </div>
          </div>
        </div>

        <span v-if="saveMsg" class="save-msg toast">{{ saveMsg }}</span>
      </div>

      <!-- 剪贴板 -->
      <div v-if="activeTab === 'clipboard'" class="panel">
        <div class="section-title">{{ t('contentSettings') }}</div>
        <div class="section-card">
          <div class="card-row">
            <span>{{ t('pasteBehavior') }}</span>
            <div class="seg-ctrl compact">
              <button :class="{ active: form.pasteTrigger === 'single' }" @click="form.pasteTrigger = 'single'">{{ t('triggerSingle') }}</button>
              <button :class="{ active: form.pasteTrigger === 'double' }" @click="form.pasteTrigger = 'double'">{{ t('triggerDouble') }}</button>
            </div>
          </div>
        </div>

        <div class="section-title">{{ t('windowSettings') }}</div>
        <div class="section-card">
          <div class="card-row">
            <div class="row-label">
              <span>{{ t('windowPosition') }}</span>
            </div>
            <div class="seg-ctrl compact">
              <button :class="{ active: form.windowPosition === 'follow' }" @click="form.windowPosition = 'follow'">{{ t('wpFollow') }}</button>
              <button :class="{ active: form.windowPosition === 'remember' }" @click="form.windowPosition = 'remember'">{{ t('wpRemember') }}</button>
              <button :class="{ active: form.windowPosition === 'center' }" @click="form.windowPosition = 'center'">{{ t('wpCenter') }}</button>
            </div>
          </div>
          <div class="card-row">
            <div class="row-label">
              <span>{{ t('scrollTopOnShow') }}</span>
              <p class="desc-inline">{{ t('scrollTopOnShowDesc') }}</p>
            </div>
            <label class="tgl"><input type="checkbox" v-model="form.scrollTopOnShow" /><span class="tgl-slider"></span></label>
          </div>
          <div class="card-row">
            <span>{{ t('resetFilterOnShow') }}</span>
            <label class="tgl"><input type="checkbox" v-model="form.resetFilterOnShow" /><span class="tgl-slider"></span></label>
          </div>
          <div class="card-row">
            <span>{{ t('clearSearchOnShow') }}</span>
            <label class="tgl"><input type="checkbox" v-model="form.clearSearchOnShow" /><span class="tgl-slider"></span></label>
          </div>
        </div>

        <span v-if="saveMsg" class="save-msg toast">{{ saveMsg }}</span>
      </div>

      <!-- 快捷键 -->
      <div v-if="activeTab === 'shortcut'" class="panel">
        <div class="section-title">{{ t('shortcutTitle') }}</div>
        <div class="section-card">
          <div class="card-row">
            <div class="row-label">
              <span>{{ t('togglePanel') }}</span>
              <p class="desc-inline">{{ t('shortcutDesc') }}</p>
            </div>
            <div class="hotkey-recorder" :class="{ recording }"
              tabindex="0" @click="startRecording" @keydown="recording && onRecordKey($event)"
              @blur="recording = false">
              <span v-if="recording" class="rec-hint animate-pulse-soft">{{ t('pressCombo') }}</span>
              <span v-else class="hotkey-display">{{ hotkeyDisplay }}</span>
            </div>
          </div>
        </div>

        <div class="section-title">{{ t('switchTabTitle') }}</div>
        <div class="section-card">
          <div class="card-row">
            <div class="row-label">
              <span>{{ t('tabHotkeysEnabled') }}</span>
              <p class="desc-inline">{{ t('switchTabDesc') }}</p>
            </div>
            <label class="tgl"><input type="checkbox" v-model="form.tabHotkeysEnabled" /><span class="tgl-slider"></span></label>
          </div>
          <div v-for="s in tabShortcuts" :key="s.label" class="card-row" :class="{ disabled: !form.tabHotkeysEnabled }">
            <div class="tab-shortcut-label">
              <component :is="s.icon" :size="16" />
              <span>{{ s.label }}</span>
            </div>
            <div class="kbd-group">
              <template v-for="(k, i) in s.keys" :key="k">
                <span v-if="i > 0" class="kbd-sep">/</span>
                <kbd class="kbd">{{ k }}</kbd>
              </template>
            </div>
          </div>
        </div>

        <!-- 应用内快捷键：仅在面板内生效，不参与全局注册，无需开关。
             视觉上与上方"全局/分类"快捷键区分：左侧纯文字标签（无图标），右侧 kbd 徽章风格。 -->
        <div class="section-title">{{ t('appShortcutsTitle') }}</div>
        <div class="section-card">
          <div class="card-row stack">
            <p class="desc-inline">{{ t('appShortcutsDesc') }}</p>
          </div>
          <div v-for="s in appShortcuts" :key="s.label" class="card-row">
            <span class="app-shortcut-label">{{ s.label }}</span>
            <div class="kbd-group">
              <template v-for="(k, i) in s.keys" :key="i">
                <span v-if="i > 0 && (s.sep ?? '/') !== ''" class="kbd-sep">{{ s.sep ?? '/' }}</span>
                <kbd class="kbd">{{ k }}</kbd>
              </template>
            </div>
          </div>
        </div>

        <span v-if="saveMsg" class="save-msg toast">{{ saveMsg }}</span>
      </div>

      <!-- 数据管理 -->
      <div v-if="activeTab === 'backup'" class="panel">
        <div class="section-title">{{ t('dataSecurity') }}</div>
        <div class="section-card">
          <div class="card-row stack">
            <p class="desc-inline">{{ t('dataSecurityDesc') }}</p>
          </div>
          <div class="card-row">
            <span>{{ t('dataDir') }}</span>
            <code class="path">{{ dataDir }}</code>
          </div>
        </div>

        <div class="section-title">{{ t('storageSettings') }}</div>
        <div class="section-card">
          <div class="card-row">
            <span>{{ t('maxItems') }}</span>
            <div class="input-group">
              <input
                type="number" min="0" v-model="form.maxItems"
                @blur="onNumberBlur('maxItems')"
                @keydown.enter.prevent="($event.target as HTMLInputElement).blur()"
              />
              <span class="unit">{{ t('maxItemsUnit') }}</span>
            </div>
          </div>
          <div class="card-row">
            <span>{{ t('maxDays') }}</span>
            <div class="input-group">
              <input
                type="number" min="0" v-model="form.maxDays"
                @blur="onNumberBlur('maxDays')"
                @keydown.enter.prevent="($event.target as HTMLInputElement).blur()"
              />
              <span class="unit">{{ t('maxDaysUnit') }}</span>
            </div>
          </div>
        </div>

        <div class="section-title">{{ t('importExport') }}</div>
        <div class="section-card">
          <div class="card-row">
            <div class="row-label">
              <span>{{ t('exportData') }}</span>
              <p class="desc-inline">{{ t('exportDesc') }}</p>
            </div>
            <button class="btn-outline" @click="doExport">
              <Download :size="14" />
              {{ t('exportJson') }}
            </button>
          </div>
          <div class="card-row disabled">
            <div class="row-label">
              <span>{{ t('importData') }}</span>
              <p class="desc-inline">{{ t('importDesc') }}</p>
            </div>
            <span class="badge">{{ t('comingSoon') }}</span>
          </div>
        </div>

        <div class="danger-zone">
          <button class="btn-danger" @click="doClear">
            <Trash2 :size="14" />
            {{ t('clearUnfav') }}
          </button>
        </div>

        <span v-if="saveMsg" class="save-msg toast">{{ saveMsg }}</span>
      </div>

      <!-- 扩展功能：包含跨平台的 Emoji 区块和仅 macOS 的 Cmd+Q 区块。 -->
      <div v-if="activeTab === 'extensions'" class="panel">
        <!-- Emoji 总开关 + 显示完整表情库（所有平台） -->
        <div class="section-title">
          <span>{{ t('extEmojiTitle') }}</span>
        </div>
        <div class="section-card">
          <div class="card-row">
            <div class="row-label">
              <span>{{ t('extEmojiEnabled') }}</span>
              <p class="desc-inline">{{ t('extEmojiEnabledDesc') }}</p>
            </div>
            <label class="tgl"><input type="checkbox" v-model="form.emojiEnabled" /><span class="tgl-slider"></span></label>
          </div>
          <div class="card-row" :class="{ disabled: !form.emojiEnabled }">
            <div class="row-label">
              <span>{{ t('extEmojiFull') }}</span>
              <p class="desc-inline">{{ t('extEmojiFullDesc') }}</p>
            </div>
            <label class="tgl"><input type="checkbox" v-model="form.extendedEmoji" /><span class="tgl-slider"></span></label>
          </div>
        </div>

        <!-- Cmd+Q 防误触（仅 macOS，非 mac 平台行级隐藏整段） -->
        <template v-if="isMacPlatform">
          <div class="section-title">{{ t('cmdQSection') }}</div>
          <div class="section-card">
            <div class="card-row stack">
              <p class="desc-inline">{{ t('cmdQDesc') }}</p>
            </div>
            <div class="card-row">
              <div class="row-label">
                <span>{{ t('cmdQBehavior') }}</span>
                <p class="desc-inline">
                  <template v-if="form.cmdQBehavior === 'default'">{{ t('cmdQDefaultDesc') }}</template>
                  <template v-else-if="form.cmdQBehavior === 'confirm'">{{ t('cmdQConfirmDesc') }}</template>
                  <template v-else>{{ t('cmdQDisableDesc') }}</template>
                </p>
              </div>
              <div class="seg-ctrl seg-sm">
                <button :class="{ active: form.cmdQBehavior === 'default' }" @click="form.cmdQBehavior = 'default'">{{ t('cmdQDefault') }}</button>
                <button :class="{ active: form.cmdQBehavior === 'confirm' }" @click="form.cmdQBehavior = 'confirm'">{{ t('cmdQConfirm') }}</button>
                <button :class="{ active: form.cmdQBehavior === 'disable' }" @click="form.cmdQBehavior = 'disable'">{{ t('cmdQDisable') }}</button>
              </div>
            </div>
            <!-- 仅在 "confirm" 模式下展示时间窗输入，避免迷惑 -->
            <div v-if="form.cmdQBehavior === 'confirm'" class="card-row">
              <span>{{ t('cmdQConfirmWindow') }}</span>
              <div class="input-group">
                <input
                  type="number" min="300" max="10000" step="100"
                  v-model="form.cmdQConfirmWindow"
                  @blur="onCmdQWindowBlur"
                  @keydown.enter.prevent="($event.target as HTMLInputElement).blur()"
                />
                <span class="unit">{{ t('cmdQConfirmWindowUnit') }}</span>
              </div>
            </div>
          </div>
        </template>

        <span v-if="saveMsg" class="save-msg toast">{{ saveMsg }}</span>
      </div>

      <!-- 关于 -->
      <div v-if="activeTab === 'about'" class="panel">
        <div class="about-card">
          <img class="about-logo" src="/appicon.png" />
          <div class="about-info">
            <div class="about-name">Arpeggio</div>
            <div class="about-ver">v{{ appVersion }}</div>
          </div>
        </div>
        <div class="about-desc">
          <p>{{ t('aboutDesc1') }}</p>
          <p>{{ t('aboutDesc2') }}</p>
          <p>{{ t('aboutDesc3') }}</p>
        </div>
        <div class="about-links">
          <div class="link-row"><span class="link-label">{{ t('techStack') }}</span><span>Go · Vue 3 · Wails · SQLite</span></div>
          <div class="link-row"><span class="link-label">{{ t('website') }}</span><a class="about-link" :href="websiteUrl" target="_blank" rel="noopener noreferrer">{{ websiteUrl.replace(/^https?:\/\//, '').replace(/\/$/, '') }}</a></div>
          <div class="link-row"><span class="link-label">{{ t('license') }}</span><span>Apache-2.0</span></div>
        </div>
        <div class="about-diag">
          <div class="about-diag-info">
            <span class="about-diag-title">{{ t('exportDiag') }}</span>
            <span class="about-diag-desc">{{ t('exportDiagDesc') }}</span>
          </div>
          <button class="btn-outline btn-sm" :disabled="diagExporting" @click="onExportDiag">
            <Download :size="14" />
            {{ diagExporting ? t('exportDiagDoing') : t('exportDiag') }}
          </button>
          <div v-if="diagMsg" class="diag-msg" :class="{ 'diag-msg-error': diagMsgIsError }">{{ diagMsg }}</div>
        </div>
      </div>
    </main>
    </div>

    <!-- 确认弹窗 -->
    <Transition name="fade">
      <div v-if="confirmVisible" class="confirm-mask" @click.self="onConfirmCancel">
        <div class="confirm-box">
          <div class="confirm-icon"><AlertTriangle :size="24" /></div>
          <div class="confirm-body">
            <div class="confirm-title">{{ t('confirmOp') }}</div>
            <div class="confirm-msg">{{ confirmMsg }}</div>
          </div>
          <div class="confirm-actions">
            <button class="cbtn cbtn-cancel" @click="onConfirmCancel">{{ t('cancel') }}</button>
            <button class="cbtn cbtn-ok" @click="onConfirmOk">{{ t('ok') }}</button>
          </div>
        </div>
      </div>
    </Transition>
  </div>
</template>

<style scoped>
/* ==========================================================================
   设置页：组件专属样式
   --------------------------------------------------------------------------
   设计语言：音乐意象（琶音）· 克制为先。
   规则：
   - 颜色/圆角/字号/动效一律取自 DESIGN.md 第 2 节 token，不写死色值
   - 不使用透明度修饰符（颜色是 hex 变量，bg-accent/50 会生成无效值）
   - 布局/间距等一次性样式直接写在模板 utility 上；下列 class 是「被多处复用」
     或「需要状态 / 后代 / 伪元素联动」的组件部件，用「普通规则 + @apply」表达。
     注意：SFC 的 style 块内不能写 @layer —— 文件内没有 @tailwind 指令时，
     Tailwind 3.4 会对孤立的 @layer 直接抛错（@layer 只用于 src/style.css）
   - :deep() 用于必须穿透选择器（表单控件原生样式、子元素伪元素），
     Tailwind 的 @apply 无法表达这些选择器
   ========================================================================== */
/* —— 外壳 —— */
.pref {
  @apply flex h-full flex-col bg-surface;
}
/* 标题栏拖拽行为仍由全局 style.css 的 .drag-region 提供（--wails-draggable） */
.pref-titlebar {
  @apply flex h-10 flex-shrink-0 items-center gap-2 border-b border-line bg-surface-sidebar px-3 select-none;
}
.titlebar-icon {
  @apply text-ink-muted;
}
.titlebar-text {
  @apply flex-1 text-sm text-ink-secondary;
}
/* 关闭按钮：hover 用 danger 表示「关闭/危险」，
   原先的 #e81123 属 Windows 系统红，不在 token 表内，按 token 化要求收敛为 danger */
.titlebar-close {
  @apply no-drag flex h-7 w-7 cursor-pointer items-center justify-center rounded-chip border-none bg-transparent text-ink-secondary transition-colors duration-fast;
}
.titlebar-close:hover {
  @apply bg-danger text-surface;
}

.pref-body {
  @apply flex flex-1 overflow-hidden;
}

/* —— 左侧分类导航 —— */
.pref-nav {
  @apply w-[124px] flex-shrink-0 overflow-y-auto border-r border-line bg-surface-sidebar py-2.5;
}
.nav-list {
  @apply flex flex-col gap-0.5 px-1;
}
.nav-item {
  @apply no-drag flex cursor-pointer items-center gap-1.5 rounded-chip border-none bg-transparent px-2.5 py-2 text-left text-sm leading-5 text-ink-secondary transition-colors duration-fast;
}
.nav-item:hover {
  @apply bg-surface-elevated text-ink;
}
/* 选中态（Fluent NavigationView）：浅底 + 左侧 3px 强调条，不做整块填色 */
.nav-item.active {
  @apply bg-surface-active text-ink;
  box-shadow: inset 3px 0 0 var(--accent);
}

/* —— 右侧内容区 —— */
.pref-content {
  @apply flex-1 overflow-y-auto px-3.5 py-4 text-left;
}
.section-title {
  @apply m-0 mb-2 mt-4 flex items-center gap-1.5 text-base font-semibold text-ink;
}
.section-title:first-child {
  @apply mt-0;
}
.section-card {
  @apply mb-1.5 overflow-hidden rounded-item border border-line-light bg-surface-elevated;
}
.card-row {
  @apply flex items-center justify-between gap-2 border-b border-line-light px-3.5 py-3 text-sm text-ink;
}
.card-row:last-child {
  @apply border-b-0;
}
/* 整行禁用（扩展项联动关闭） */
.card-row.disabled {
  @apply pointer-events-none opacity-45;
}
/* 说明文字独占一行 */
.card-row.stack {
  @apply block;
}
/* 行内左侧标签块（原 `.card-row > div:not([class])` 的显式化） */
.row-label {
  @apply flex min-w-0 flex-col gap-0.5;
}
.card-row.stack .desc-inline {
  @apply text-xs leading-relaxed text-ink-secondary;
}
.desc-inline {
  @apply m-0 text-2xs text-ink-muted;
}
/* 数据目录路径：长路径横向滚动，不换行 */
.card-row .path {
  @apply ml-2.5 min-w-0 flex-1 overflow-x-auto overflow-y-hidden whitespace-nowrap text-right font-mono text-xs text-ink-secondary;
}

/* 数字输入 + 单位 */
.input-group {
  @apply flex items-center gap-2;
}
.unit {
  @apply text-xs text-ink-muted;
}
.path {
  @apply inline-block rounded-chip bg-surface-elevated px-2.5 py-1 text-left text-xs text-ink-secondary;
}
/* 表单控件：原生控件样式（含 :focus / 数字微调箭头）只能用后代选择器表达 */
.input-group :deep(input),
.input-group :deep(select) {
  @apply w-[100px] rounded-chip border border-line bg-surface-elevated px-2.5 py-1.5 text-sm text-ink outline-none transition-colors duration-fast;
}
.input-group :deep(input:focus),
.input-group :deep(select:focus) {
  @apply border-accent focus-ring;
}

/* —— 开关（模板结构 .tgl > input[checkbox] + .tgl-slider 保持不变）——
   选中态用兄弟选择器，语义与改造前一致：input:checked + slider */
/* Fluent ToggleSwitch：轨道 40×20，滑块 12×12，关闭态滑块为次级色、开启态为底色 */
.tgl {
  @apply relative h-5 w-10 flex-shrink-0;
}
.tgl :deep(input) {
  @apply h-0 w-0 opacity-0;
}
.tgl-slider {
  @apply absolute inset-0 cursor-pointer rounded-pill border border-line bg-line transition-colors duration-base;
}
.tgl-slider::before {
  content: '';
  @apply absolute bottom-1 left-1 h-3 w-3 rounded-pill bg-ink-secondary transition-transform duration-base;
}
.tgl :deep(input:checked) + .tgl-slider {
  @apply border-accent bg-accent;
}
.tgl :deep(input:checked) + .tgl-slider::before {
  @apply bg-surface-elevated;
  transform: translateX(20px);
}
.tgl :deep(input:focus-visible) + .tgl-slider {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

/* —— 分段控件 ——
   选中态 .active 由模板 :class 提供，判定条件未改动 */
.seg-ctrl {
  @apply inline-flex flex-shrink-0 overflow-hidden rounded-chip border border-line bg-surface whitespace-nowrap;
}
.seg-ctrl button {
  @apply cursor-pointer border-none bg-transparent px-4 py-1.5 text-sm whitespace-nowrap text-ink-secondary transition-colors duration-fast;
}
.seg-ctrl button:not(:last-child) {
  @apply border-r border-line;
}
.seg-ctrl button.active {
  @apply bg-accent text-surface;
}
.seg-ctrl button:hover:not(.active) {
  @apply bg-surface-hover;
}
.seg-ctrl button:focus-visible {
  @apply focus-ring;
}
/* 紧凑尺寸（原 .seg-sm / .compact 合并为同一套紧凑刻度） */
.seg-ctrl.seg-sm button,
.seg-ctrl.compact button {
  @apply px-2.5 py-1 text-xs;
}

/* —— 按钮 —— */
.btn-outline {
  @apply inline-flex flex-shrink-0 cursor-pointer items-center gap-1.5 rounded-chip border border-line bg-surface-elevated px-3.5 py-1.5 text-sm whitespace-nowrap text-ink transition-colors duration-fast;
}
.btn-outline:hover {
  @apply border-ink-muted bg-surface-hover;
}
.btn-outline:focus-visible {
  @apply focus-ring;
}
.btn-outline:disabled {
  @apply cursor-not-allowed opacity-60;
}
.btn-outline.btn-sm {
  @apply px-2.5 py-1 text-xs;
}
.btn-danger {
  @apply inline-flex cursor-pointer items-center gap-1.5 rounded-chip border border-danger bg-transparent px-3.5 py-1.5 text-sm text-danger transition-colors duration-fast;
}
/* 危险按钮的悬停底色：token 表未提供 danger 的半透明底，
   这里用 color-mix 由 danger token 派生（依然只有 token 里的色值） */
.btn-danger:hover {
  background: color-mix(in srgb, var(--danger) 10%, transparent);
}
.btn-danger:focus-visible {
  @apply focus-ring;
}
.btn-link {
  @apply cursor-pointer border-none bg-transparent p-0 text-xs text-accent underline transition-colors duration-fast;
}
.btn-link:hover {
  @apply text-accent-hover;
}

/* —— 检查更新 —— */
.check-update-row {
  @apply flex items-center gap-2;
}
.check-update-msg {
  @apply min-w-20 text-right text-xs whitespace-nowrap text-ink-secondary;
}
/* 有新版：warning 状态色（模板 :class 判定未改动） */
.check-update-msg.has-update {
  @apply font-medium text-warning;
}

/* —— 保存提示 —— */
.save-msg {
  @apply ml-2.5 text-xs text-success;
}
.toast {
  @apply fixed bottom-3.5 right-4.5 z-20 m-0 rounded-chip border border-line bg-surface-elevated px-3 py-1.5 shadow-card;
  animation: save-pop var(--dur-base) var(--ease-out) both;
}

/* —— 快捷键录入框 ——
   固定宽高（非 min-*），保证默认态 / 录制态 / 长组合态三态尺寸完全一致，
   避免点击后行高变化导致整页跳动 */
.hotkey-recorder {
  @apply box-border inline-flex h-10 w-40 cursor-pointer items-center justify-center gap-2.5 rounded-chip border-2 border-accent bg-surface-elevated px-3.5 py-0 outline-none transition-colors duration-base select-none;
  margin-top: 4px;
  /* 同色 inset 描边：抵消蓝色饱和度低于录制橙色带来的「边框偏细」错觉，
     让默认态与录制态感知粗度一致（原设计注释保留） */
  box-shadow: inset 0 0 0 0.5px var(--accent);
}
.hotkey-recorder:hover {
  @apply border-accent-hover;
  background: color-mix(in srgb, var(--accent) 8%, var(--bg-elevated));
  box-shadow: inset 0 0 0 0.5px var(--accent-hover);
}
.hotkey-recorder:focus-visible {
  @apply focus-ring;
}
/* 录制态：warning 表示「正在监听按键」（模板 :class 判定未改动） */
.hotkey-recorder.recording {
  @apply border-warning bg-surface-elevated;
  box-shadow: inset 0 0 0 0.5px var(--warning);
}
.hotkey-recorder.recording .hotkey-display {
  @apply text-warning;
}
.hotkey-display {
  @apply font-mono text-xs font-semibold tracking-wider whitespace-nowrap text-accent;
}
.rec-hint {
  @apply text-xs whitespace-nowrap text-warning;
}

/* —— 只读快捷键徽章（kbd 键帽）—— */
.tab-shortcut-label {
  @apply flex items-center gap-2 text-sm text-ink;
}
.app-shortcut-label {
  @apply min-w-0 flex-auto text-sm leading-relaxed text-ink-muted;
}
.kbd-group {
  @apply inline-flex flex-none flex-nowrap items-center justify-end gap-1.5;
}
.kbd {
  @apply inline-block min-w-[22px] rounded-chip border border-line border-b-2 bg-surface px-2 py-0.5 text-center font-mono text-2xs font-semibold leading-snug whitespace-nowrap text-ink;
}
.kbd-sep {
  @apply text-2xs text-ink-muted select-none;
}

/* —— 状态标签 —— */
.badge {
  @apply rounded-pill bg-line px-2 py-0.5 text-2xs text-ink-muted;
}

/* —— 危险操作区 —— */
.danger-zone {
  @apply mt-4.5 flex justify-center;
}

/* —— 关于页 —— */
.about-card {
  @apply mb-4 flex items-center gap-3.5 rounded-item border border-line bg-surface-elevated p-4;
}
.about-logo {
  @apply h-12 w-12 flex-shrink-0 rounded-chip object-cover;
}
.about-info {
  @apply text-left;
}
.about-name {
  @apply text-lg font-semibold text-ink;
}
.about-ver {
  @apply mt-0.5 text-xs text-ink-muted;
}
.about-desc {
  @apply mb-4 text-sm leading-relaxed text-ink-secondary;
}
.about-desc p {
  @apply my-1;
}
.about-links {
  @apply border-t border-line-light pt-3;
}
.about-link {
  @apply text-accent no-underline transition-colors duration-fast;
}
.about-link:hover {
  @apply underline;
}
.about-diag {
  @apply mt-4 flex flex-wrap items-center gap-2.5 border-t border-line-light pt-3;
}
.about-diag-info {
  @apply flex min-w-0 flex-1 flex-col gap-0.5;
}
.about-diag-title {
  @apply text-sm text-ink;
}
.about-diag-desc {
  @apply text-2xs text-ink-muted;
}
.diag-msg {
  @apply w-full break-all text-2xs text-ink-secondary;
}
.diag-msg-error {
  @apply text-danger;
}
.link-row {
  @apply flex gap-3 py-1.5 text-sm;
}
.link-label {
  @apply min-w-[70px] text-ink-muted;
}
.link-row span:last-child,
.link-row code {
  @apply text-ink-secondary;
}
.link-row code {
  @apply rounded-chip bg-surface-hover px-1.5 py-0.5 text-xs;
}

/* —— 确认弹窗（与 App.vue 的弹窗对齐，保持跨视图一致）——
   <Transition name="fade"> 的名字与类名前缀保持不变 */
/* 遮罩：统一使用插件类 .scrim（底色取 src/style.css 的 --mask 令牌，随主题自适应），
   与 App.vue 的 .detail-mask/.confirm-mask 完全一致。 */
.confirm-mask {
  @apply scrim fixed inset-0 z-50 flex items-center justify-center;
}
.confirm-box {
  @apply flex w-80 flex-col gap-3.5 rounded-panel border border-line bg-surface-elevated p-5 shadow-panel;
}
.confirm-icon {
  @apply flex justify-center text-warning;
}
.confirm-body {
  @apply text-center;
}
.confirm-title {
  @apply mb-1.5 text-md font-semibold text-ink;
}
.confirm-msg {
  @apply text-sm text-ink-secondary;
}
.confirm-actions {
  @apply flex justify-center gap-2.5;
}
.cbtn {
  @apply cursor-pointer rounded-chip border-none px-6 py-2 text-sm transition-colors duration-fast;
}
.cbtn-cancel {
  @apply border border-line bg-surface text-ink-secondary;
}
.cbtn-cancel:hover {
  @apply bg-surface-hover text-ink;
}
.cbtn-ok {
  @apply bg-danger text-white;
}
/* danger 的加深态 token 表未提供，用 color-mix 从 danger token 派生：
   0.85 danger + 0.15 底色 ＝ danger-hover 等效色（与 App.vue 的 .cbtn-ok:hover 写法一致） */
.cbtn-ok:hover {
  background: color-mix(in srgb, var(--danger) 85%, var(--bg));
}

/* —— 动效 ——
   关键帧名字（save-pop / pulse）可能被模板或 JS 引用，保持不变，只重写内容。
   - save-pop 由 .toast 使用，时长/缓动取自 token（--dur-base / --ease-out）
   - pulse 与 tailwind.config.js 的 pulse-soft 同名同形，录制提示改用共享的
     `animate-pulse-soft` 工具类（时长来自 token），故此处保留同名关键帧以防
     其它地方按名字引用 */
@keyframes save-pop {
  from { opacity: 0; transform: translateY(4px); }
  to   { opacity: 1; transform: translateY(0); }
}
@keyframes pulse { 0%,100% { opacity: 1; } 50% { opacity: .5; } }

/* Vue <Transition name="fade"> 生成的类名前缀不能改 */
.fade-enter-active,
.fade-leave-active {
  transition: opacity var(--dur-fast) var(--ease-out);
}
.fade-enter-from,
.fade-leave-to {
  opacity: 0;
}
</style>
