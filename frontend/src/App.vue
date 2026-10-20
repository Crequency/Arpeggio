<script lang="ts" setup>
import { computed, nextTick, onMounted, onUnmounted, provide, ref, watch } from 'vue'
import hljs from 'highlight.js/lib/common'
// 默认使用 github-dark（与深色背景匹配）；浅色模式下在 CSS 里作用域覆盖为 GitHub 浅色调色板。
// 原先用的 github.css 是浅色主题，在深色背景上字符串等 token 几乎不可见。
import 'highlight.js/styles/github-dark.css'
import { t, lang } from './i18n'
import type { Lang } from './i18n'
import {
  ListItems,
  DeleteItem,
  PasteItem,
  PasteText,
  CopyToClipboard,
  TogglePin,
  ToggleFavorite,
  GetContent,
  HideWindow,
  GetSettings,
  RevealInExplorer,
  SaveImageToFile,
  GetFileThumbnail,
  SetNote,
  OpenURL,
} from '../wailsjs/go/main/App'
import { EventsOn, EventsOff, WindowSetAlwaysOnTop } from '../wailsjs/runtime/runtime'
import type { types } from '../wailsjs/go/models'
import Settings from './views/Settings.vue'
import EmojiPicker from './views/EmojiPicker.vue'
import {
  Search,
  Star,
  Settings as SettingsIcon,
  ClipboardList,
  FileText,
  File as FileIcon,
  Image as ImageIcon,
  Link as LinkIcon,
  Code2,
  List,
  Pin,
  Eye,
  Copy,
  Trash2,
  ArrowUp,
  AlertTriangle,
  FolderOpen,
  Download,
  Edit3,
  ExternalLink,
  X,
  Smile,
} from 'lucide-vue-next'

type Item = types.Item
type ItemType = '' | 'text' | 'image' | 'link' | 'code' | 'file'

const view = ref<'main' | 'settings' | 'emoji'>('main')

// Emoji picker component ref:
//   - `cycleCategory(dir)`: called by the global Tab/Shift+Tab handler so
//     those keys switch emoji categories while view==='emoji' (instead of
//     cycling the main filter tabs and leaving emoji view).
//
// Older versions also exposed `spriteReady` to drive a pulse indicator on
// the emoji tab button while a tone-0 sprite was being built in the
// background. Sprites are now pre-bundled WebP imports — there is no
// build phase to wait on — so that flag and the indicator were removed.
const emojiPickerRef = ref<{
  cycleCategory: (dir: 1 | -1) => void
} | null>(null)


// 单输入框 <-> 双 ref 的双向桥。v-model 绑到这个 computed：
//   读：根据当前 view 返回对应 ref 的值（主视图读 keyword，emoji 视图读 emojiKeyword）
//   写：把新值写回对应 ref，另一个 ref 原封不动保留
// 这样用户切 tab 时搜索框会自动显示该 tab 上次的搜索词；在任一 tab 输入都
// 不会影响另一 tab 的搜索状态。
const currentKeyword = computed<string>({
  get: () => (view.value === 'emoji' ? emojiKeyword.value : keyword.value),
  set: (v: string) => {
    if (view.value === 'emoji') emojiKeyword.value = v
    else keyword.value = v
  },
})

const items = ref<Item[]>([])
const total = ref(0)
// 两个搜索词完全独立：
//   keyword       → 主视图（粘贴板内容）的搜索词，驱动后端 ListItems。
//   emojiKeyword  → Emoji 视图的搜索词，只做前端 filter（EmojiPicker 的 `search` prop）。
// 分开存储避免两边互相污染：用户在主视图搜 "cat" 切到 emoji 再搜 "smile"，
// 切回主视图时主列表仍然是 "cat" 的结果，反之亦然。
// 模板里的单一 <input> 通过下面的 `currentKeyword` 计算属性按当前 view
// 自动读写对应的 ref，所以 DOM 层不需要任何双输入框。
const keyword = ref('')
const emojiKeyword = ref('')
const typeFilter = ref<ItemType>('')
const favoriteOnly = ref(false)
const selectedIdx = ref(-1)
// Ctrl/Meta 键状态跟踪（用于窗口失焦时重置）
const ctrlPressed = ref(false)
const detailContent = ref<string>('')
const detailVisible = ref(false)
const detailType = ref<string>('')
// 当前详情条目的原始引用：标题栏渲染 metaParts() 时复用，与列表卡片下方那行元信息保持一致。
// 用 ref<Item> 而不是再加一堆 size/charCount/time 散 ref，避免重复维护。
const detailItem = ref<Item | null>(null)
const loading = ref(false)

// 首屏「音符落下」入场：只在第一轮列表渲染时挂 animate-fade-up + stagger-N。
// 之后的刷新（搜索 / 切分类，refresh 会被反复调用）与滚动加载都不再播放——
// DESIGN.md 第 2 节明确 stagger 仅用于首次渲染列表。420ms ≈ 最长 stagger 延迟
// （120ms）+ 动画时长，播放完就把类摘掉，避免后续新增节点再触发。
const listEnterAnimating = ref(false)
let listEnterPlayed = false
function playListEnter() {
  if (listEnterPlayed) return
  listEnterPlayed = true
  listEnterAnimating.value = true
  window.setTimeout(() => {
    listEnterAnimating.value = false
  }, 420)
}

// 分页
const PAGE_SIZE = 20
const page = ref(1)
const hasMore = computed(() => items.value.length < total.value)
const loadingMore = ref(false)

// 图片缩略图缓存
const imageThumbs = ref<Record<number, string>>({})
// 文件类型的图片缩略图缓存
const fileThumbs = ref<Record<number, string>>({})

// 判断文件名是否为图片
function isImageFile(name: string): boolean {
  return /\.(png|jpe?g|gif|bmp|webp|ico|svg)$/i.test(name)
}

// 回到顶部
const listRef = ref<HTMLElement | null>(null)
const searchRef = ref<HTMLInputElement | null>(null)
const showBackTop = ref(false)

function onListScroll() {
  const el = listRef.value
  if (!el) return
  showBackTop.value = el.scrollTop > 200
  // 滚动到距离底部还剩总高度的 1/4 时触发加载更多（动态阈值）
  const remaining = el.scrollHeight - el.scrollTop - el.clientHeight
  if (remaining < el.scrollHeight / 4 && hasMore.value && !loadingMore.value) {
    loadMore()
  }
}
function scrollToTop() {
  listRef.value?.scrollTo({ top: 0, behavior: 'smooth' })
}

// 让当前选中项滚动到可视区域内。
// 用于键盘 ArrowUp/ArrowDown 切换选中时，避免选中跑出视口。
// 'nearest' 策略：只在不可见时滚动最小距离，已可见则不动，体验最稳。
async function scrollSelectedIntoView() {
  await nextTick()
  const root = listRef.value
  if (!root) return
  const el = root.querySelector<HTMLElement>(`[data-idx="${selectedIdx.value}"]`)
  el?.scrollIntoView({ block: 'nearest' })
}

const typeOptions = computed(() => [
  { key: '' as ItemType | 'fav', label: t('all'), icon: List },
  { key: 'fav' as ItemType | 'fav', label: t('favorite'), icon: Star },
  { key: 'text' as ItemType | 'fav', label: t('text'), icon: FileText },
  { key: 'image' as ItemType | 'fav', label: t('image'), icon: ImageIcon },
  { key: 'file' as ItemType | 'fav', label: t('file'), icon: FileIcon },
  { key: 'link' as ItemType | 'fav', label: t('link'), icon: LinkIcon },
  { key: 'code' as ItemType | 'fav', label: t('code'), icon: Code2 },
])

const typeIconMap: Record<string, any> = {
  text: FileText,
  image: ImageIcon,
  link: LinkIcon,
  code: Code2,
  file: FileIcon,
}

const selected = computed<Item | undefined>(() => items.value[selectedIdx.value])

// 多选状态：存储选中项的 ID（用数组而非 Set，Vue 3 对数组的响应式追踪更精确）
const selectedIds = ref<number[]>([])
const hasMultiSelect = computed(() => selectedIds.value.length > 0)
const selectedItems = computed<Item[]>(() =>
  items.value.filter(it => selectedIds.value.includes(it.id))
)
const selectedCount = computed(() => selectedIds.value.length)
// 状态栏显示的选中数：多选时用 selectedIds 数量，否则 selectedIdx 有效时视为1条
const displaySelectedCount = computed(() =>
  selectedIds.value.length > 0 ? selectedIds.value.length : (selectedIdx.value !== -1 ? 1 : 0)
)

function isSelected(it: Item): boolean {
  return selectedIds.value.includes(it.id)
}

function clearSelection() {
  selectedIds.value = []
}

// 重写 onItemClick 支持多选
// 普通点击：清除多选，只选当前条目
// 注意：Ctrl/Meta+点击由 @click.ctrl / @click.meta 单独处理，但 Vue 仍会触发 @click，
// 所以这里需要检查事件状态，如果按了修饰键就不执行（让 onItemCtrlClick 处理）
function onItemClick(idx: number, it: Item, e?: MouseEvent) {
  // 如果按了 Ctrl 或 Meta 键，跳过（由 onItemCtrlClick 处理）
  if (e && (e.ctrlKey || e.metaKey)) return

  // 普通点击：清除多选状态，再将当前条目加入选择
  clearSelection()
  selectedIds.value = [it.id]

  selectedIdx.value = idx
  if (pasteTrigger.value !== 'single') return
  if (singleClickTimer != null) window.clearTimeout(singleClickTimer)
  singleClickTimer = window.setTimeout(() => {
    singleClickTimer = null
    doPaste(it)
  }, DBLCLICK_THRESHOLD_MS)
}

// Ctrl/Meta + 点击：切换该条目选中状态（支持反选）
// 由模板 @click.ctrl / @click.meta 触发，Vue 内置修饰符最可靠
function onItemCtrlClick(idx: number, it: Item) {
  // 若当前有键盘焦点项（selectedIdx 指向某条目）但它尚未在 selectedIds 中，
  // 先将其补入，避免"首条只有 active 高亮却不在多选集合"的视觉/逻辑不一致。
  if (selectedIdx.value !== -1 && selectedIdx.value !== idx) {
    const focusedItem = items.value[selectedIdx.value]
    if (focusedItem && !selectedIds.value.includes(focusedItem.id)) {
      selectedIds.value = [...selectedIds.value, focusedItem.id]
    }
  }

  if (selectedIds.value.includes(it.id)) {
    selectedIds.value = selectedIds.value.filter(id => id !== it.id)
    // 反选后如果没有其他选中项，清除 active 状态
    if (selectedIds.value.length === 0) {
      selectedIdx.value = -1
      return
    }
    // 如果还有其他选中项，将 selectedIdx 指向最后一个选中项
    const lastSelectedId = selectedIds.value[selectedIds.value.length - 1]
    const lastSelectedIdx = items.value.findIndex(item => item.id === lastSelectedId)
    if (lastSelectedIdx !== -1) {
      selectedIdx.value = lastSelectedIdx
    }
    return
  } else {
    selectedIds.value = [...selectedIds.value, it.id]
  }
  selectedIdx.value = idx
}
async function refresh(opts?: { silent?: boolean }) {
  // silent=true：切 filter / 切 keyword 等"原地替换"场景，不显示 loading 占位，
  // 避免列表瞬间清空再填回造成的视觉抖动。
  // 默认 false：初次加载、增删改后刷新——这些场景需要明确反馈。
  const silent = opts?.silent === true
  if (!silent) loading.value = true
  page.value = 1
  try {
    const isFav = typeFilter.value === ('fav' as any)
    const r = await ListItems({
      keyword: keyword.value,
      type: isFav ? '' : typeFilter.value,
      favorite: isFav,
      page: 1,
      pageSize: PAGE_SIZE,
    } as any)
    items.value = (r?.items || []) as Item[]
    total.value = r?.total || 0
    if (selectedIdx.value >= items.value.length) selectedIdx.value = -1
    loadThumbs(items.value)
    // 首次加载播放一次入场（之后 refresh 里 listEnterPlayed 已置位，不再播放）
    playListEnter()
  } finally {
    if (!silent) loading.value = false
  }
}

// 点击搜索框右侧 X：清空「当前视图」的关键字并保持焦点。
// - 主视图：清空 keyword 并刷新列表
// - Emoji 视图：清空 emojiKeyword（EmojiPicker 通过 prop 自动重建，不需后端调用）
function clearKeyword() {
  if (view.value === 'emoji') {
    if (!emojiKeyword.value) return
    emojiKeyword.value = ''
  } else {
    if (!keyword.value) return
    keyword.value = ''
    refresh({ silent: true })
  }
  searchRef.value?.focus()
}

