import { reactive } from 'vue'
import type {
  AppConfig,
  DocBlock,
  HotkeyConflict,
  LocalModelRuntimeStatus,
  OcrLangPack,
  OcrResult,
  ProviderHealthInfo,
  TableModel,
  UiTheme,
} from './types'

export const THEMES: Array<{
  id: UiTheme
  label: string
  subtitle: string
  swatchBg: string
  swatchSurface: string
  swatchAccent: string
}> = [
  {
    id: 'dark',
    label: '暗夜光学',
    subtitle: '深墨冷灰机身 · 光学青蓝准星 · 低眩光护眼',
    swatchBg: '#090c11',
    swatchSurface: '#131a24',
    swatchAccent: '#38bdf8',
  },
  {
    id: 'light',
    label: '白昼镜面',
    subtitle: '光学瓷白基底 · 校准钴青交互 · 昼间高对比',
    swatchBg: '#f3f6fa',
    swatchSurface: '#ffffff',
    swatchAccent: '#0369a1',
  },
]

export function normalizeTheme(raw?: string | null): UiTheme {
  return raw === 'light' || raw === 'frost' ? 'light' : 'dark'
}

export const DEFAULT_CONFIG: AppConfig = {
  version: 7,
  autostart: false,
  uiTheme: 'dark',
  localAiLazyStart: true,
  localAiIdleUnloadMinutes: 3,
  hotkeys: {
    inPlaceTranslate: 'Alt+Q',
    capture: 'Alt+O',
    captureTable: 'Alt+B',
    translateClipboard: 'Alt+T',
    showMain: 'Alt+X',
    unlockClickThrough: 'Alt+Shift+P',
  },
  ocr: {
    engine: 'paddleocr_vl',
    localLang: 'auto',
    upscaleSmall: true,
    localHttpUrl: 'http://127.0.0.1:1224/api/ocr',
    visionBaseUrl: 'https://api.openai.com/v1',
    visionModel: 'gpt-4o-mini',
    paddleVlEnabled: true,
    paddleVlAutoStart: true,
    paddleVlUrl: 'http://127.0.0.1:18181',
    paddleVlModelDir: 'C:\\Users\\NO boy\\Downloads\\models\\PaddlePaddle--PaddleOCR-VL-1.8',
    paddleVlPythonPath: '',
    fallbackToWinrt: true,
  },
  translate: {
    provider: 'auto',
    direction: 'auto',
    autoTranslate: true,
    localNmtEnabled: false,
    localNmtUrl: 'http://127.0.0.1:8989/translate',
    llmBaseUrl: 'https://api.deepseek.com/v1',
    llmModel: 'deepseek-chat',
    hyMt2Enabled: true,
    hyMt2AutoStart: true,
    hyMt2Url: 'http://127.0.0.1:18182',
    hyMt2ModelDir: 'C:\\Users\\NO boy\\Downloads\\models\\Tencent-Hunyuan--Hy-MT2-1.8B-GGUF',
  },
  capture: {
    maskOpacity: 0.35,
    defaultMode: 'in_place',
    showMagnifier: true,
  },
  overlay: {
    defaultStyle: 'in_place',
    glassPreset: 'adaptive',
    watchIntervalMs: 500,
  },
  history: {
    enabled: true,
    maxRecords: 50,
    retentionDays: 30,
  },
}

export function clonePlain<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T
}

export const store = reactive({
  activeTab: 'text' as 'text' | 'table' | 'doc' | 'history' | 'settings',
  config: clonePlain(DEFAULT_CONFIG) as AppConfig,
  ocrLanguages: [] as OcrLangPack[],
  providerHealth: [] as ProviderHealthInfo[],
  localModels: null as LocalModelRuntimeStatus | null,
  hotkeyConflicts: [] as HotkeyConflict[],
  secretKeys: [] as string[],
  cacheCount: 0,
  showRefPhoto: true,
  lightbox: {
    open: false,
    url: '',
    title: '',
    historyId: null as number | null,
  },
  capture: {
    ocrRunning: false,
    error: '',
    cropId: '',
    cropUrl: '',
    thumb: '',
    ocr: null as OcrResult | null,
    looksLikeTable: false,
    historyId: null as number | null,
    isFavorite: false,
  },
  translate: {
    source: '',
    output: '',
    provider: '',
    durationMs: 0,
    cached: false,
    running: false,
    error: '',
    direction: 'auto' as 'auto' | 'zh' | 'en' | 'ja' | 'ko',
    fromUsed: '',
    toUsed: '',
  },
  table: {
    model: null as TableModel | null,
    sourceText: '',
  },
  doc: {
    blocks: [] as DocBlock[],
  },
  appendBuffer: '',
  historyVersion: 0,
  settingsSaving: false,
  toast: '',
})

export function applyThemeToDom(theme?: string | null) {
  if (typeof document !== 'undefined') {
    document.documentElement.dataset.theme = normalizeTheme(theme)
  }
}

export function openLightbox(url: string, title = '原始识别截图', historyId: number | null = null) {
  if (!url) return
  store.lightbox.url = url
  store.lightbox.title = title
  store.lightbox.historyId = historyId
  store.lightbox.open = true
}

export function closeLightbox() {
  store.lightbox.open = false
}

let toastTimer: ReturnType<typeof setTimeout> | null = null
export function showToast(msg: string, ms = 2600) {
  store.toast = msg
  if (toastTimer) clearTimeout(toastTimer)
  toastTimer = setTimeout(() => {
    store.toast = ''
  }, ms)
}
