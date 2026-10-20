import plugin from 'tailwindcss/plugin'

/** @type {import('tailwindcss').Config} */
export default {
  content: ['./index.html', './src/**/*.{vue,ts}'],

  // 主题切换沿用 <html data-theme="dark|light">，因此 dark: 绑定该属性而非系统偏好。
  darkMode: ['selector', '[data-theme="dark"]'],

  corePlugins: {
    // preflight 保持关闭：全局基础样式由 src/style.css 的 @layer base 显式接管，
    // 避免 Tailwind 的重置与 Wails 窗口/拖拽相关样式相互干扰。
    preflight: false,
  },

  theme: {
    extend: {
      colors: {
        // —— Fluent 语义表面层（映射 src/style.css 的 CSS 变量，随主题自动切换）——
        surface: {
          DEFAULT: 'var(--bg)',
          elevated: 'var(--bg-elevated)',
          hover: 'var(--bg-hover)',
          active: 'var(--bg-active)',
          sidebar: 'var(--bg-sidebar)',
          statusbar: 'var(--bg-statusbar)',
        },
        line: {
          DEFAULT: 'var(--border)',
          light: 'var(--border-light)',
        },
        ink: {
          DEFAULT: 'var(--text)',
          secondary: 'var(--text-secondary)',
          muted: 'var(--text-muted)',
        },
        accent: {
          DEFAULT: 'var(--accent)',
          hover: 'var(--accent-hover)',
        },
        danger: 'var(--danger)',
        warning: 'var(--warning)',
        success: 'var(--success)',
        scrollbar: 'var(--scrollbar)',
      },

      // Fluent 圆角：控件 4px、卡片与浮层 8px、胶囊 9999
      borderRadius: {
        chip: '4px',
        item: '8px',
        panel: '8px',
        pill: '9999px',
      },

      borderWidth: { hair: '0.5px' },

      // Fluent 克制阴影：卡片基本靠描边，浮层用两层柔和投影
      boxShadow: {
        panel: '0 8px 16px rgba(0,0,0,.14), 0 0 2px rgba(0,0,0,.12)',
        card: '0 1px 2px rgba(0,0,0,.08)',
        'glow-accent': '0 0 0 1px var(--accent)',
      },

      // Fluent 字号阶梯：12 为主文本、14 为标题、20 为大标题
      fontSize: {
        '2xs': ['11px', '14px'],
        xs: ['12px', '16px'],
        sm: ['13px', '18px'],
        base: ['14px', '20px'],
        md: ['16px', '22px'],
        lg: ['20px', '26px'],
      },

      spacing: {
        4.5: '18px',
        13: '52px',
      },

      transitionDuration: {
        fast: '100ms',
        base: '150ms',
        slow: '250ms',
      },

      transitionTimingFunction: {
        out: 'cubic-bezier(.1,.9,.2,1)',
        spring: 'cubic-bezier(.3,.9,.4,1)',
      },

      keyframes: {
        'fade-up': {
          from: { opacity: '0', transform: 'translateY(4px)' },
          to: { opacity: '1', transform: 'none' },
        },
        'panel-in': {
          from: { opacity: '0', transform: 'translateY(-6px) scale(.995)' },
          to: { opacity: '1', transform: 'none' },
        },
        'pulse-soft': {
          '0%, 100%': { opacity: '1' },
          '50%': { opacity: '.55' },
        },
      },

      animation: {
        'fade-up': 'fade-up var(--dur-base) var(--ease-out) both',
        'panel-in': 'panel-in var(--dur-fast) var(--ease-out) both',
        'pulse-soft': 'pulse-soft 1.6s ease-in-out infinite',
      },

      fontFamily: {
        sans: [
          'Segoe UI Variable Text',
          'Segoe UI Variable',
          'Segoe UI',
          '-apple-system',
          'PingFang SC',
          'Microsoft YaHei',
          'sans-serif',
        ],
        mono: ['Cascadia Code', 'Cascadia Mono', 'Consolas', 'ui-monospace', 'monospace'],
      },
    },
  },

  plugins: [
    // 通用部件注册为插件（SFC 的 <style> 里 @apply 只能解析「本文件内」或插件注册的类）
    plugin(function ({ addComponents, addUtilities }) {
      addComponents({
        // Fluent 面板：8px 圆角 + 1px 描边 + 轻阴影
        '.panel-surface': {
          borderRadius: '8px',
          borderWidth: '1px',
          borderColor: 'var(--border)',
          backgroundColor: 'var(--bg-elevated)',
          boxShadow: '0 8px 16px rgba(0,0,0,.14), 0 0 2px rgba(0,0,0,.12)',
        },
        // Fluent 焦点环：2px 实线强调色外描边（不是 ring 阴影）
        '.focus-ring': {
          outline: '2px solid var(--accent)',
          outlineOffset: '1px',
        },
        // 弹层遮罩
        '.scrim': {
          backgroundColor: 'var(--mask)',
        },
      })

      addUtilities({
        '.tnum': { fontVariantNumeric: 'tabular-nums' },
        '.no-drag': {
          '--wails-draggable': 'no-drag',
          '-webkit-app-region': 'no-drag',
        },
        '.stagger-1': { animationDelay: '20ms' },
        '.stagger-2': { animationDelay: '40ms' },
        '.stagger-3': { animationDelay: '60ms' },
        '.stagger-4': { animationDelay: '80ms' },
        '.stagger-5': { animationDelay: '100ms' },
        '.stagger-6': { animationDelay: '120ms' },
      })
    }),
  ],
}