// IME 组合输入状态。中文/日文/韩文等 IME 在拼音→候选→上屏的过程中，
// 浏览器会在每次按键触发 `input` 事件，但 Vue 的 v-model 默认在 IME
// composition 期间不更新绑定值（避免脏数据）。如果不区分 composing，
// 模板里 `@input="refresh(...)"` 会用旧的（空）keyword 反复发起搜索，
// 而 compositionend 时不一定再触发 input —— 最终用户输入的中文搜索词
// 一次都不会真正命中。
//
// 处理：
//   - compositionstart → 标记正在组合，input 阶段跳过 refresh
//   - compositionend  → 解除标记，并手动同步 v-model 与触发一次 refresh
//     （compositionend 在 Chromium 下 input 事件之前触发，需要主动读 DOM 值）
const isComposingSearch = ref(false)
const isComposingGlobal = ref(false)
let lastCompositionEndTime = 0
function onSearchCompositionStart() {
  isComposingSearch.value = true
}
function onSearchCompositionEnd(e: CompositionEvent) {
  isComposingSearch.value = false
  // 主动把 IME 上屏的最终值同步到 v-model 并触发一次搜索。
  // 不依赖紧随其后的 input 事件 —— 不同浏览器/IME 时序不一致，
  // 主动同步能确保最终一次搜索一定执行。
  const el = e.target as HTMLInputElement | null
  if (el) {
    // 写到当前视图对应的 ref（currentKeyword 是桥）
    if (currentKeyword.value !== el.value) currentKeyword.value = el.value
  }
  // Emoji 视图的搜索是纯前端 filter，EmojiPicker 已经通过 prop 响应变化，
  // 不需要调用后端 refresh（后端 ListItems 和 emoji 无关）。
  if (view.value !== 'emoji') refresh({ silent: true })
}
function onSearchInput() {
  // composing 中的 input 事件直接丢弃 —— v-model 此时也不会更新值，
  // 跑 refresh 只会用空 keyword 反复扫库。
  if (isComposingSearch.value) return
  // Emoji 视图下 v-model 已把新值写进 emojiKeyword，EmojiPicker 响应式重算，
  // 无需触发剪贴板列表刷新。
  if (view.value === 'emoji') return
  refresh({ silent: true })
}

async function loadMore() {
  if (loadingMore.value || !hasMore.value) return
  loadingMore.value = true
  try {
    const nextPage = page.value + 1
    const isFav = typeFilter.value === ('fav' as any)
    const r = await ListItems({
      keyword: keyword.value,
      type: isFav ? '' : typeFilter.value,
      favorite: isFav,
      page: nextPage,
      pageSize: PAGE_SIZE,
    } as any)
    const newItems = (r?.items || []) as Item[]
    items.value.push(...newItems)
    page.value = nextPage
    loadThumbs(newItems)
  } finally {
    loadingMore.value = false
  }
}

function loadThumbs(list: Item[]) {
  for (const it of list) {
    if (it.type === 'image' && !imageThumbs.value[it.id]) {
      loadThumb(it.id)
    }
    if (it.type === 'file' && !fileThumbs.value[it.id]) {
      const names = (it.preview || '').split('\n')
      if (names.length === 1 && isImageFile(names[0])) {
        loadFileThumb(it.id)
      }
    }
  }
}

async function loadThumb(id: number) {
  try {
    const b64 = await GetContent(id)
    imageThumbs.value[id] = `data:image/png;base64,${b64}`
  } catch { /* ignore */ }
}

async function loadFileThumb(id: number) {
  try {
    const b64 = await GetFileThumbnail(id)
    if (b64) fileThumbs.value[id] = `data:image/png;base64,${b64}`
  } catch { /* ignore */ }
}

// base64 → UTF-8 字符串（支持中文）
function b64ToUtf8(b64: string): string {
  const bytes = Uint8Array.from(atob(b64), c => c.charCodeAt(0))
  return new TextDecoder('utf-8').decode(bytes)
}

// HTML 转义。用于非代码场景的纯文本展示防御。
function escapeHtml(s: string): string {
  return s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;')
}

/**
 * 通用代码高亮：基于 highlight.js。
 * - 若上层指定了 language（来自后端 internal/lang.Detect 的检测结果），走精确 highlight，
 *   保证详情面板与列表展示同一种语言；
 * - 否则退化为 highlightAuto 自动识别。
 * 仅引入 lib/common（覆盖 ~35 种主流语言，体积约 80KB），主题用 GitHub 浅色。
 * 高亮失败兜底为转义后的纯文本，永远不会破坏 DOM。
 */
function highlightCode(src: string, lang?: string): string {
  try {
    if (lang && hljs.getLanguage(lang)) {
      return hljs.highlight(src, { language: lang, ignoreIllegals: true }).value
    }
    return hljs.highlightAuto(src).value
  } catch {
    return escapeHtml(src)
  }
}

// 详情类型
const detailIsImage = ref(false)
// 详情面板当前条目的语言（由 showDetail 设置；为 hljs 已知语言时强制按其高亮，
// 与列表的 metaParts 显示保持一致；其它语言由 highlightCode 自动检测兜底）。
const detailLanguage = ref<string>('')

async function showDetail(it: Item) {
  detailType.value = it.type
  detailLanguage.value = it.language || ''
  detailItem.value = it
  try {
    // 图片类型：应用内预览
    if (it.type === 'image') {
      const b64 = await GetContent(it.id)
      detailContent.value = `data:image/png;base64,${b64}`
      detailIsImage.value = true
      detailVisible.value = true
      return
    }
    // 文件类型：单个图片文件，应用内预览
    if (it.type === 'file') {
      const names = (it.preview || '').split('\n')
      if (names.length === 1 && isImageFile(names[0])) {
        const b64 = await GetFileThumbnail(it.id)
        if (b64) {
          detailContent.value = `data:image/png;base64,${b64}`
          detailIsImage.value = true
          detailVisible.value = true
          return
        }
      }
    }
    // 其他：文本预览
    const b64 = await GetContent(it.id)
    detailContent.value = b64ToUtf8(b64)
    detailIsImage.value = false
    detailVisible.value = true
  } catch (e) {
    console.error(e)
  }
}

async function doPaste(it: Item) {
  try {
    console.log('[paste] trigger=', pasteTrigger.value, 'id=', it.id)
    await PasteItem(it.id)
  } catch (e) {
    console.error('[paste] PasteItem failed', e)
  }
}
async function doCopy(it: Item) { await CopyToClipboard(it.id) }

// 粘贴触发方式：'single' 单击立即粘贴 | 'double' 双击粘贴（默认，单击仅选中）
const pasteTrigger = ref<'single' | 'double'>('double')
// 呼出快捷键配置（从设置同步），用于前端拦截防止字符写入搜索框
const hotkeyKey = ref('`')
const hotkeyModifiers = ref<string[]>(['alt'])
// 是否启用 Alt+1..6 全局/应用内切分类热键。后端配置同名字段镜像，关闭后两端一并生效。
const tabHotkeysEnabled = ref(true)
// Emoji 功能总开关（默认开启）。
//   关闭：emoji tab、emoji 视图都隐藏；EmojiPicker 组件被 v-if 卸载，
//        随 GC 回收数据结构（emoji-mart-data ~3MB JSON、orderedEmojis 数组、
//        skinsMap 等）。注意：sprite WebP 资源由 Vite 作为静态资产导入，
//        浏览器/WebView 全局缓存命中持续，关掉组件并不会释放它们。
//   开启：组件重新挂载，sprite WebP 已在缓存中（首次后是即时命中），
//        渲染开销退化为一次 emoji-mart-data 的动态 import + map 构建，
//        ~50ms 即可第一帧出图。
// 通过 emojiMounted（防抖派生）控制实际挂载，避免快速反复 toggle 时
// 反复触发 mount/unmount → 刚开始构建 tone 0 又被打断。
const emojiEnabled = ref(true)
const emojiMounted = ref(true)
let emojiMountDebounceTimer: number | null = null
const EMOJI_MOUNT_DEBOUNCE_MS = 300
// 是否启用扩展 Emoji（显示物品/旗帜分类 + 肤色按钮）。设置变更时由 loadSettings 同步过来，
// EmojiPicker 通过 prop 接收，决定 visibleCategories 是否过滤 objects/flags
// 以及是否渲染肤色按钮。所有 sprite 资源都已是预打包 WebP，切换 prop 不
// 触发任何异步构建/下载。
const extendedEmoji = ref(false)
// 单击模式下的延时触发器：区分单击/双击（双击时取消单击的 doPaste）
let singleClickTimer: number | null = null
const DBLCLICK_THRESHOLD_MS = 250
// 空格键的"延迟单击"定时器：第一次空格延迟打开预览；阈值内又一次 → 升级为双击专属操作。
// 与 singleClickTimer 同范式，但通道独立（鼠标点条目 / 键盘按空格 互不影响）。
// 阈值取 200ms（< 鼠标 250ms）：键盘连按比鼠标快，留出舒适的双击窗口同时控制单击预览的延迟感。
let spacePreviewTimer: number | null = null
const SPACE_DBLCLICK_THRESHOLD_MS = 200

function onItemDblClick(it: Item) {
  // 取消单击模式下排队的 doPaste，避免双重触发
  if (singleClickTimer != null) {
    window.clearTimeout(singleClickTimer)
    singleClickTimer = null
  }
  // 双击粘贴时清除多选状态
  clearSelection()
  doPaste(it)
}

// 自定义确认弹窗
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

// 提示弹窗（只有确定按钮，无取消）
const alertVisible = ref(false)
const alertMsg = ref('')
let alertResolve: (() => void) | null = null

function showAlert(msg: string): Promise<void> {
  alertMsg.value = msg
  alertVisible.value = true
  return new Promise(resolve => { alertResolve = resolve })
}
function onAlertOk() { alertVisible.value = false; alertResolve?.() }

async function doDelete(it?: Item) {
  // 批量删除：如果有选中多项，使用选中的列表
  const itemsToDelete = (selectedIds.value.length > 0)
    ? selectedItems.value
    : (it ? [it] : [])

  if (itemsToDelete.length === 0) return

  // 检查是否有收藏项
  const hasFavorite = itemsToDelete.some(item => item.favorite)
  if (hasFavorite) {
    await showAlert(t('deleteFavoriteTip'))
    return
  }

  // 确认对话框：单条显示原消息，多条显示条数
  const msg = itemsToDelete.length === 1
    ? t('confirmDelete')
    : t('confirmDeleteMulti', { n: itemsToDelete.length })
  const ok = await showConfirm(msg)
  if (!ok) return

  // 执行删除
  for (const item of itemsToDelete) {
    await DeleteItem(item.id)
    delete imageThumbs.value[item.id]
  }

  // 清除多选状态
  clearSelection()
  await refresh()
}
async function doTogglePin(it: Item) { await TogglePin(it.id, !it.pinned); await refresh() }
async function doToggleFav(it: Item) { await ToggleFavorite(it.id, !it.favorite); await refresh() }

// 按内容类型的专属操作：链接 → 浏览器打开；文件 → 资源管理器；图片 → 保存
async function doOpenUrl(it: Item) {
  try {
    const b64 = await GetContent(it.id)
    const url = b64ToUtf8(b64).trim()
    if (url) await OpenURL(url)
  } catch (e) { console.error(e) }
}
async function doRevealFile(it: Item) {
  try {
    const b64 = await GetContent(it.id)
    const paths = b64ToUtf8(b64).split('\n')
    if (paths[0]) await RevealInExplorer(paths[0])
  } catch (e) { console.error(e) }
}
async function doSaveImage(it: Item) {
  // 见 suppressBlurHide 的注释：期间禁用自动隐藏，避免主面板被 orderOut
  // 导致依附其上的 NSSavePanel sheet 被一起隐藏。
  suppressBlurHide.value++
  try { await SaveImageToFile(it.id) }
  catch (e) { console.error(e) }
  finally { suppressBlurHide.value-- }
}

// 按内容类型分发"专属操作"：双击空格的目标动作。
//   image → 保存（弹系统对话框）
//   file  → 在资源管理器/Finder 中显示
//   link  → 浏览器打开
//   其它  → 无事发生（不报错、不弹提示，与设计预期一致）
function runPrimaryAction(it: Item) {
  switch (it.type) {
    case 'image': doSaveImage(it); break
    case 'file':  doRevealFile(it); break
    case 'link':  doOpenUrl(it); break
    // text / code 等：无专属动作，按需求"无事发生"
  }
}

