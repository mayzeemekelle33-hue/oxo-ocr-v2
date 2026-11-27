export interface Rect {
  x: number
  y: number
  w: number
  h: number
}

export interface MonitorInfo {
  index: number
  name: string
  x: number
  y: number
  w: number
  h: number
  relX: number
  relY: number
  scaleFactor: number
  primary: boolean
}

export interface CaptureSessionMeta {
  sessionId: string
  triggerMode: 'in_place' | 'text' | 'table' | 'pin'
  virtualBounds: Rect
  activeMonitorIndex: number
  captureBounds: Rect
  cursorX: number
  cursorY: number
  monitors: MonitorInfo[]
  captureMs: number
  imageUrl: string
}

export interface OcrWord {
  text: string
  x: number
  y: number
  w: number
  h: number
}

export interface OcrLine {
  text: string
  x: number
  y: number
  w: number
  h: number
  words: OcrWord[]
  confidence: number
}

export interface OcrResult {
  engine: string
  lang: string
  durationMs: number
  text: string
  lines: OcrLine[]
  cropW: number
  cropH: number
}

export interface OcrLangPack {
  tag: string
  displayName: string
}

export interface OverlayBlock {
  id: number
  x: number
  y: number
  w: number
  h: number
  origLineCount: number
  avgLineHeight: number
  sourceText: string
  translatedText: string
  detectedLang: string
  bgColor: string
  fgColor: string
  isNoisyBg: boolean
  skipTranslate: boolean
  cached: boolean
}

export interface OverlayInitPayload {
  overlayId: string
  cropId: string
  cropUrl: string
  physRect: Rect
  scaleFactor: number
  headerPhysH: number
  mode: 'in_place' | 'pin'
  direction: 'auto' | 'zh' | 'en'
  ocr: OcrResult | null
  blocks: OverlayBlock[]
  provider: string
  ocrMs: number
  translateMs: number
  status: 'loading' | 'ready' | 'error'
  error: string | null
}

export interface TranslateResult {
  text: string
  provider: string
  fromUsed: string
  toUsed: string
  durationMs: number
  cached: boolean
}

export interface TableCell {
  r: number
  c: number
  rowSpan: number
  colSpan: number
  text: string
}

export interface TableModel {
  nRows: number
  nCols: number
  cells: TableCell[]
}

export interface DocBlock {
  kind: 'h1' | 'h2' | 'h3' | 'p' | 'li-ul' | 'li-ol' | 'table'
  text: string
  items: string[]
  table?: TableModel | null
}

export interface MainOcrPayload {
  cropId: string
  cropUrl: string
  thumbDataUrl: string
  mode: string
  ocr: OcrResult
  table: TableModel | null
  looksLikeTable: boolean
  docBlocks: DocBlock[]
  historyId: number | null
}

export interface HistoryRecord {
  id: number
  createdAt: number
  kind: string
  sourceText: string
  translatedText: string
  engine: string
  provider: string
  durationMs: number
  thumbDataUrl: string
  hasOriginalImage: boolean
  ocrJson: string | null
  isFavorite: boolean
}

export interface HotkeyConflict {
  id: string
  key: string
  error: string
}

export interface ProviderHealthInfo {
  id: string
  healthy: boolean
  ewmaMs: number
  lastError: string | null
}

export type UiTheme = 'dark' | 'light'

export interface AppConfig {
  version: number
  autostart: boolean
  uiTheme: UiTheme
  hotkeys: {
    inPlaceTranslate: string
    capture: string
    captureTable: string
    translateClipboard: string
    showMain: string
    unlockClickThrough: string
  }
  ocr: {
    engine: 'winrt' | 'local_http' | 'baidu' | 'vision_llm'
    localLang: string
    upscaleSmall: boolean
    localHttpUrl: string
    visionBaseUrl: string
    visionModel: string
  }
  translate: {
    provider: 'auto' | 'local_nmt' | 'youdao' | 'edge' | 'google' | 'mymemory' | 'llm'
    direction: 'auto' | 'zh' | 'en'
    autoTranslate: boolean
    localNmtEnabled: boolean
    localNmtUrl: string
    llmBaseUrl: string
    llmModel: string
  }
  capture: {
    maskOpacity: number
    defaultMode: 'in_place' | 'text' | 'table'
    showMagnifier: boolean
  }
  overlay: {
    defaultStyle: 'in_place' | 'bilingual'
    glassPreset: 'adaptive' | 'dark' | 'light'
    watchIntervalMs: number
  }
  history: {
    enabled: boolean
    maxRecords: number
    retentionDays: number
  }
}
