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
        // —— 语义表面层（映射 src/style.css 中的 CSS 变量，随主题自动切换）——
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

        // —— 音阶色标：7 个内容类型 = 7 个音级 ——
        pitch: {
          all: 'var(--pitch-all)',
          fav: 'var(--pitch-fav)',
          text: 'var(--pitch-text)',
          image: 'var(--pitch-image)',
          file: 'var(--pitch-file)',
          link: 'var(--pitch-link)',
          code: 'var(--pitch-code)',
        },

        wave: { rest: 'var(--wave-rest)' },
      },

      borderRadius: {
        chip: '8px',
        item: '10px',
        panel: '14px',
        pill: '9999px',
      },

      borderWidth: { hair: '0.5px' },

      boxShadow: {
        panel: '0 12px 32px -8px rgba(0,0,0,.45), 0 2px 8px rgba(0,0,0,.25)',
        card: '0 1px 2px rgba(0,0,0,.18)',
        'glow-accent': '0 0 0 1px var(--accent), 0 0 12px -2px var(--accent)',
        'glow-pitch': '0 0 10px -2px currentColor',
      },

      fontSize: {
        '2xs': ['11px', '16px'],
        xs: ['12px', '17px'],
        sm: ['13px', '19px'],
        base: ['14px', '21px'],
        md: ['15px', '22px'],
        lg: ['16px', '24px'],
      },

      spacing: {
        4.5: '18px',
        13: '52px',
      },

      transitionDuration: {
        fast: '120ms',
        base: '180ms',
        slow: '260ms',
      },

      transitionTimingFunction: {
        out: 'cubic-bezier(.2,.8,.2,1)',
        spring: 'cubic-bezier(.34,1.4,.64,1)',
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
        'bar-grow': {
          from: { transform: 'scaleY(.35)' },
          to: { transform: 'scaleY(1)' },
        },
        'pulse-soft': {
          '0%, 100%': { opacity: '1' },
          '50%': { opacity: '.55' },
        },
      },

      animation: {
        'fade-up': 'fade-up var(--dur-base) var(--ease-out) both',
        'panel-in': 'panel-in var(--dur-fast) var(--ease-out) both',
        'bar-grow': 'bar-grow var(--dur-slow) var(--ease-spring) both',
        'pulse-soft': 'pulse-soft 1.6s ease-in-out infinite',
      },

      fontFamily: {
        sans: ['-apple-system', 'Segoe UI', 'PingFang SC', 'Microsoft YaHei', 'sans-serif'],
        mono: ['ui-monospace', 'SFMono-Regular', 'Consolas', 'monospace'],
      },
    },
  },

  plugins: [
    // 通用部件与工具类注册为插件 —— 而不是写在 style.css 的 @layer 里。
    //
    // 为什么必须这样：Tailwind 的 @apply 只能解析「本文件内定义」的自定义类。
    // SFC 的 <style> 块是独立的 PostCSS 输入，若某个类只定义在 style.css 的
    // @layer 中，SFC 里 `@apply no-drag` 会直接报 "class does not exist"。
    // 注册为插件后，这些类在所有文件中都能被 @apply 引用，且依旧按需生成。
    plugin(function ({ addComponents, addUtilities, theme }) {
      addComponents({
        // 波形条：Arpeggio 的标志性元素。高度由数据驱动（--bar-h），颜色由音级决定（--bar-color）。
        '.waveform-bar': {
          width: '2px',
          height: 'var(--bar-h, 12px)',
          borderRadius: '1px',
          backgroundColor: 'var(--wave-rest)',
          transformOrigin: 'center',
          transition:
            'height var(--dur-slow) var(--ease-out), background-color var(--dur-fast) linear',
        },
        '.waveform-bar--active': {
          backgroundColor: 'var(--bar-color, var(--accent))',
          boxShadow: '0 0 8px -1px var(--bar-color, var(--accent))',
        },
        '.pitch-dot': {
          width: '6px',
          height: '6px',
          borderRadius: '9999px',
          backgroundColor: 'var(--bar-color, var(--accent))',
          flexShrink: '0',
        },
        '.panel-surface': {
          borderRadius: theme('borderRadius.panel'),
          borderWidth: '1px',
          borderColor: 'var(--border)',
          backgroundColor: 'var(--bg-elevated)',
          boxShadow: theme('boxShadow.panel'),
        },
        // 键盘焦点环：只用 box-shadow 模拟 ring + offset（不依赖 ring 工具类，避免 hex 变量的透明度限制）
        '.focus-ring': {
          outline: 'none',
          boxShadow: '0 0 0 1px var(--bg), 0 0 0 3px var(--accent)',
        },
        // 遮罩层：所有弹层/对话框的统一背景（随主题自适应，见 style.css 的 --mask）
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
        // 列表项错峰入场延迟（配合 animate-fade-up 使用）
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