// 是否存在双击专属动作。无则空格走"零延迟 toggle"快路径，
// 避免给 text/code 这些没有目的地的类型平白塞 150ms 卡顿。
function hasPrimaryAction(it: Item): boolean {
  return it.type === 'image' || it.type === 'file' || it.type === 'link'
}

// 备注弹窗
const noteVisible = ref(false)
const noteText = ref('')
const noteItem = ref<Item | null>(null)

function showNoteDialog(it: Item) {
  noteItem.value = it
  noteText.value = it.note || ''
  noteVisible.value = true
}
async function onNoteOk() {
  if (noteItem.value) {
    await SetNote(noteItem.value.id, noteText.value.trim())
    await refresh()
  }
  noteVisible.value = false
}
function onNoteCancel() { noteVisible.value = false }

// 右键菜单
const ctxMenu = ref<{ visible: boolean; x: number; y: number; item: Item | null }>({
  visible: false, x: 0, y: 0, item: null
})

function onItemContextMenu(e: MouseEvent, it: Item, idx: number) {
  e.preventDefault()
  // macOS 上 Ctrl+click 被系统映射为右键（会派发 contextmenu），但用户意图是
  // 多选（由 @click.ctrl 处理）。这里跳过右键菜单，避免干扰多选操作。
  const isMac = navigator.platform.toUpperCase().includes('MAC') || navigator.userAgent.includes('Mac')
  if (isMac && e.ctrlKey) return

  selectedIdx.value = idx
  // 普通右键：
  //   - 如果条目已在多选集合中，保持多选状态
  //   - 如果条目不在多选集合中，清除多选只选当前条目
  if (!selectedIds.value.includes(it.id)) {
    clearSelection()
    selectedIds.value = [it.id]
  }
  ctxMenu.value = { visible: true, x: e.clientX, y: e.clientY, item: it }
  nextTick(adjustMenuPosition)
}

// Ctrl/Meta + 右键：切换该条目的选中状态，不清空已有选择
// 由模板 @contextmenu.ctrl / @contextmenu.meta 触发
function onItemContextMenuCtrl(e: MouseEvent, it: Item, idx: number) {
  e.preventDefault()
  // macOS 上 Ctrl+click 被系统映射为右键，会触发 @contextmenu.ctrl，
  // 但用户意图是多选（由 @click.ctrl 处理）。跳过避免干扰多选操作。
  const isMac = navigator.platform.toUpperCase().includes('MAC') || navigator.userAgent.includes('Mac')
  if (isMac && e.ctrlKey) return
  selectedIdx.value = idx
  if (selectedIds.value.includes(it.id)) {
    selectedIds.value = selectedIds.value.filter(id => id !== it.id)
  } else {
    selectedIds.value = [...selectedIds.value, it.id]
  }
  ctxMenu.value = { visible: true, x: e.clientX, y: e.clientY, item: it }
  nextTick(adjustMenuPosition)
}
function closeCtxMenu() { ctxMenu.value.visible = false }

// 菜单定位：先按点击位置放置，nextTick 里根据实际渲染尺寸再做边界修正
const ctxMenuEl = ref<HTMLElement | null>(null)
const ctxMenuStyle = computed(() => ({
  left: ctxMenu.value.x + 'px',
  top: ctxMenu.value.y + 'px',
}))
function adjustMenuPosition() {
  if (!ctxMenuEl.value) return
  const rect = ctxMenuEl.value.getBoundingClientRect()
  let { x, y } = ctxMenu.value
  let changed = false
  if (x + rect.width > window.innerWidth)  { x = Math.max(4, window.innerWidth - rect.width - 4); changed = true }
  if (y + rect.height > window.innerHeight) { y = Math.max(4, window.innerHeight - rect.height - 4); changed = true }
  if (x < 0) { x = 4; changed = true }
  if (y < 0) { y = 4; changed = true }
  if (changed) ctxMenu.value = { ...ctxMenu.value, x, y }
}

async function ctxCopy() { if (ctxMenu.value.item) await doCopy(ctxMenu.value.item); closeCtxMenu() }
async function ctxPaste() { if (ctxMenu.value.item) await doPaste(ctxMenu.value.item); closeCtxMenu() }
async function ctxFav() { if (ctxMenu.value.item) await doToggleFav(ctxMenu.value.item); closeCtxMenu() }
async function ctxPin() { if (ctxMenu.value.item) await doTogglePin(ctxMenu.value.item); closeCtxMenu() }
async function ctxDelete() {
  if (selectedIds.value.length > 0) {
    await doDelete()
  } else if (ctxMenu.value.item) {
    await doDelete(ctxMenu.value.item)
  }
  closeCtxMenu()
}
async function ctxDetail() { if (ctxMenu.value.item) await showDetail(ctxMenu.value.item); closeCtxMenu() }
function ctxNote() { if (ctxMenu.value.item) showNoteDialog(ctxMenu.value.item); closeCtxMenu() }
async function ctxReveal() { if (ctxMenu.value.item) await doRevealFile(ctxMenu.value.item); closeCtxMenu() }
async function ctxSaveImage() { if (ctxMenu.value.item) await doSaveImage(ctxMenu.value.item); closeCtxMenu() }
async function ctxOpenInBrowser() { if (ctxMenu.value.item) await doOpenUrl(ctxMenu.value.item); closeCtxMenu() }

// 主题
const theme = ref<'dark' | 'light'>('dark')

// 窗口置顶
const alwaysOnTop = ref(false)

// 原生系统对话框（NSSavePanel / OpenFileDialog 等）会抢走 WebView 焦点，
// 此时必须**临时**禁用 onWindowBlur 的自动隐藏，否则：
//   1. 点"保存图片"→ 后端调 Wails SaveFileDialog（beginSheetModalForWindow 附着主窗口）
//   2. WebView 失焦 → onWindowBlur 150ms 后 HideWindow() → orderOut 主面板
//   3. sheet 依附的 window 被 orderOut，save 对话框跟着一起不可见
//      ——用户看到的现象就是"点了保存没反应 / 什么都没发生"。
// 用 counter 而非 bool，允许多个异步原生对话框嵌套（虽然当前只有一个）。
const suppressBlurHide = ref(0)

// 提供给子组件（如 Settings.vue）使用：某些后端调用会副作用性地把其它
// 进程（例如「系统设置」）拉到前台，导致主面板失去 key window 状态进而
// 被 onWindowBlur 自动 HideWindow。子组件在已知会触发此类副作用的操作
// 前后用 withSuppressBlur 包一下，可以保护主面板不被自动隐藏。
function withSuppressBlur<T>(fn: () => T | Promise<T>, ms = 800): Promise<T> {
  suppressBlurHide.value++
  const release = () => {
    setTimeout(() => { suppressBlurHide.value = Math.max(0, suppressBlurHide.value - 1) }, ms)
  }
  try {
    const r = fn()
    if (r instanceof Promise) {
      return r.finally(release)
    }
    release()
    return Promise.resolve(r)
  } catch (e) {
    release()
    return Promise.reject(e)
  }
}
provide('suppressBlurHide', { withSuppressBlur })

function toggleAlwaysOnTop() {
  alwaysOnTop.value = !alwaysOnTop.value
  WindowSetAlwaysOnTop(alwaysOnTop.value)
}

// 同步 WebView2 底层背景色：
// Windows WebView2 在非透明模式下，自身底色默认白色。窗口拉伸/缩放时 WebView
// 尚未重绘的新增区域会短暂露出该底色——暗色主题下表现为白边。
// 通过设置 document.documentElement.style.backgroundColor 为当前主题的 --bg 值，
// 让 WebView2 把这个颜色作为底色，拉伸时就不会闪白/闪黑。
// 此方法不依赖 Wails 的 BackgroundColour，运行中切换主题也能即时跟随。
function syncWebViewBg() {
  const bg = getComputedStyle(document.documentElement).getPropertyValue('--bg').trim()
  document.documentElement.style.backgroundColor = bg
  document.body.style.backgroundColor = bg
}

function applyTheme(t: string) {
  theme.value = (t === 'light') ? 'light' : 'dark'
  document.documentElement.setAttribute('data-theme', theme.value)
  // 主题切换后立刻同步 WebView 底色
  syncWebViewBg()
}

async function loadSettings() {
  try {
    const s: any = await GetSettings()
    applyTheme(s?.theme || 'dark')
    if (s?.language) lang.value = s.language as Lang
    pasteTrigger.value = (s?.pasteTrigger === 'single' ? 'single' : 'double')
    if (s?.hotkeyKey) hotkeyKey.value = s.hotkeyKey
    if (Array.isArray(s?.hotkeyModifiers)) hotkeyModifiers.value = s.hotkeyModifiers
    tabHotkeysEnabled.value = s?.tabHotkeysEnabled !== false // 缺失/旧配置默认 true
    emojiEnabled.value = s?.emojiEnabled !== false           // 缺失/旧配置默认 true
    extendedEmoji.value = !!s?.extendedEmoji
    return s
  } catch { return null }
}

// emojiEnabled → emojiMounted 的防抖桥：
//   - 关闭：立即把 view 切回 main（避免停留在已隐藏的 emoji 视图），
//          并立刻卸载组件以尽快回收 emoji-mart-data 的 ~3MB JSON 与
//          组件内部数据结构（ESC 出去等场景，关掉就是为了省内存，
//          没理由再 debounce 延迟）。sprite WebP 是静态资产，由浏览器
//          缓存层管理，组件卸载本身不影响其驻留。
//   - 开启：300ms 防抖才挂载——避免用户在设置面板快速 off→on→off→on 时
//          反复 mount/unmount 触发 emoji-mart-data 的反复动态 import。
watch(emojiEnabled, (v) => {
  if (emojiMountDebounceTimer != null) {
    window.clearTimeout(emojiMountDebounceTimer)
    emojiMountDebounceTimer = null
  }
  if (!v) {
    if (view.value === 'emoji') view.value = 'main'
    emojiMounted.value = false
    return
  }
  emojiMountDebounceTimer = window.setTimeout(() => {
    emojiMountDebounceTimer = null
    if (emojiEnabled.value) emojiMounted.value = true
  }, EMOJI_MOUNT_DEBOUNCE_MS)
})

// 窗口激活时：根据设置回到顶部 / 切换至全部分组
// 注意：用 visibilitychange 而不是 focus 事件——因为在 WebView2 里
// 拖动窗口（drag-region）会触发 blur/focus 但不会改 visibilityState，
// 只有 HideWindow + ShowWindow 才会让 document 从 hidden 变 visible。
// 这样拖窗口时不会误重置筛选/滚动位置。
async function onWindowShow() {
  // 清空搜索栏对所有视图生效（主视图 + emoji 视图共用同一个搜索框），
  // 所以放在 view === 'main' 守卫之前。
  const s: any = await GetSettings()
  let hadKeyword = false
  if (s?.clearSearchOnShow) {
    hadKeyword = keyword.value !== ''
    keyword.value = ''
    emojiKeyword.value = ''
  }
  // "激活时切换至全部分组"也应覆盖 emoji tab：用户期望激活后回到主列表的
  // "全部"分组，而不是停留在 emoji 视图。
  if (s?.resetFilterOnShow && view.value !== 'main') {
    view.value = 'main'
  }
  if (view.value !== 'main') {
    searchRef.value?.focus()
    return
  }
  // 若本次激活是由 Alt+`/Alt+1..6 触发的 → 用户明确指定了分类，
  // "激活时切换至全部分组 / 回到顶部"应该让位给用户的指定，避免反向覆盖。
  if (Date.now() < suppressActivateUntil) {
    searchRef.value?.focus()
    return
  }
  if (!s) return
  let needRefresh = hadKeyword
  if (s.resetFilterOnShow && typeFilter.value !== '') {
    typeFilter.value = ''
    needRefresh = true
  }
  if (needRefresh) await refresh({ silent: true })
  if (s.scrollTopOnShow) {
    selectedIdx.value = 0
    // 先滚动到顶部
    listRef.value?.scrollTo({ top: 0 })
    // 清除多选状态，仅用 selectedIdx 表示键盘焦点，不写入 selectedIds
    clearSelection()
  } else {
    // 不回到顶部时，保留上次的选中状态：
    // 上次有选中 → 继续保留；上次没选中 → 维持无选中
  }
  // 聚焦搜索框
  searchRef.value?.focus()
}

// 由 'tab:switch' 事件设置：Date.now() < 此值 时跳过激活副作用。
// 用时间戳而非布尔，是为了应对一次激活触发多次 onWindowShow 的情况
// （后端 EventsEmit window:show + 浏览器原生 visibilitychange）。
let suppressActivateUntil = 0

