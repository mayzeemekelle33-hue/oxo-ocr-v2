import { invoke } from '@tauri-apps/api/core'
import { writeText, readText } from '@tauri-apps/plugin-clipboard-manager'
import { save, open } from '@tauri-apps/plugin-dialog'
import type {
  AppConfig,
  CaptureSessionMeta,
  DocBlock,
  HistoryRecord,
  HotkeyConflict,
  IdlePurgeReport,
  LocalModelRuntimeStatus,
  OcrLangPack,
  OcrResult,
  OverlayInitPayload,
  ProviderHealthInfo,
  Rect,
  TableModel,
  TranslateResult,
} from './types'

export const api = {
  startCaptureSession: (triggerMode: string) =>
    invoke<CaptureSessionMeta>('start_capture_session', { triggerMode }),

  switchCaptureMonitor: (monitorIndex: number, triggerMode: string) =>
    invoke<CaptureSessionMeta>('switch_capture_monitor', { monitorIndex, triggerMode }),

  getActiveCaptureSession: () =>
    invoke<CaptureSessionMeta | null>('get_active_capture_session'),

  confirmSelection: (
    sessionId: string,
    physRect: Rect,
    action: 'in_place' | 'text' | 'table' | 'pin' | 'copy',
  ) => invoke<string>('confirm_selection', { sessionId, physRect, action }),

  cancelSelection: () => invoke<void>('cancel_selection'),

  getOverlayPayload: (overlayId: string) =>
    invoke<OverlayInitPayload | null>('get_overlay_payload', { overlayId }),

  overlayRetranslate: (overlayId: string, direction: string, provider?: string) =>
    invoke<void>('overlay_retranslate', { overlayId, direction, provider: provider || null }),

  overlaySetClickThrough: (overlayId: string, enabled: boolean) =>
    invoke<void>('overlay_set_click_through', { overlayId, enabled }),

  overlaySetPinned: (overlayId: string, pinned: boolean) =>
    invoke<void>('overlay_set_pinned', { overlayId, pinned }),

  overlayToggleWatch: (overlayId: string, enabled: boolean) =>
    invoke<void>('overlay_toggle_watch', { overlayId, enabled }),

  overlaySendToMain: (overlayId: string, targetMode?: string) =>
    invoke<void>('overlay_send_to_main', { overlayId, targetMode: targetMode || null }),

  overlayClose: (overlayId: string) => invoke<void>('overlay_close', { overlayId }),

  unlockAllClickThrough: () => invoke<void>('unlock_all_click_through'),

  reOcrCrop: (cropId: string, opts?: { engine?: string; lang?: string; mode?: string }) =>
    invoke<void>('re_ocr_crop', {
      cropId,
      engine: opts?.engine || null,
      lang: opts?.lang || null,
      mode: opts?.mode || null,
    }),

  ocrClipboardImage: () => invoke<void>('ocr_clipboard_image'),

  ocrPastedImageBytes: (bytes: Uint8Array) =>
    invoke<void>('ocr_pasted_image_bytes', { bytes: Array.from(bytes) }),

  copyCropToClipboard: (cropId: string) => invoke<void>('copy_crop_to_clipboard', { cropId }),

  ocrImageFile: (path: string) => invoke<void>('ocr_image_file', { path }),

  translateText: (text: string, direction: string, provider?: string, historyId?: number | null) =>
    invoke<TranslateResult>('translate_text', {
      text,
      direction,
      provider: provider || null,
      historyId: historyId ?? null,
    }),

  buildTableFromOcr: (ocrResult: OcrResult, cropId?: string | null) =>
    invoke<TableModel | null>('build_table_from_ocr', { ocrResult, cropId: cropId || null }),

  buildDocFromOcr: (ocrResult: OcrResult, cropId?: string | null) =>
    invoke<DocBlock[]>('build_doc_from_ocr', { ocrResult, cropId: cropId || null }),

  writeHtmlClipboard: (html: string) => invoke<void>('write_html_clipboard', { html }),

  saveBinaryFile: (path: string, bytes: Uint8Array) =>
    invoke<void>('save_binary_file', { path, bytes: Array.from(bytes) }),

  getConfig: () => invoke<AppConfig>('get_config'),

  saveConfig: (newConfig: AppConfig) => invoke<HotkeyConflict[]>('save_config', { newConfig }),

  getHotkeyConflicts: () => invoke<HotkeyConflict[]>('get_hotkey_conflicts'),

  pauseHotkeys: (paused: boolean) => invoke<void>('pause_hotkeys', { paused }),

  listOcrLanguages: () => invoke<OcrLangPack[]>('list_ocr_languages'),

  getProviderHealth: () => invoke<ProviderHealthInfo[]>('get_provider_health'),

  getLocalModelsStatus: () => invoke<LocalModelRuntimeStatus>('get_local_models_status'),

  restartLocalModels: () => invoke<LocalModelRuntimeStatus>('restart_local_models'),

  sleepLocalModels: () => invoke<LocalModelRuntimeStatus>('sleep_local_models'),

  purgeIdleBackground: () => invoke<IdlePurgeReport>('purge_idle_background'),

  wakeLocalModels: () => invoke<LocalModelRuntimeStatus>('wake_local_models'),

  hideMainWindow: () => invoke<void>('hide_main_window'),

  historyQuery: (opts?: { kind?: string; search?: string; onlyFavorites?: boolean; limit?: number }) =>
    invoke<HistoryRecord[]>('history_query', {
      kind: opts?.kind || null,
      search: opts?.search || null,
      onlyFavorites: opts?.onlyFavorites ?? false,
      limit: opts?.limit ?? 150,
    }),

  historyToggleFavorite: (id: number) =>
    invoke<boolean>('history_toggle_favorite', { id }),

  historyGetOriginalImage: (id: number) =>
    invoke<string>('history_get_original_image', { id }),

  copyHistoryImageToClipboard: (id: number) =>
    invoke<void>('copy_history_image_to_clipboard', { id }),

  historyDelete: (id: number) => invoke<void>('history_delete', { id }),

  historyClear: (keepFavorites = true) =>
    invoke<void>('history_clear', { keepFavorites }),

  secretsSet: (key: string, value: string) => invoke<void>('secrets_set', { key, value }),

  secretsList: () => invoke<string[]>('secrets_list'),

  clearTranslateCache: () => invoke<void>('clear_translate_cache'),

  getCacheStats: () => invoke<number>('get_cache_stats'),

  frontendReady: (windowName: string) => invoke<void>('frontend_ready', { windowName }),

  exitApp: () => invoke<void>('exit_app'),
}

export async function copyPlainText(text: string): Promise<boolean> {
  if (!text) return false
  try {
    await writeText(text)
    return true
  } catch {
    try {
      await navigator.clipboard.writeText(text)
      return true
    } catch {
      return false
    }
  }
}

export async function readClipboardText(): Promise<string> {
  try {
    return (await readText()) || ''
  } catch {
    return ''
  }
}

export async function pickSaveFile(defaultName: string, ext: string): Promise<string | null> {
  const path = await save({
    defaultPath: defaultName,
    filters: [{ name: ext.toUpperCase(), extensions: [ext] }],
  })
  return typeof path === 'string' && path ? path : null
}

export async function pickImageFile(): Promise<string | null> {
  const path = await open({
    multiple: false,
    filters: [{ name: 'Images', extensions: ['png', 'jpg', 'jpeg', 'webp', 'bmp'] }],
  })
  return typeof path === 'string' && path ? path : null
}
