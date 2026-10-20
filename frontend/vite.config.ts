import {defineConfig} from 'vite'
import vue from '@vitejs/plugin-vue'

// 读取环境变量（不依赖 @types/node，避免 tsconfig 类型问题）
const env = (globalThis as {process?: {env?: Record<string, string | undefined>}}).process?.env
const watchBuild = env?.ARPEGGIO_WATCH === '1'

// https://vitejs.dev/config/
export default defineConfig({
  plugins: [vue()],
  build: {
    // Prevent Vite from inlining small assets (like the ~700 B Fluent SVGs
    // used for hover previews) as data-URIs into the JS bundle. Without
    // this, the ~3000 emoji SVGs would balloon the main chunk by ~5 MB of
    // base64 data. As external files they're only fetched when the browser
    // actually renders an <img src="...">.
    assetsInlineLimit: 0,

    // 开发时用 `vite build --watch`（见 scripts/dev.ps1），由 `wails dev -assetdir`
    // 直接提供 dist。默认 emptyOutDir 会在每次重建前清空 dist，导致重建瞬间
    // dist/index.html 缺失，窗口显示 "index.html not found"。
    // 因此 watch 模式（脚本会设 ARPEGGIO_WATCH=1）保留旧文件，保证 dist 始终可服务；
    // 正常生产构建（wails build / npm run build）仍清空，避免旧产物残留。
    emptyOutDir: !watchBuild,
  },
})