function onVisibilityChange() {
  if (document.visibilityState === 'visible') {
    onWindowShow()
  } else {
    // 窗口隐藏时退出设置，下次显示直接回到主列表
    if (view.value === 'settings') view.value = 'main'
  }
}

// 当前筛选 tab 的索引（用于 Tab/左右键切换）
const filterIdx = computed(() => typeOptions.value.findIndex(o => o.key === typeFilter.value))

function switchFilter(dir: number) {
  const opts = typeOptions.value
  const newIdx = (filterIdx.value + dir + opts.length) % opts.length
  typeFilter.value = opts[newIdx].key as any
  refresh({ silent: true })
}

// Alt+1..6 → 对应分类（收藏/文本/图片/文件/链接/代码）
// 索引与 typeOptions 中的顺序一致：0=全部, 1=收藏, 2=文本, 3=图片, 4=文件, 5=链接, 6=代码
// 与 onWindowShow 中"typeFilter 没变就不 refresh"的逻辑保持一致 ——
// 否则用户在已选中的分类上重复按 Alt+N 会触发无意义的 loading 闪烁。
function switchFilterByIndex(idx: number) {
  const opts = typeOptions.value
  if (idx < 0 || idx >= opts.length) return
  const next = opts[idx].key as any
  if (typeFilter.value === next) return // 已在此分类，无需重拉
  typeFilter.value = next
  refresh({ silent: true })
}

function onKeyDown(e: KeyboardEvent) {
  // 呼出快捷键拦截：窗口激活时按下与呼出相同的快捷键 → 隐藏窗口。
  // 必须放在最顶部：阻止字符（如 `）写入搜索框，并直接隐藏，不走后续逻辑。
  // 匹配规则：key 忽略大小写，modifiers 全部命中。
  if (!e.isComposing && !isComposingGlobal.value) {
    const mods = hotkeyModifiers.value.map(m => m.toLowerCase())
    const keyMatch = e.key.toLowerCase() === hotkeyKey.value.toLowerCase()
    const altMatch  = mods.includes('alt')   ? e.altKey   : !e.altKey
    const ctrlMatch = mods.includes('ctrl')  ? e.ctrlKey  : !e.ctrlKey
    const metaMatch = mods.includes('meta') || mods.includes('cmd') ? e.metaKey : !e.metaKey
    const shiftMatch = mods.includes('shift') ? e.shiftKey : !e.shiftKey
    if (keyMatch && altMatch && ctrlMatch && metaMatch && shiftMatch) {
      e.preventDefault()
      e.stopPropagation()
      HideWindow()
      return
    }
  }

  // 确认弹窗显示期间：仅响应 Enter（确认）/ Esc（取消），其它键一律拦截，
  // 避免：按 Enter 既弹框又触发 doPaste；按 Backspace 在弹框开启时再次触发 doDelete
  // 造成弹框叠压；按空格触发预览/专属操作等。
  // 放在函数最顶部、早于任何分支——包括 view !== 'main' 的设置界面返回逻辑。
  if (confirmVisible.value) {
    if (e.key === 'Enter') {
      e.preventDefault(); e.stopPropagation()
      onConfirmOk()
    } else if (e.key === 'Escape') {
      e.preventDefault(); e.stopPropagation()
      onConfirmCancel()
    } else {
      // 吞掉其它所有键，防止冒到默认处理（如 Backspace 再次弹一个新确认框）
      e.preventDefault(); e.stopPropagation()
    }
    return
  }

  // 提示弹窗显示期间：Enter / Esc 关闭，其它键拦截
  if (alertVisible.value) {
    if (e.key === 'Enter' || e.key === 'Escape') {
      e.preventDefault(); e.stopPropagation()
      onAlertOk()
    } else {
      e.preventDefault(); e.stopPropagation()
    }
    return
  }

  // 设置界面 / Emoji 界面：Esc 退出回到主列表
  if (view.value !== 'main') {
    if (e.key === 'Escape') {
      e.preventDefault()
      view.value = 'main'
      return
    }
    // Emoji 视图下 Tab/Shift+Tab 切换 emoji 分类（循环，不跳主 tab）。
    // 阻止浏览器默认焦点跳转行为，避免把焦点带离搜索框、造成"再按就无效"。
    if (view.value === 'emoji' && e.key === 'Tab') {
      e.preventDefault()
      emojiPickerRef.value?.cycleCategory(e.shiftKey ? -1 : 1)
      return
    }
    return
  }

  // 数字键切换分类 tab（应用内）
  // macOS：Cmd+1..6；Windows/Linux：Alt+1..6
  // 与后端 app.go registerHotkey() 的平台判断保持一致。
  // 受 tabHotkeysEnabled 开关控制：关掉后应用内也不再拦截，与全局热键行为一致。
  const isMacPlatform = navigator.platform.toUpperCase().includes('MAC') || navigator.userAgent.includes('Mac')
  const tabKeyPressed = isMacPlatform
    ? (e.metaKey && !e.ctrlKey && !e.altKey)
    : (e.altKey && !e.ctrlKey && !e.metaKey)
  if (tabHotkeysEnabled.value && tabKeyPressed && !e.isComposing && !isComposingGlobal.value && (lastCompositionEndTime === 0 || Date.now() - lastCompositionEndTime > 200)) {
    if (/^[1-6]$/.test(e.key)) {
      const n = parseInt(e.key, 10)
      if (n < typeOptions.value.length) {
        e.preventDefault()
        switchFilterByIndex(n)
        return
      }
    }
    // Alt+Space 兜底（仅 Windows 场景需要，跨平台代码无副作用）：
    // 真正的根因在 Win32 消息层 —— 全局热键消费 Alt 后窗口侧菜单激活态没被清，
    // 后续按 Space 会被 OS 派发为 WM_SYSCOMMAND(SC_KEYMENU) 弹出系统菜单。
    // 主修复在 internal/window/sysmenu_windows.go（子类化拦截 SC_KEYMENU）。
    // 这里保留 JS 兜底用于覆盖窗口子类化尚未装上的极短启动窗口期，
    // 命中时退化为预览动作。
    if (e.key === ' ') {
      e.preventDefault()
      if (selected.value) {
        if (detailVisible.value) detailVisible.value = false
        else showDetail(selected.value)
      }
      return
    }
  }

  // 搜索框获焦时不拦截左右键
  const targetEl = e.target as HTMLElement | null
  const inSearch = targetEl?.tagName === 'INPUT'
  // 搜索框已有输入内容时（如用户正在搜"foo bar"），空格应作为普通字符输入，
  // 不触发预览；仅当搜索框为空时才把空格升级为"预览"快捷键。
  // 背景：窗口唤起时焦点默认在搜索框，若无此判断则空格会被直接吞成预览动作，
  // 用户无法在搜索时输入空格。
  const searchHasValue = inSearch && !!(targetEl as HTMLInputElement | null)?.value

  if (e.key === 'Tab') {
    e.preventDefault()
    switchFilter(e.shiftKey ? -1 : 1)
  } else if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
    // 左右键：切换 filter tab。
    // 历史版本曾用 !inSearch 限制——焦点在搜索框时退化为光标移动；
    // 但搜索框是默认获焦点，导致用户冷启动后按左右键完全无反应（必须先用
    // 鼠标点窗口移走焦点才行）。改为：搜索框为空时一律切 tab；搜索框
    // 有内容时才让左右键作为光标移动（用户正在编辑，更需要光标控制）。
    if (inSearch && searchHasValue) return
    e.preventDefault()
    switchFilter(e.key === 'ArrowLeft' ? -1 : 1)
  } else if (e.key === 'ArrowDown') {
    selectedIdx.value = Math.min(selectedIdx.value + 1, items.value.length - 1)
    e.preventDefault()
    scrollSelectedIntoView()
  } else if (e.key === 'ArrowUp') {
    selectedIdx.value = Math.max(selectedIdx.value - 1, 0)
    e.preventDefault()
    scrollSelectedIntoView()
  } else if (e.key === ' ' && !searchHasValue && selected.value) {
    // 空格键：单击预览 / 双击执行类型专属操作。
    //   - 单击：toggle 详情面板（夹在"选择"与"粘贴"之间的轻量查看动作）
    //   - 双击（200ms 内连按两次）：按 selected.type 分发到专属操作
    //       image → 保存图片 / file → 资源管理器中显示 / link → 浏览器打开
    //       其它类型无事发生
    //   - 焦点在搜索框时整段 if 不命中（让空格作为搜索词输入）
    //   - preventDefault 避免触发页面滚动
    //
    // 实现策略：延迟单击 + 双击抢占（与鼠标 onItemClick 同范式）。
    // 第一次空格不立刻打开预览，先 setTimeout 200ms；若期间又来一次空格，
    // 取消 pending 的预览、改执行专属动作。
    //
    // e.repeat 过滤：长按空格时 OS 自动重复的 keydown 间隔通常 30~50ms，
    // 小于 200ms 阈值，会被误判为"双击"。直接丢掉自动重复事件即可。
    e.preventDefault()
    if (e.repeat) return
    const it = selected.value
    if (!hasPrimaryAction(it)) {
      // 无专属动作的类型（text/code 等）：不进双击窗口，立即 toggle 预览，零延迟。
      detailVisible.value ? (detailVisible.value = false) : showDetail(it)
    } else if (spacePreviewTimer != null) {
      // 第二次空格 → 双击命中
      window.clearTimeout(spacePreviewTimer)
      spacePreviewTimer = null
      runPrimaryAction(it)
    } else if (detailVisible.value) {
      // 详情已开 → 任意单击空格直接关闭（不进双击窗口，避免"关了又被双击重开"歧义）
      detailVisible.value = false
    } else {
      // 第一次空格 → 延迟开预览，等待可能的第二次
      spacePreviewTimer = window.setTimeout(() => {
        spacePreviewTimer = null
        showDetail(it)
      }, SPACE_DBLCLICK_THRESHOLD_MS)
    }
  } else if (e.key === 'Enter' && selected.value && !e.isComposing && !isComposingGlobal.value && (lastCompositionEndTime === 0 || Date.now() - lastCompositionEndTime > 200)) {
    // 输入法正在组合时，Enter 只应确认输入法候选词，不应触发 Arpeggio 的粘贴/执行动作。
    // 三重保险：
    //   1. e.isComposing（浏览器原生标志，某些输入法不可靠）
    //   2. isComposingGlobal（ref 追踪，compositionstart/end 时更新）
    //   3. lastCompositionEndTime（时间戳，compositionend 后 200ms 内的 Enter 视为确认组合）
    doPaste(selected.value)
  } else if (e.key === 'Escape') {
    if (detailVisible.value) detailVisible.value = false
    else if (selectedIds.value.length > 0 || selectedIdx.value !== -1) {
      clearSelection()
      selectedIdx.value = -1
    }
    else HideWindow()
  } else if ((e.key === 'Delete' || e.key === 'Backspace') && !searchHasValue && (selected.value || selectedIds.value.length > 0)) {
    // 删除选中项：
    //   - Delete：Win/Linux 键盘 + Mac 外接键盘
    //   - Backspace：Mac 笔记本主键盘区的 ⌫（Mac 上没有独立 Delete 键）
    //   - 支持多选：按住 Shift 选中多项后按 Delete 批量删除
    // gate 条件用 !searchHasValue（而非 !inSearch）：
    //   - 搜索框有内容时：让 Delete/Backspace 作为原生文本编辑键，避免每按一次
    //     退格就删一条历史记录
    //   - 搜索框为空时（含默认焦点在搜索框但用户还没输入）：空框里按这两个键
    //     本来就是 no-op，此时重定向到"删除历史项"更符合预期
    //   - 焦点不在搜索框（inSearch=false → searchHasValue 必然也为 false）：照常触发
    // preventDefault 避免 WebView2/Chromium 把空框里的 Backspace 当"导航后退"吞掉。
    e.preventDefault()
    // 多选状态下直接调用 doDelete()（不传参数），函数内部会读取 selectedItems
    doDelete()
  }
}

let unsubscribe: (() => void) | null = null

onMounted(async () => {
  // 平台标识：Mac 下给红黄绿按钮预留空间
  const isMac = /Mac|iPhone|iPad/.test(navigator.userAgent) || /Mac|iPhone|iPad/.test((navigator as any).platform || '')
  document.documentElement.setAttribute('data-os', isMac ? 'mac' : 'other')
  window.addEventListener('keydown', onKeyDown)
  window.addEventListener('compositionstart', () => {
    isComposingGlobal.value = true
    lastCompositionEndTime = 0
    ;(window as any).go?.main.App.SetIsComposing(true)
  })
  window.addEventListener('compositionend', () => {
    isComposingGlobal.value = false
    lastCompositionEndTime = Date.now()
    ;(window as any).go?.main.App.SetIsComposing(false)
  })
  window.addEventListener('blur', onWindowBlur)
  window.addEventListener('resize', syncWebViewBg)
  document.addEventListener('visibilitychange', onVisibilityChange)
  // 监听后端 emit 的 window:show 事件——Windows 上 visibilitychange 不一定触发，
  // 需要后端显式通知才能执行"激活时回到顶部 / 切换至全部分组"等功能。
  EventsOn('window:show', () => { onWindowShow() })
  // 全局 Alt+`/Alt+1..6 唤起并切到第 N 个 tab：后端 hotkey.Manager 注册的系统级快捷键
  // 即使应用未聚焦也能命中，命中后唤起面板并 emit 此事件。
  EventsOn('tab:switch', (idx: number) => {
    if (typeof idx !== 'number') return
    // 用户用 Alt+N 明确指定了分类 → 让接下来这段时间内的窗口激活
    // 跳过 "切换至全部分组 / 回到顶部" 副作用，避免反向覆盖。
    // 600ms 经验值：覆盖 window:show 事件 + visibilitychange 双触发的时间差。
    suppressActivateUntil = Date.now() + 600
    // 设置页时也允许切换：先回到主列表，再切 tab，符合"快捷键即唤起"的预期
    if (view.value !== 'main') view.value = 'main'
    switchFilterByIndex(idx)
  })
  await loadSettings()
  // loadSettings → applyTheme 已调 syncWebViewBg，这里再兜底一次确保初始化正确
  syncWebViewBg()
  await refresh()
  EventsOn('clipboard:new', async () => { await refresh() })
  // "扩展功能" Cmd+Q 防误触：后端拦截到 Cmd+Q 时 emit 此事件，前端显示轻量 toast。
  // reason: "confirm-first"（首次按下，进入确认窗口）/ "confirm-timeout"（窗口过期）/ "disabled"（禁用状态被按下）
  EventsOn('cmdq:intercepted', (reason: string) => {
    if (reason === 'confirm-first') {
      showCmdQToast(t('cmdQToastConfirm'))
    } else if (reason === 'disabled') {
      showCmdQToast(t('cmdQToastDisabled'))
    } else if (reason === 'confirm-timeout') {
      hideCmdQToast()
    }
  })
  // 托盘菜单"设置"项：后端 emit 此事件让前端切换到设置视图。
  EventsOn('view:settings', () => { view.value = 'settings' })
  unsubscribe = () => {
    EventsOff('clipboard:new'); EventsOff('window:show')
    EventsOff('tab:switch'); EventsOff('cmdq:intercepted')
    EventsOff('view:settings')
  }

  // 冷启动焦点：由 Go 端 domReady 在窗口可见时主动 emit 'window:show'，
  // 走和热启动一致的 onWindowShow 路径（聚焦搜索框、激活副作用）。
  // 之前在这里加 setTimeout focus 是无效的——冷启动时 webview 进程根本没
  // 拿到键盘焦点（background process 限制），DOM focus 只改 activeElement，
  // OS 不会把键盘消息派给我们。必须由 Go 端 forceForeground 抢前台后，
  // 浏览器层的 focus() 才有意义。详见 internal/window/showhide_windows.go。
})

onUnmounted(() => {
  window.removeEventListener('keydown', onKeyDown)
  window.removeEventListener('blur', onWindowBlur)
  window.removeEventListener('resize', syncWebViewBg)
  document.removeEventListener('visibilitychange', onVisibilityChange)
  if (spacePreviewTimer != null) { window.clearTimeout(spacePreviewTimer); spacePreviewTimer = null }
  if (unsubscribe) unsubscribe()
})

watch(view, async (v) => {
  if (v === 'main') {
    await loadSettings()
    await refresh()
  }
})

function formatTime(ts: string | Date): string {
  const d = new Date(ts)
  const diff = (Date.now() - d.getTime()) / 1000
  if (diff < 60) return t('timeSecAgo', { n: Math.floor(diff) })
  if (diff < 3600) return t('timeMinAgo', { n: Math.floor(diff / 60) })
  if (diff < 86400) return t('timeHourAgo', { n: Math.floor(diff / 3600) })
  return d.toLocaleDateString()
}

const typeLabel = computed<Record<string, string>>(() => ({
  text: t('typePlainText'),
  image: t('typeImage'),
  link: t('typeLink'),
  code: t('typeCode'),
  file: t('typeFile'),
}))

function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
}

// —— 列表分组（Fluent 风格的聚合布局）——
// 时间排序不变，但把「连续同类型」的条目聚合成更适合浏览的容器：
//   · 连续图片（≥2）      → 自适应换行的卡片网格（wrap）
//   · 连续文本/代码（≥2） → 紧凑行组（单行截断 + 分隔线）
//   · 其余                → 原有单条卡片
type ListEntry = { item: Item; idx: number }
type ListGroup =
  | { kind: 'images'; key: string; entries: ListEntry[] }
  | { kind: 'texts'; key: string; entries: ListEntry[] }
  | { kind: 'single'; key: string; entry: ListEntry }

const groupedItems = computed<ListGroup[]>(() => {
  const list = items.value
  const groups: ListGroup[] = []
  let i = 0
  while (i < list.length) {
    const type = list[i].type
    let j = i
    while (j < list.length && list[j].type === type) j++
    const run = j - i
    const entries = (): ListEntry[] => list.slice(i, j).map((item, k) => ({ item, idx: i + k }))

    if (type === 'image' && run >= 2) {
      groups.push({ kind: 'images', key: `img-${list[i].id}`, entries: entries() })
      i = j
      continue
    }
    if ((type === 'text' || type === 'code') && run >= 2) {
      groups.push({ kind: 'texts', key: `txt-${list[i].id}`, entries: entries() })
      i = j
      continue
    }
    groups.push({ kind: 'single', key: `s-${list[i].id}`, entry: { item: list[i], idx: i } })
    i++
  }
  return groups
})

// 列表项入场的错峰延迟类。必须写成字面量数组：Tailwind 的 content 扫描基于
// 源文本，`'stagger-' + n` 拼出来的类名扫不到，构建时 .stagger-* 会被 purge。
const STAGGER_CLASSES = ['stagger-1', 'stagger-2', 'stagger-3', 'stagger-4', 'stagger-5', 'stagger-6']
function staggerClass(idx: number): string {
  return STAGGER_CLASSES[idx % STAGGER_CLASSES.length]
}

// 后端语言名（小写，由 internal/lang.Detect 返回，详见 chroma 与启发式规则）
// → 前端展示名映射。未命中走首字母大写兜底；空串显示通用 Code。
const LANG_LABEL: Record<string, string> = {
  javascript: 'JavaScript', typescript: 'TypeScript', python: 'Python', go: 'Go',
  java: 'Java', kotlin: 'Kotlin', swift: 'Swift', rust: 'Rust',
  c: 'C', 'c++': 'C++', cpp: 'C++', csharp: 'C#', objectivec: 'Objective-C',
  ruby: 'Ruby', php: 'PHP', shell: 'Shell', bash: 'Bash',
  sql: 'SQL', json: 'JSON', yaml: 'YAML', xml: 'XML', html: 'HTML', css: 'CSS', scss: 'SCSS',
  markdown: 'Markdown', dockerfile: 'Dockerfile', makefile: 'Makefile',
  ini: 'INI', toml: 'TOML', diff: 'Diff', plaintext: 'Text',
}
// 把后端 it.language 转成显示标签。后端会主动放弃低置信度内容（含中文笔记），
// 因此空值 → "Code"，避免 hljs.highlightAuto 在前端再来一次（性能/一致性双赢）。
function detectLanguage(it: Item): string {
  const name = (it.language || '').toLowerCase()
  if (!name) return 'Code'
  return LANG_LABEL[name] || (name.charAt(0).toUpperCase() + name.slice(1))
}

function metaParts(it: Item): string[] {
  // code 类型用语言名替代类型标签；其它类型显示类型标签
  const parts: string[] = it.type === 'code'
    ? [detectLanguage(it)]
    : [typeLabel.value[it.type] || it.type]
  // 文件大小（XX B / KB）仅对 image / file 类型有意义——
  // 文本/链接/代码看字符数即可，字节数对用户没参考价值且属于视觉噪声。
  if ((it.type === 'image' || it.type === 'file') && it.size) {
    parts.push(formatSize(it.size))
  }
  if (it.type === 'file' && it.charCount) {
    parts.push(t('nFiles', { n: it.charCount }))
  } else if (it.charCount && it.type !== 'image') {
    parts.push(`${it.charCount} ${t('chars')}`)
  }
  parts.push(formatTime(it.updatedAt))
  return parts
}

// 窗口失焦自动隐藏
function onWindowBlur() {
  ctrlPressed.value = false  // 保险：重置 Ctrl/Meta 状态
  if (alwaysOnTop.value) return
  if (suppressBlurHide.value > 0) return  // 原生对话框打开期间不自动隐藏
  setTimeout(() => {
    if (!document.hasFocus()) {
      if (suppressBlurHide.value > 0) return  // 延迟期间也可能新开了 dialog
      // 隐藏前退出设置，下次显示直接回到主列表
      if (view.value === 'settings') view.value = 'main'
      HideWindow()
    }
  }, 150)
}

// ---- Cmd+Q 防误触 toast ----
// 显示在面板底部的轻量提示，不会拦截键盘或鼠标。
// 展示时长：3.5s 自动消失；confirm-timeout 会提前手动 hide。
const cmdQToastText = ref('')
const cmdQToastVisible = ref(false)
let cmdQToastTimer: number | null = null
function showCmdQToast(msg: string) {
  cmdQToastText.value = msg
  cmdQToastVisible.value = true
  if (cmdQToastTimer != null) { window.clearTimeout(cmdQToastTimer); cmdQToastTimer = null }
  cmdQToastTimer = window.setTimeout(() => {
    cmdQToastVisible.value = false
    cmdQToastTimer = null
  }, 3500)
}
function hideCmdQToast() {
  cmdQToastVisible.value = false
  if (cmdQToastTimer != null) { window.clearTimeout(cmdQToastTimer); cmdQToastTimer = null }
}

// ---- Emoji 选中/粘贴 toast ----
// Emoji 选中：写入系统剪贴板并显示 toast 反馈
const emojiToast = ref('')
let emojiToastTimer: number | null = null

async function onEmojiSelect(emoji: string) {
  try {
    // 使用 Clipboard API 写入系统剪贴板
    await navigator.clipboard.writeText(emoji)
    showEmojiToast(`${emoji} ${t('emojiCopied')}`)
  } catch (e) {
    console.error('[emoji] copy failed', e)
  }
}

// 双击 emoji：直接粘贴到上一个前台窗口（复用 PasteItem 同款流水线）。
// 注意：toast 在面板隐藏前就显示意义不大（看不到），但为保留"操作有反馈"
// 的一致性还是写一句——若后续做"粘贴成功后短暂回显"再考虑。
async function onEmojiPaste(emoji: string) {
  try {
    await PasteText(emoji)
    showEmojiToast(`${emoji} ${t('emojiPasted')}`)
  } catch (e) {
    console.error('[emoji] paste failed', e)
  }
}

function showEmojiToast(msg: string) {
  emojiToast.value = msg
  if (emojiToastTimer != null) window.clearTimeout(emojiToastTimer)
  emojiToastTimer = window.setTimeout(() => {
    emojiToast.value = ''
    emojiToastTimer = null
  }, 1500)
}
</script>

<template>
  <div class="app">
    <template v-if="view === 'main' || view === 'emoji'">
      <header class="topbar drag-region">
        <div class="search">
          <Search :size="16" class="search-icon" />
          <input
            ref="searchRef"
            v-model="currentKeyword"
            :placeholder="view === 'emoji' ? t('searchEmoji') : t('search')"
            @keydown="(e) => { if (e.key === ' ' && !currentKeyword.trim()) e.preventDefault() }"
            @input="onSearchInput"
            @compositionstart="onSearchCompositionStart"
            @compositionend="onSearchCompositionEnd"
            autofocus
          />
          <button
            v-if="currentKeyword"
            class="search-clear"
            type="button"
            :title="t('clearSearch')"
            :aria-label="t('clearSearch')"
            @click="clearKeyword"
            @mousedown.prevent
          >
            <X :size="14" />
          </button>
        </div>
        <button class="icon-btn" :class="{ active: alwaysOnTop }" @click="toggleAlwaysOnTop">
          <Pin :size="16" :fill="alwaysOnTop ? 'currentColor' : 'none'" />
        </button>
        <button class="icon-btn" @click="view = 'settings'"><SettingsIcon :size="16" /></button>
      </header>

      <nav class="filters drag-region">
        <!--
          @mousedown.prevent: 阻止鼠标点击让 <button> 获得焦点。
          原生 <button> 获焦后，按空格在 HTML 层会触发 click（吞掉预览快捷键）；
          更严重的是 Windows WebView2 下，带 Alt 的组合键被 preventDefault 后
          Alt 的 keyup 偶发不上报，此时再按空格会被 OS 当成 Alt+Space → 弹出
          "还原/移动/大小/最小化/最大化/关闭"系统菜单。让按钮永不获焦即可绕开。
        -->
        <button v-for="(opt, idx) in typeOptions" :key="opt.key"
          class="filter-tab"
          :class="{ active: typeFilter === opt.key && view === 'main' }"
          :title="idx === 0 ? opt.label : `${opt.label} (Alt+${idx})`"
          tabindex="-1"
          @mousedown.prevent
          @click="view = 'main'; typeFilter = opt.key as any; refresh({ silent: true }); ($event.currentTarget as HTMLElement).blur()">

          <component :is="opt.icon" :size="13" />
          <span>{{ opt.label }}</span>
        </button>
        <!-- Emoji 是"工具型" tab，不属于剪贴板内容筛选（全部/收藏/文本/...）。
             用 `tab-emoji` + margin-left:auto 把它推到最右端，并在左侧加一条
             细分隔线，在视觉上把它与内容筛选 tab 区隔开。
             受 emojiEnabled 总开关控制：关闭时整个入口消失。 -->
        <button
          v-if="emojiEnabled"
          class="filter-tab tab-emoji"
          :class="{ active: view === 'emoji' }"
          :title="t('emoji')"
          tabindex="-1"
          @mousedown.prevent
          @click="view = 'emoji'">
          <Smile :size="13" />
          <span>{{ t('emoji') }}</span>
        </button>
      </nav>

      <div class="relative flex-1 overflow-hidden">
        <main v-show="view === 'main'" class="h-full overflow-y-auto py-1" ref="listRef" @scroll="onListScroll">
        <div v-if="loading" class="empty">{{ t('loading') }}</div>
        <div v-else-if="items.length === 0" class="empty">
          <ClipboardList :size="48" class="text-line" />
          <div>{{ t('empty') }}</div>
          <div class="text-xs opacity-60">{{ t('emptyHint') }}</div>
        </div>

        <template v-for="g in groupedItems" :key="g.key">
          <!-- —— 连续图片：自适应换行的卡片网格（Fluent 卡片：描边 + 4/8px 圆角）—— -->
          <section v-if="g.kind === 'images'" class="img-grid">
            <div v-for="e in g.entries" :key="e.item.id"
              class="img-card"
              :data-idx="e.idx"
              :class="[{ active: e.idx === selectedIdx, pinned: e.item.pinned, 'multi-selected': isSelected(e.item) }, listEnterAnimating ? `animate-fade-up ${staggerClass(e.idx)}` : '']"
              @click.ctrl="onItemCtrlClick(e.idx, e.item)"
              @click.meta="onItemCtrlClick(e.idx, e.item)"
              @click="onItemClick(e.idx, e.item, $event)"
              @dblclick="onItemDblClick(e.item)"
              @contextmenu.ctrl="onItemContextMenuCtrl($event, e.item, e.idx)"
              @contextmenu.meta="onItemContextMenuCtrl($event, e.item, e.idx)"
              @contextmenu="onItemContextMenu($event, e.item, e.idx)">
              <div class="img-card-thumb">
                <img v-if="imageThumbs[e.item.id]" :src="imageThumbs[e.item.id]" />
                <div v-else class="text-ink-muted"><ImageIcon :size="20" /></div>
              </div>
              <div class="img-card-meta tnum">
                <span>{{ formatSize(e.item.size || 0) }}</span>
                <span class="img-card-dot">·</span>
                <span>{{ metaParts(e.item)[metaParts(e.item).length - 1] }}</span>
              </div>
              <div class="item-actions" @click.stop>
                <button :title="t('saveImage')" @click="doSaveImage(e.item)"><Download :size="13" /></button>
                <button :title="t('copy')" @click="doCopy(e.item)"><Copy :size="13" /></button>
                <button :title="t('delete')" @click="doDelete(e.item)"><Trash2 :size="13" /></button>
              </div>
            </div>
          </section>

          <!-- —— 连续文本/代码：紧凑行组（单行截断 + 分隔线）—— -->
          <section v-else-if="g.kind === 'texts'" class="text-group">
            <div v-for="e in g.entries" :key="e.item.id"
              class="text-row"
              :data-idx="e.idx"
              :class="[{ active: e.idx === selectedIdx, pinned: e.item.pinned, 'multi-selected': isSelected(e.item) }, listEnterAnimating ? `animate-fade-up ${staggerClass(e.idx)}` : '']"
              @click.ctrl="onItemCtrlClick(e.idx, e.item)"
              @click.meta="onItemCtrlClick(e.idx, e.item)"
              @click="onItemClick(e.idx, e.item, $event)"
              @dblclick="onItemDblClick(e.item)"
              @contextmenu.ctrl="onItemContextMenuCtrl($event, e.item, e.idx)"
              @contextmenu.meta="onItemContextMenuCtrl($event, e.item, e.idx)"
              @contextmenu="onItemContextMenu($event, e.item, e.idx)">
              <div class="text-row-body">
                <div class="text-row-main">
                  <span v-if="e.item.note" class="note-tag"><Edit3 :size="12" /> {{ e.item.note }}</span>
                  <template v-else>{{ e.item.preview || t('empty2') }}</template>
                </div>
                <div class="text-row-meta tnum">{{ metaParts(e.item).join(' · ') }}</div>
              </div>
              <div class="item-actions" @click.stop>
                <button :title="t('copy')" @click="doCopy(e.item)"><Copy :size="13" /></button>
                <button :title="t('favorite')" :class="{ active: e.item.favorite }" @click="doToggleFav(e.item)">
                  <Star :size="13" :fill="e.item.favorite ? 'currentColor' : 'none'" />
                </button>
                <button :title="t('delete')" @click="doDelete(e.item)"><Trash2 :size="13" /></button>
              </div>
            </div>
          </section>

          <!-- —— 单条：原有卡片 —— -->
          <div v-else class="item"
            :data-idx="g.entry.idx"
            :class="[{ active: g.entry.idx === selectedIdx, pinned: g.entry.item.pinned, 'multi-selected': isSelected(g.entry.item) }, listEnterAnimating ? `animate-fade-up ${staggerClass(g.entry.idx)}` : '']"
            @click.ctrl="onItemCtrlClick(g.entry.idx, g.entry.item)"
            @click.meta="onItemCtrlClick(g.entry.idx, g.entry.item)"
            @click="onItemClick(g.entry.idx, g.entry.item, $event)"
            @dblclick="onItemDblClick(g.entry.item)"
            @contextmenu.ctrl="onItemContextMenuCtrl($event, g.entry.item, g.entry.idx)"
            @contextmenu.meta="onItemContextMenuCtrl($event, g.entry.item, g.entry.idx)"
            @contextmenu="onItemContextMenu($event, g.entry.item, g.entry.idx)">

            <!-- 第一行：元信息 + 操作按钮 -->
            <div class="flex items-center justify-between gap-2">
              <span class="tnum text-2xs tracking-[.2px] text-ink-muted">
                <span v-for="(p, i) in metaParts(g.entry.item)" :key="i">
                  <span class="mx-1 opacity-40" v-if="i > 0">·</span>{{ p }}
                </span>
              </span>
              <div class="item-actions" @click.stop>
                <button v-if="g.entry.item.type === 'link'" :title="t('openInBrowser')" @click="doOpenUrl(g.entry.item)">
                  <ExternalLink :size="14" />
                </button>
                <button v-if="g.entry.item.type === 'file'" :title="t('revealInExplorer')" @click="doRevealFile(g.entry.item)">
                  <FolderOpen :size="14" />
                </button>
                <button v-if="g.entry.item.type === 'image'" :title="t('saveImage')" @click="doSaveImage(g.entry.item)">
                  <Download :size="14" />
                </button>
                <button :title="t('copy')" @click="doCopy(g.entry.item)"><Copy :size="14" /></button>
                <button :title="t('favorite')" :class="{ active: g.entry.item.favorite }" @click="doToggleFav(g.entry.item)">
                  <Star :size="14" :fill="g.entry.item.favorite ? 'currentColor' : 'none'" />
                </button>
                <button :title="t('delete')" @click="doDelete(g.entry.item)"><Trash2 :size="14" /></button>
              </div>
            </div>

            <!-- 第二行：内容预览 -->
            <div class="min-h-5 text-left">
              <!-- 图片 -->
              <template v-if="g.entry.item.type === 'image'">
                <div class="thumb">
                  <img v-if="imageThumbs[g.entry.item.id]" :src="imageThumbs[g.entry.item.id]" />
                  <div v-else class="text-ink-muted"><ImageIcon :size="20" /></div>
                </div>
              </template>
              <!-- 文件 -->
              <template v-else-if="g.entry.item.type === 'file'">
                <div v-if="fileThumbs[g.entry.item.id]" class="flex flex-col gap-1.5">
                  <div class="thumb">
                    <img :src="fileThumbs[g.entry.item.id]" />
                  </div>
                  <div class="flex items-center gap-1.5 text-sm text-ink">
                    <ImageIcon :size="14" class="shrink-0 text-accent" />
                    <span class="truncate">{{ (g.entry.item.preview || '').split('\n')[0] }}</span>
                  </div>
                </div>
                <div v-else class="flex flex-col gap-1">
                  <div v-for="(fname, fi) in (g.entry.item.preview || '').split('\n').slice(0, 5)" :key="fi" class="flex items-center gap-1.5 text-sm text-ink">
                    <component :is="isImageFile(fname) ? ImageIcon : FileIcon" :size="14" class="shrink-0 text-accent" />
                    <span class="truncate">{{ fname }}</span>
                  </div>
                  <div v-if="(g.entry.item.preview || '').split('\n').length > 5" class="pl-5 text-2xs text-ink-muted">
                    {{ t('moreFiles', { n: (g.entry.item.preview || '').split('\n').length - 5 }) }}
                  </div>
                </div>
              </template>
              <!-- 文本/代码/链接 -->
              <div v-else class="line-clamp-3 cursor-pointer break-all text-left text-sm text-ink">
                <span v-if="g.entry.item.note" class="note-tag"><Edit3 :size="13" /> {{ g.entry.item.note }}</span>
                <template v-else>{{ g.entry.item.preview || t('empty2') }}</template>
              </div>
            </div>
          </div>
        </template>
        <div v-if="loadingMore" class="py-3 text-center text-xs text-ink-muted">{{ t('loading') }}</div>
      </main>

      <!-- Emoji Picker 视图: 始终保持布局(有宽高)，visibility 控制可见性，切换零延迟。
           外层 v-if 受 emojiMounted 控制（emojiEnabled 的防抖派生）：关闭总开关
           会卸载组件以释放 emoji-mart-data 的常驻数据；再开启时挂回，
           sprite WebP 已在浏览器缓存中，首帧近似零延迟。 -->
      <main v-if="emojiMounted" class="emoji-main" :class="{ 'emoji-hidden': view !== 'emoji' }">
        <EmojiPicker ref="emojiPickerRef" :theme="theme" :search="emojiKeyword" :active="view === 'emoji'" :extended-emoji="extendedEmoji" @select="onEmojiSelect" @dblselect="onEmojiPaste" />
      </main>
      </div>

      <!-- 回到顶部 -->
      <Transition name="fade">
        <button v-if="showBackTop && view === 'main'"
          class="back-top fixed bottom-10 right-5 z-50 flex h-9 w-9 cursor-pointer items-center justify-center rounded-pill border border-line bg-line text-ink shadow-card transition-colors duration-base hover:border-accent hover:bg-accent hover:text-surface-elevated"
          :title="t('backTop')" @click="scrollToTop">
          <ArrowUp :size="18" />
        </button>
      </Transition>

      <footer v-if="view === 'main'" class="statusbar">
        <span v-if="displaySelectedCount > 0">{{ t('selectedCount', { n: displaySelectedCount }) }} | {{ total }} {{ t('records') }}</span>
        <span v-else>{{ total }} {{ t('records') }}</span>
        <span class="opacity-70">{{ t('statusHint') }}</span>
      </footer>
      <footer v-else-if="view === 'emoji'" class="statusbar">
        <span></span>
        <span class="opacity-70">{{ t('emojiHint') }}</span>
      </footer>

      <!-- Emoji 复制成功提示 -->
      <Transition name="fade">
        <div v-if="emojiToast" class="emoji-toast">{{ emojiToast }}</div>
      </Transition>

      <!-- 图片预览 -->
      <div v-if="view === 'main' && detailVisible && detailIsImage" class="detail-mask" @click.self="detailVisible = false">
        <img class="detail-img-only" :src="detailContent" @click="detailVisible = false" />
      </div>
      <!-- 文本详情 -->
      <div v-else-if="view === 'main' && detailVisible" class="detail-mask" @click.self="detailVisible = false">
        <div class="panel-surface detail">
          <div class="detail-head">
            <!-- 标题栏直接复用列表卡片下方的元信息（metaParts），保持视觉一致：
                 类型/语言 · 大小 · 字符数/文件数 · 时间。无 detailItem 时回退到 t('detail')。
                 用 · 分隔与 .meta 列表渲染保持同款。 -->
            <span class="detail-meta">{{ detailItem ? metaParts(detailItem).join(' · ') : t('detail') }}</span>
            <!-- 详情头右侧的"轻量动作组"：当前只有复制 + 关闭。
                 复制直接复用列表卡片同款 doCopy(item)（按 id 让后端读原始内容写回剪贴板，
                 不依赖前端已截断/转义后的 detailContent，链接/代码等都安全）。
                 仅在有 detailItem 时显示——空态/异常态隐藏避免点击空操作。 -->
            <div class="flex shrink-0 gap-0.5">
              <button v-if="detailItem" :title="t('copy')" @click="doCopy(detailItem)"><Copy :size="14" /></button>
              <button class="detail-close" @click="detailVisible = false">✕</button>
            </div>
          </div>
          <div class="detail-body">
            <pre v-if="detailType === 'code'" class="code-hl hljs" v-html="highlightCode(detailContent, detailLanguage)"></pre>
            <!-- 链接：渲染为可点击 anchor，点击交给系统浏览器打开。
                 必须 prevent，否则 Wails webview 会试图把 href 当成当前页导航 → 白屏。
                 href 仍写真实 url，便于用户右键复制 / 看 hover 时浏览器状态栏式提示。 -->
            <a v-else-if="detailType === 'link'" class="detail-link" :href="detailContent"
               @click.prevent="OpenURL(detailContent)">{{ detailContent }}</a>
            <pre v-else>{{ detailContent }}</pre>
          </div>
        </div>
      </div>
    </template>

    <Settings v-else-if="view === 'settings'" @close="view = 'main'" />

    <!-- 右键菜单 -->
    <Transition name="fade">
      <div v-if="ctxMenu.visible" class="ctx-mask" @click="closeCtxMenu" @contextmenu.prevent="closeCtxMenu">
        <div ref="ctxMenuEl" class="ctx-menu" :style="ctxMenuStyle" @click.stop>
          <!-- 多选状态下只显示批量删除，避免歧义 -->
          <template v-if="selectedIds.length > 1">
            <button class="ctx-danger" @click="ctxDelete"><Trash2 :size="14" /> {{ t('batchDelete') }}</button>
          </template>
          <template v-else>
            <button @click="ctxPaste"><Copy :size="14" /> {{ t('paste') }}</button>
            <button @click="ctxCopy"><Copy :size="14" /> {{ t('copy') }}</button>
            <button @click="ctxDetail"><Eye :size="14" /> {{ t('viewDetail') }}</button>
            <button @click="ctxNote"><Edit3 :size="14" /> {{ t('note') }}</button>
            <div class="ctx-sep"></div>
            <button @click="ctxFav">
              <Star :size="14" /> {{ ctxMenu.item?.favorite ? t('unfavorite') : t('favorite') }}
            </button>
            <button v-if="ctxMenu.item?.type === 'image'" @click="ctxSaveImage">
              <Download :size="14" /> {{ t('saveImage') }}
            </button>
            <button v-if="ctxMenu.item?.type === 'file'" @click="ctxReveal">
              <FolderOpen :size="14" /> {{ t('revealInExplorer') }}
            </button>
            <button v-if="ctxMenu.item?.type === 'link'" @click="ctxOpenInBrowser">
              <ExternalLink :size="14" /> {{ t('openInBrowser') }}
            </button>
            <div class="ctx-sep"></div>
            <button class="ctx-danger" @click="ctxDelete"><Trash2 :size="14" /> {{ t('delete') }}</button>
          </template>
        </div>
      </div>
    </Transition>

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

    <!-- 提示弹窗（仅确定按钮） -->
    <Transition name="fade">
      <div v-if="alertVisible" class="confirm-mask" @click.self="onAlertOk">
        <div class="confirm-box">
          <div class="confirm-icon"><AlertTriangle :size="24" /></div>
          <div class="confirm-body">
            <div class="confirm-title">{{ t('tip') }}</div>
            <div class="confirm-msg">{{ alertMsg }}</div>
          </div>
          <div class="confirm-actions">
            <button class="cbtn cbtn-ok" @click="onAlertOk">{{ t('ok') }}</button>
          </div>
        </div>
      </div>
    </Transition>
    <!-- 备注弹窗 -->
    <Transition name="fade">
      <div v-if="noteVisible" class="confirm-mask" @click.self="onNoteCancel">
        <div class="note-box">
          <div class="flex items-center justify-between">
            <span class="text-md font-semibold text-ink">{{ t('note') }}</span>
            <button class="note-close" @click="onNoteCancel"><span class="text-lg text-ink-secondary">✕</span></button>
          </div>
          <input ref="noteInputRef" class="note-input" v-model="noteText" :placeholder="t('noteHint')"
            @keydown.enter="onNoteOk" @keydown.escape="onNoteCancel" />
          <div class="confirm-actions">
            <button class="cbtn cbtn-cancel" @click="onNoteCancel">{{ t('cancel') }}</button>
            <button class="cbtn cbtn-primary" @click="onNoteOk">{{ t('ok') }}</button>
          </div>
        </div>
      </div>
    </Transition>
    <!-- 扩展功能：Cmd+Q toast（仅 macOS 会触发，非 mac 永远 visible=false） -->
    <Transition name="fade">
      <div v-if="cmdQToastVisible" class="cmdq-toast">{{ cmdQToastText }}</div>
    </Transition>
  </div>
</template>

<style>
/* ==========================================================================
   App.vue（主面板）组件样式
   --------------------------------------------------------------------------
   作用域：全局、非 scoped —— 保持原样（Settings.vue / EmojiPicker.vue 的全局
   弹层与滚动条依赖这里的既有约定）。

   设计语言：Windows Fluent 2（令牌见 src/style.css，规范见 frontend/DESIGN.md）。
   跨组件部件（.panel-surface / .focus-ring / .scrim / .tnum / .no-drag /
   .stagger-*）由 style.css 与 tailwind.config.js 的 plugin() 提供；
   本文件只写主面板专属部件，且只用 token（颜色 / 圆角 / 字号 / 动效），
   不写死色值、不使用透明度修饰符。

   ⚠️ 实测约束（Tailwind 3.4，勿改回）：
   1. 这里不能用 `@layer components` 包一层：SFC 的 <style> 内没有
      `@tailwind components` 指令，孤立的 @layer 会直接抛 CssSyntaxError
      「`@layer components` is used but no matching `@tailwind components`
      directive is present.」→ 样式不生效且 npm run build 失败。
      正确写法＝普通规则 + @apply（本文件全篇如此）。
   2. 能被 SFC @apply 引用的自定义类，只包括 tailwind.config.js 的
      plugin() 注册项（.panel-surface / .focus-ring / .scrim / .tnum /
      .no-drag / .stagger-1..6）；写在 style.css 的 @layer 里的自定义类
      在别的文件 @apply 会报 “class does not exist”。
   ========================================================================== */

/* —— 外壳 —— */
.app {
  @apply flex h-screen flex-col overflow-hidden bg-surface;
}
/* 窗口拖拽（.drag-region / --wails-draggable）由 src/style.css 的 @layer base
   提供，这里不再重复定义。 */

/* —— 顶栏 / 搜索 —— */
.topbar {
  @apply flex items-center gap-2 border-b border-line px-3 py-2.5;
}
.search {
  @apply flex flex-1 items-center gap-1.5 rounded-chip border border-transparent bg-surface-elevated px-2.5 py-1.5 transition-colors duration-fast;
}
.search:focus-within {
  @apply border-accent;
}
.search input {
  @apply flex-1 border-none bg-transparent text-base text-ink outline-none placeholder:text-ink-muted;
}
.search-icon {
  @apply shrink-0 text-ink-muted;
}
.search-clear {
  @apply flex h-4.5 w-4.5 shrink-0 cursor-pointer items-center justify-center rounded-pill border-none bg-ink-muted p-0 text-surface-elevated transition-colors duration-fast;
}
.search-clear:hover {
  @apply bg-ink-secondary;
}
.search-clear:focus-visible {
  @apply focus-ring;
}

/* 顶栏图标按钮（置顶 / 设置） */
.icon-btn {
  @apply flex h-[34px] w-[34px] cursor-pointer items-center justify-center rounded-chip border border-line bg-transparent text-ink transition-colors duration-fast;
}
.icon-btn:hover {
  @apply bg-surface-elevated text-ink;
}
.icon-btn:focus-visible {
  @apply focus-ring;
}
.icon-btn.active {
  @apply border-accent bg-accent text-surface-elevated;
}

/* —— 类型 tab（内容筛选）——
   Fluent 分段控件：未选中为透明底，hover 浅底，选中＝强调色填充 + 反色文字。 */
.filters {
  @apply flex flex-nowrap gap-1 overflow-x-auto border-b border-line px-2.5 py-1.5;
}
.filter-tab {
  @apply inline-flex cursor-pointer items-center gap-1 whitespace-nowrap rounded-chip border border-transparent bg-transparent px-2 py-1 text-xs text-ink-secondary transition-colors duration-fast;
}
.filter-tab:hover {
  @apply bg-surface-hover text-ink;
}
/* Fluent 选中态：强调色填充 + 反色文字 */
.filter-tab.active {
  @apply border-accent bg-accent text-surface;
}
/* 焦点环排在 .active 之后：两者同为 (0,2,0) 特异性且都是 box-shadow，
   靠顺序让键盘焦点时以焦点环为准（焦点是更强的状态）。 */
.filter-tab:focus-visible {
  @apply focus-ring;
}


/* Emoji tab 是「工具型」入口（切换视图，不是内容筛选）：推到最右，
   左侧加一条细分隔线做视觉区隔。
   ::before 必须显式写 content —— preflight 已关闭，before: 工具类拿不到
   Tailwind 注入的默认 --tw-content。 */
.tab-emoji {
  @apply relative;
  margin-left: auto;
}
.tab-emoji::before {
  content: '';
  @apply absolute -left-1.5 bottom-1 top-1 w-px bg-line;
}

/* —— 列表 —— */
.empty {
  @apply flex flex-col items-center gap-2.5 px-5 py-14 text-center text-ink-muted;
}

/* .item 是禁区类名：App.vue 内用 querySelector('.item[data-idx="…"]') 做键盘
   滚动定位，类名与 data-idx 都不能改。 */
.item {
  @apply relative flex cursor-pointer select-none flex-col gap-1.5 border-b border-line-light py-2.5 pl-4 pr-3 transition-colors duration-fast;
}
.item:hover {
  @apply bg-surface-hover;
}
/* Fluent ListView 选中态：浅底 + 左侧 3px 强调条（selected indicator） */
.item.active,
.item.multi-selected {
  @apply bg-surface-active;
  box-shadow: inset 3px 0 0 var(--accent);
}
/* 置顶项：左侧 2px 强调条（比选中态细，两者可叠加） */
.item.pinned {
  box-shadow: inset 2px 0 0 var(--accent);
}

/* —— 连续图片：换行卡片网格（Fluent 卡片：1px 描边 + 8px 圆角 + hover 强调描边）—— */
.img-grid {
  @apply flex flex-wrap gap-2 px-2 py-2;
}
.img-card {
  @apply relative flex w-[108px] cursor-pointer select-none flex-col overflow-hidden rounded-item border border-line bg-surface-elevated transition-colors duration-fast;
}
.img-card:hover {
  @apply border-accent;
}
.img-card.active,
.img-card.multi-selected {
  @apply border-accent bg-surface-active;
  box-shadow: inset 3px 0 0 var(--accent);
}
.img-card.pinned {
  box-shadow: inset 2px 0 0 var(--accent);
}
.img-card-thumb {
  @apply flex h-[108px] w-full items-center justify-center overflow-hidden bg-surface;
}
.img-card-thumb img {
  @apply h-full w-full object-cover;
}
.img-card-meta {
  @apply flex items-center gap-1 px-2 py-1 text-2xs text-ink-muted;
}
.img-card-dot {
  @apply opacity-50;
}
/* 图片卡操作按钮：悬浮在缩略图右上角 */
.img-card .item-actions {
  @apply absolute right-1 top-1 rounded-chip bg-surface-elevated p-0.5;
}
.img-card:hover .item-actions,
.img-card.active .item-actions,
.img-card.multi-selected .item-actions {
  @apply visible;
}

/* —— 连续文本/代码：紧凑行组 —— */
.text-group {
  @apply mx-2 my-1 overflow-hidden rounded-item border border-line bg-surface-elevated;
}
.text-row {
  @apply flex cursor-pointer select-none items-center gap-2 border-b border-line-light px-2.5 py-1.5 transition-colors duration-fast;
}
.text-row:last-child {
  @apply border-b-0;
}
.text-row:hover {
  @apply bg-surface-hover;
}
.text-row.active,
.text-row.multi-selected {
  @apply bg-surface-active;
  box-shadow: inset 3px 0 0 var(--accent);
}
.text-row.pinned {
  box-shadow: inset 2px 0 0 var(--accent);
}
.text-row-body {
  @apply min-w-0 flex-1;
}
.text-row-main {
  @apply truncate text-sm text-ink;
}
.text-row-meta {
  @apply text-2xs text-ink-muted;
}

.item-actions {
  @apply invisible flex shrink-0 gap-0.5;
}
/* 悬停 / 键盘选中 / 多选 / 内部按钮获焦（键盘可达）时露出操作按钮 */
.item:hover .item-actions,
.item.active .item-actions,
.item.multi-selected .item-actions,
.item:focus-within .item-actions {
  @apply visible;
}
.item-actions button {
  @apply flex h-[26px] w-[26px] cursor-pointer items-center justify-center rounded-chip border-none bg-transparent text-ink-secondary transition-colors duration-fast;
}
.item-actions button:hover {
  @apply bg-line text-ink;
}
.item-actions button:focus-visible {
  @apply focus-ring;
}
.item-actions button.active {
  @apply text-warning;
}

/* 缩略图（图片条目 / 单图片文件） */
.thumb {
  @apply flex h-[90px] w-[140px] cursor-pointer items-center justify-center overflow-hidden rounded-chip bg-surface-elevated;
}
.thumb img {
  @apply h-full w-full object-cover;
}

/* 备注标签 */
.note-tag {
  @apply inline-flex items-center gap-1 font-semibold text-ink;
}
.note-tag svg {
  @apply shrink-0 text-accent;
}

/* —— 状态栏 —— */
.statusbar {
  @apply flex justify-between border-t border-line bg-surface-statusbar px-3 py-1.5 text-2xs text-ink-muted;
}
/* 回到顶部按钮：布局/配色写模板 utility，这里只补键盘焦点环
   （.focus-ring 由 tailwind.config.js 的插件注册，可在任意 SFC 里 @apply） */
.back-top:focus-visible {
  @apply focus-ring;
}

/* —— 遮罩层 ——
   统一使用插件类 .scrim：底色取 src/style.css 的 --mask 令牌，随主题自适应。 */
.detail-mask,
.confirm-mask {
  @apply scrim flex items-center justify-center;
}
.detail-mask {
  @apply fixed inset-0 z-[100];
}
.confirm-mask {
  @apply fixed inset-0 z-[200];
}

/* —— 详情面板（浮层样式复用 style.css 的 .panel-surface）—— */
.detail {
  @apply relative mx-2 flex max-h-[80vh] w-[calc(100%-16px)] flex-col;
}
.detail-head {
  @apply flex items-center justify-between border-b border-line px-3.5 py-2.5 text-sm;
}
/* 头部按钮（复制 / ✕）：与列表卡片的 .item-actions button 同一套「功能按钮」语言。
   字号 lg 是因为 ✕ 是文本字形（lucide 图标是 14px），需要大一号才平衡。 */
.detail-head button {
  @apply flex h-[26px] w-[26px] cursor-pointer items-center justify-center rounded-chip border-none bg-transparent p-0 text-lg leading-none text-ink-secondary transition-colors duration-fast;
}
.detail-head button:hover {
  @apply bg-line text-ink;
}
.detail-head button:focus-visible {
  @apply focus-ring;
}
/* 标题即列表卡片的 metaParts：次级色 + 略小字号，避免与正文抢权重；
   超长 URL / 文件名截断（min-w-0 让 flex 子项可收缩）。 */
.detail-meta {
  @apply mr-3 min-w-0 flex-1 truncate text-left text-xs tracking-[.2px] text-ink-secondary;
}
.detail-body {
  @apply overflow-auto p-3.5 text-left;
}
.detail-body pre {
  @apply m-0 whitespace-pre-wrap break-all text-left text-sm text-ink;
}
.detail-body img {
  @apply max-w-full rounded-chip;
}
/* 链接详情：保留经典链接观感（强调色 + 下划线 + 手形光标） */
.detail-link {
  @apply block cursor-pointer whitespace-pre-wrap break-all font-mono text-sm leading-normal text-accent underline underline-offset-2 transition-colors duration-fast;
}
.detail-link:hover {
  @apply text-accent-hover;
}
/* 代码高亮：token 颜色由 highlight.js 主题提供，这里只覆盖字体 / 底色 */
.detail-body pre.code-hl {
  @apply bg-transparent p-0 font-mono text-xs;
}
/* 图片纯预览（无边框） */
.detail-img-only {
  @apply max-h-[80vh] max-w-[calc(100%-32px)] cursor-pointer rounded-chip object-contain shadow-panel;
}

/* —— 右键菜单 —— */
.ctx-mask {
  @apply fixed inset-0 z-[180];
}
.ctx-menu {
  @apply fixed z-[181] min-w-[180px] rounded-chip border border-line bg-surface-elevated py-1 shadow-panel;
}
.ctx-menu button {
  @apply flex w-full cursor-pointer items-center gap-2 border-none bg-transparent px-3.5 py-1.5 text-left text-sm text-ink;
}
.ctx-menu button:hover {
  @apply bg-surface-hover;
}
.ctx-menu .ctx-danger {
  @apply text-danger;
}
.ctx-menu .ctx-danger:hover {
  background: color-mix(in srgb, var(--danger) 12%, transparent);
}
.ctx-sep {
  @apply mx-2 my-1 h-px bg-line;
}

/* —— 确认 / 提示弹窗 ——
   类名与 Settings.vue 的弹窗同名同款（那份在 scoped 样式里），保证跨视图一致。 */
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
.cbtn:focus-visible {
  @apply focus-ring;
}
.cbtn-cancel {
  @apply border border-line bg-surface text-ink-secondary;
}
.cbtn-cancel:hover {
  @apply bg-surface-hover text-ink;
}
.cbtn-ok {
  @apply bg-danger text-surface-elevated;
}
/* danger 没有加深态 token（原实现同样写死了一个更深的红）：用 color-mix 从
   --danger 与 --bg 派生，深浅主题各自成立，且不引入硬编码色值。 */
.cbtn-ok:hover {
  background: color-mix(in srgb, var(--danger) 85%, var(--bg));
}
.cbtn-primary {
  @apply bg-accent text-surface-elevated;
}
.cbtn-primary:hover {
  @apply bg-accent-hover;
}

/* —— 备注弹窗 —— */
.note-box {
  @apply flex w-[360px] flex-col gap-3.5 rounded-panel border border-line bg-surface-elevated px-5 py-4.5 shadow-panel;
}
.note-close {
  @apply cursor-pointer border-none bg-transparent p-0;
}
.note-close:focus-visible {
  @apply focus-ring;
}
.note-input {
  @apply rounded-chip border border-accent bg-surface px-3 py-2 text-base text-ink outline-none;
}
.note-input:focus-visible {
  @apply focus-ring;
}

/* —— toast —— */
/* Cmd+Q 防误触提示：底部居中悬浮，不拦截键鼠（pointer-events-none），警告色描边 */
.cmdq-toast {
  @apply pointer-events-none fixed bottom-5 left-1/2 z-[300] max-w-[calc(100%-40px)] -translate-x-1/2 whitespace-nowrap rounded-chip border border-warning bg-surface-elevated px-3.5 py-2 text-center text-xs text-ink shadow-card;
}
/* Emoji 复制 / 粘贴反馈 */
.emoji-toast {
  @apply pointer-events-none fixed bottom-10 left-1/2 z-[300] -translate-x-1/2 rounded-chip border border-line bg-surface-elevated px-4 py-2 text-base text-ink shadow-card;
}

/* —— Emoji 视图容器 ——
   隐藏时保持在 paint 管线中（不能用 visibility:hidden / display:none！）：
   visibility:hidden 会让 Chromium 退出该子树 paint pipeline，切回时要一次性
   重绘 150+ emoji span，造成肉眼可见卡顿。opacity:0 + pointer-events:none 则
   子树始终在管线内，切换只是合成层的透明度变化（GPU 完成）。 */
.emoji-main {
  @apply absolute inset-0 z-10 flex flex-col overflow-hidden;
}
.emoji-hidden {
  @apply pointer-events-none z-0 opacity-0;
}

/* —— Vue <Transition name="fade"> ——
   类名前缀由 name 决定，不能改；只重写内容（返回顶部 / 右键菜单 / 三类弹窗 /
   两个 toast 共 6 处使用）。 */
.fade-enter-active,
.fade-leave-active {
  @apply transition-opacity duration-base ease-out;
}
.fade-enter-from,
.fade-leave-to {
  @apply opacity-0;
}

/* —— 浅色主题下的 highlight.js 调色板覆盖 ——
   App.vue 顶部 import 的是 github-dark；浅色底上必须换成 GitHub 官方浅色板，
   否则代码 token 在浅色主题下几乎不可见。下方十六进制值属于 highlight.js 的
   第三方语法配色（DESIGN.md §5：.hljs* 只能覆盖样式），不是设计色 token。
   若要求 SFC 内零色值，可由 style.css 收编为 --hljs-* 变量（Lead 负责）。 */
[data-theme="light"] .hljs { color: #24292e; background: transparent; }
[data-theme="light"] .hljs-doctag,
[data-theme="light"] .hljs-keyword,
[data-theme="light"] .hljs-meta .hljs-keyword,
[data-theme="light"] .hljs-template-tag,
[data-theme="light"] .hljs-template-variable,
[data-theme="light"] .hljs-type,
[data-theme="light"] .hljs-variable.language_ { color: #d73a49; }
[data-theme="light"] .hljs-title,
[data-theme="light"] .hljs-title.class_,
[data-theme="light"] .hljs-title.class_.inherited__,
[data-theme="light"] .hljs-title.function_ { color: #6f42c1; }
[data-theme="light"] .hljs-attr,
[data-theme="light"] .hljs-attribute,
[data-theme="light"] .hljs-literal,
[data-theme="light"] .hljs-meta,
[data-theme="light"] .hljs-number,
[data-theme="light"] .hljs-operator,
[data-theme="light"] .hljs-variable,
[data-theme="light"] .hljs-selector-attr,
[data-theme="light"] .hljs-selector-class,
[data-theme="light"] .hljs-selector-id { color: #005cc5; }
[data-theme="light"] .hljs-regexp,
[data-theme="light"] .hljs-string,
[data-theme="light"] .hljs-meta .hljs-string { color: #032f62; }
[data-theme="light"] .hljs-built_in,
[data-theme="light"] .hljs-symbol { color: #e36209; }
[data-theme="light"] .hljs-comment,
[data-theme="light"] .hljs-code,
[data-theme="light"] .hljs-formula { color: #6a737d; }
[data-theme="light"] .hljs-name,
[data-theme="light"] .hljs-quote,
[data-theme="light"] .hljs-selector-tag,
[data-theme="light"] .hljs-selector-pseudo { color: #22863a; }
[data-theme="light"] .hljs-subst { color: #24292e; }
[data-theme="light"] .hljs-section { color: #005cc5; font-weight: bold; }
[data-theme="light"] .hljs-bullet { color: #735c0f; }
[data-theme="light"] .hljs-emphasis { color: #24292e; font-style: italic; }
[data-theme="light"] .hljs-strong { color: #24292e; font-weight: bold; }
[data-theme="light"] .hljs-addition { color: #22863a; background-color: #f0fff4; }
[data-theme="light"] .hljs-deletion { color: #b31d28; background-color: #ffeef0; }

/* 滚动条已统一收口到 src/style.css（全局统一命中区与内缩 thumb），此处不再覆盖 */
</style>

