<script setup lang="ts">
import { computed, onMounted, onBeforeUnmount } from 'vue'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import ResultPanel from '../components/ResultPanel.vue'
import TableEditor from '../components/TableEditor.vue'
import DocPreview from '../components/DocPreview.vue'
import HistoryList from '../components/HistoryList.vue'
import SettingsPanel from '../components/SettingsPanel.vue'
import PhotoLightbox from '../components/PhotoLightbox.vue'
import OxoIcon from '../components/OxoIcon.vue'
import appIconUrl from '../assets/app-icon.png'
import { api, pickImageFile } from '../core/ipc'
import { store, clonePlain, THEMES, normalizeTheme, applyThemeToDom, showToast } from '../core/store'
import type {
  AppConfig,
  HotkeyConflict,
  LocalModelRuntimeStatus,
  MainOcrPayload,
  UiTheme,
} from '../core/types'

const TABS = [
  { id: 'text', label: '识别翻译', icon: 'translate' },
  { id: 'table', label: '表格', icon: 'table' },
  { id: 'doc', label: '文档', icon: 'doc' },
  { id: 'history', label: '历史记录', icon: 'history' },
  { id: 'settings', label: '设置', icon: 'settings' },
] as const

const appWin = getCurrentWindow()

async function runTranslate(overrideProvider?: string) {
  const t = store.translate
  const src = t.source.trim()
  if (!src) return
  t.running = true
  t.error = ''
  try {
    const res = await api.translateText(
      src,
      t.direction,
      overrideProvider || store.config.translate.provider,
      store.capture.historyId,
    )
    t.output = res.text
    t.provider = res.provider
    t.fromUsed = res.fromUsed
    t.toUsed = res.toUsed
    t.durationMs = res.durationMs
    t.cached = res.cached
    store.cacheCount = await api.getCacheStats().catch(() => store.cacheCount)
  } catch (e) {
    t.error = String(e)
  } finally {
    t.running = false
  }
}

async function startCapture(mode: 'in_place' | 'text' | 'table') {
  try {
    await api.startCaptureSession(mode)
  } catch (e) {
    showToast('启动截屏失败: ' + String(e))
  }
}

async function ocrClipboard() {
  try {
    await api.ocrClipboardImage()
  } catch (e) {
    showToast(String(e))
  }
}

async function ocrOpenFile() {
  const path = await pickImageFile()
  if (!path) return
  try {
    await api.ocrImageFile(path)
  } catch (e) {
    showToast('图片识别失败: ' + String(e))
  }
}

async function convertCurrentToTable() {
  if (!store.capture.ocr) {
    store.activeTab = 'table'
    return
  }
  const tbl = await api.buildTableFromOcr(store.capture.ocr, store.capture.cropId || null)
  if (tbl) {
    store.table.model = tbl
    store.table.sourceText = store.capture.ocr.text
    store.activeTab = 'table'
    showToast(`表格还原：${tbl.nRows} 行 × ${tbl.nCols} 列`)
  } else {
    showToast('未检测到有效表格结构')
  }
}

async function onSaveConfig(newCfg: AppConfig) {
  store.settingsSaving = true
  try {
    const conflicts = await api.saveConfig(newCfg)
    store.config = clonePlain(newCfg)
    applyThemeToDom(newCfg.uiTheme)
    store.translate.direction = newCfg.translate.direction
    store.hotkeyConflicts = conflicts
    showToast(conflicts.length ? '设置已保存（部分热键冲突）' : '设置已保存')
  } catch (e) {
    showToast('保存失败: ' + String(e))
  } finally {
    store.settingsSaving = false
  }
}

async function switchUiTheme(theme: UiTheme) {
  const next = clonePlain(store.config)
  next.uiTheme = theme
  applyThemeToDom(theme)
  store.config = next
  try {
    await api.saveConfig(next)
  } catch {}
}

async function onQuickConfigPatch(patch: Partial<AppConfig['translate']>) {
  const next = clonePlain(store.config)
  Object.assign(next.translate, patch)
  try {
    await api.saveConfig(next)
    store.config = next
  } catch {}
}

async function resolveHotkeyConflictsAuto() {
  const next = clonePlain(store.config)
  next.hotkeys.inPlaceTranslate = 'Ctrl+Shift+Q'
  next.hotkeys.capture = 'Ctrl+Shift+O'
  next.hotkeys.captureTable = 'Ctrl+Shift+B'
  next.hotkeys.translateClipboard = 'Ctrl+Shift+T'
  next.hotkeys.showMain = 'Ctrl+Shift+X'
  await onSaveConfig(next)
}

async function handleGlobalPaste(e: ClipboardEvent) {
  const items = e.clipboardData?.items
  if (!items) return
  for (const item of Array.from(items)) {
    if (item.type.startsWith('image/')) {
      const file = item.getAsFile()
      if (!file) continue
      e.preventDefault()
      const buf = new Uint8Array(await file.arrayBuffer())
      try {
        await api.ocrPastedImageBytes(buf)
        showToast('已识别粘贴的截图')
      } catch (err) {
        showToast('粘贴图片识别失败: ' + String(err))
      }
      return
    }
  }
}

async function minimizeWin() {
  await appWin.minimize()
}

async function hideWin() {
  await api.hideMainWindow().catch(() => appWin.hide())
}

const aiPill = computed(() => {
  const lm = store.localModels
  if (!lm) {
    return {
      stateClass: 'starting',
      label: 'GPU AI 初始化中',
      title: '正在连接本地 PaddleOCR-VL 与 Hy-MT2 服务，点击前往设置详情',
    }
  }
  const states = [lm.ocr, lm.translate].filter((m) => m.enabled)
  if (!states.length) {
    return {
      stateClass: 'muted',
      label: '本地 GPU 已禁用',
      title: '已关闭本地 GPU 模型，点击前往设置启用',
    }
  }
  const anyErr = states.find((m) => m.state === 'error')
  const anyStarting = states.find((m) => m.state === 'starting')
  const allReady = states.every((m) => m.state === 'ready')
  const orphanModel = states.find((m) => m.state === 'ready' && m.pid && !m.managed)
  const anySleeping = states.some((m) => m.state === 'sleeping')
  const vramSum = states.reduce((acc, m) => acc + (m.vramUsedMb || 0), 0)

  if (allReady) {
    return {
      stateClass: orphanModel ? 'starting' : 'ok',
      label: vramSum > 0 ? `GPU AI 就绪 · ${vramSum}MB` : 'GPU AI 就绪',
      title: `${lm.ocr.name}: ${lm.ocr.state}${lm.ocr.pid ? ` (PID ${lm.ocr.pid})` : ''} | ${lm.translate.name}: ${lm.translate.state}${lm.translate.pid ? ` (PID ${lm.translate.pid})` : ''}（点击查看设置）`,
    }
  }
  if (orphanModel) {
    return {
      stateClass: 'starting',
      label: `发现残留后台 · PID ${orphanModel.pid}`,
      title: `检测到未受管残留模型进程 (PID ${orphanModel.pid}) 仍在占用显存，点击打开设置一键出清`,
    }
  }
  if (anyErr && !anyStarting) {
    return {
      stateClass: 'err',
      label: 'GPU 异常 · 已回退',
      title: anyErr.lastError || '本地 GPU 服务启动异常，点击查看日志或路径',
    }
  }
  if (anyStarting) {
    return {
      stateClass: 'starting',
      label: 'GPU 模型加载中',
      title: '正在后台加载 PaddleOCR-VL / Hy-MT2 到显存（期间自动使用 WinRT / 在线路由兜底）',
    }
  }
  if (anySleeping) {
    return {
      stateClass: 'sleeping',
      label: '低耗休眠 · 按需唤醒',
      title: '本地 GPU 模型已休眠（待机零显存，触发截图/识别/翻译时自动按需唤醒）',
    }
  }
  return {
    stateClass: 'muted',
    label: 'GPU 服务未启动',
    title: '点击前往设置管理本地模型',
  }
})

const unlisteners: Array<() => void> = []

onMounted(async () => {
  api.frontendReady('main').catch(() => {})
  window.addEventListener('paste', handleGlobalPaste)

  try {
    const [cfg, langs, health, localModels, secrets, cacheCount, conflicts] = await Promise.all([
      api.getConfig(),
      api.listOcrLanguages(),
      api.getProviderHealth(),
      api.getLocalModelsStatus().catch(() => null),
      api.secretsList(),
      api.getCacheStats(),
      api.getHotkeyConflicts(),
    ])
    cfg.uiTheme = normalizeTheme(cfg.uiTheme)
    store.config = cfg
    applyThemeToDom(cfg.uiTheme)
    store.translate.direction = cfg.translate.direction
    store.ocrLanguages = langs
    store.providerHealth = health
    store.localModels = localModels
    store.secretKeys = secrets
    store.cacheCount = cacheCount
    store.hotkeyConflicts = conflicts
  } catch (e) {
    showToast('初始化配置失败: ' + String(e))
  }

  unlisteners.push(
    await listen<LocalModelRuntimeStatus>('local-models:status', (ev) => {
      store.localModels = ev.payload
    }),
  )

  unlisteners.push(
    await listen<{ cropId: string; cropUrl: string; thumbDataUrl: string; mode: string }>(
      'main:ocr-started',
      (ev) => {
        store.capture.ocrRunning = true
        store.capture.error = ''
        store.capture.cropId = ev.payload.cropId
        store.capture.cropUrl = ev.payload.cropUrl
        store.capture.thumb = ev.payload.thumbDataUrl
        store.capture.ocr = null
        store.capture.looksLikeTable = false
        store.capture.historyId = null
        store.capture.isFavorite = false
        store.activeTab = ev.payload.mode === 'table' ? 'table' : 'text'
      },
    ),
  )

  unlisteners.push(
    await listen<MainOcrPayload>('main:ocr-finished', (ev) => {
      const p = ev.payload
      store.capture.ocrRunning = false
      store.capture.cropId = p.cropId
      store.capture.cropUrl = p.cropUrl
      store.capture.thumb = p.thumbDataUrl
      store.capture.ocr = p.ocr
      store.capture.looksLikeTable = p.looksLikeTable
      store.capture.historyId = p.historyId
      store.capture.isFavorite = false
      store.doc.blocks = p.docBlocks

      if (p.mode === 'table') {
        store.table.model = p.table
        store.table.sourceText = p.ocr.text
        store.activeTab = p.table ? 'table' : 'text'
        showToast(
          p.table
            ? `表格还原：${p.table.nRows} 行 × ${p.table.nCols} 列`
            : '未检出表格结构，已切回识别翻译页',
        )
        if (!p.table) {
          store.translate.source = p.ocr.text
          if (store.config.translate.autoTranslate) runTranslate()
        }
        return
      }

      store.activeTab = 'text'
      store.translate.source = p.ocr.text
      store.translate.output = ''
      if (p.table) {
        store.table.model = p.table
        store.table.sourceText = p.ocr.text
      }
      if (p.looksLikeTable) showToast('检测到表格结构，点击「转为表格」即可编辑导出')
      if (store.config.translate.autoTranslate && p.ocr.text.trim()) {
        runTranslate()
      }
    }),
  )

  unlisteners.push(
    await listen<string>('main:ocr-error', (ev) => {
      store.capture.ocrRunning = false
      store.capture.error = ev.payload
      showToast('识别失败: ' + ev.payload)
    }),
  )

  unlisteners.push(
    await listen<string>('main:clipboard-translate', (ev) => {
      store.activeTab = 'text'
      store.translate.source = ev.payload
      store.translate.output = ''
      store.capture.historyId = null
      runTranslate()
    }),
  )

  unlisteners.push(
    await listen('history:changed', () => {
      store.historyVersion += 1
    }),
  )

  unlisteners.push(
    await listen<HotkeyConflict[]>('hotkey:conflicts', (ev) => {
      store.hotkeyConflicts = ev.payload || []
    }),
  )

  unlisteners.push(
    await listen<string>('app:toast', (ev) => {
      showToast(ev.payload)
    }),
  )

  unlisteners.push(
    await listen('app:hidden-to-tray', () => {
      store.lightbox.open = false
      store.lightbox.url = ''
    }),
  )

  unlisteners.push(
    await listen('app:idle-purged', () => {
      store.lightbox.open = false
      store.lightbox.url = ''
      store.appendBuffer = ''
    }),
  )

  unlisteners.push(
    await appWin.onDragDropEvent(async (ev) => {
      if (ev.payload.type === 'drop' && ev.payload.paths.length > 0) {
        const first = ev.payload.paths[0]
        if (/\.(png|jpe?g|webp|bmp)$/i.test(first)) {
          try {
            await api.ocrImageFile(first)
          } catch (e) {
            showToast('拖入图片识别失败: ' + String(e))
          }
        }
      }
    }),
  )
})

onBeforeUnmount(() => {
  window.removeEventListener('paste', handleGlobalPaste)
  for (const fn of unlisteners) fn()
})
</script>

<template>
  <div class="app-shell">
    <!-- Native Tauri Drag Region Titlebar -->
    <header class="titlebar" data-tauri-drag-region>
      <div class="tb-brand" data-tauri-drag-region>
        <img :src="appIconUrl" alt="OXO OCR" class="tb-brand-icon" draggable="false" />
        <span class="tb-title" data-tauri-drag-region>OXO OCR</span>
        <span class="tb-ver">PRO</span>
      </div>

      <span class="tb-divider" aria-hidden="true"></span>

      <div class="tb-actions">
        <button class="btn btn-primary btn-sm" @click="startCapture('in_place')" title="框选区域直接实时图文翻译">
          <OxoIcon name="translate-region" :size="14" />
          <span>原地翻译</span>
        </button>
        <button class="btn btn-sm" @click="startCapture('text')" title="截图提取文字并翻译">
          <OxoIcon name="capture" :size="14" />
          <span>截图识译</span>
        </button>
        <button class="btn btn-sm" @click="startCapture('table')" title="截图识别表格结构">
          <OxoIcon name="table" :size="14" />
          <span>表格</span>
        </button>
        <button class="btn btn-sm" @click="ocrClipboard" title="粘贴并识别剪贴板图片 (Ctrl+V)">
          <OxoIcon name="paste" :size="14" />
          <span>粘贴识图</span>
        </button>
        <button class="btn btn-sm" @click="ocrOpenFile" title="打开本地图片文件识别">
          <OxoIcon name="image" :size="14" />
          <span>打开图片</span>
        </button>
      </div>

      <div class="tb-theme-switch" role="group" aria-label="切换界面主题">
        <button
          v-for="th in THEMES"
          :key="th.id"
          class="theme-pill"
          :class="{ active: store.config.uiTheme === th.id }"
          :aria-pressed="store.config.uiTheme === th.id"
          :title="th.label + ' — ' + th.subtitle"
          @click="switchUiTheme(th.id)"
        >
          <OxoIcon :name="th.id === 'dark' ? 'moon' : 'sun'" :size="13" />
          <span>{{ th.id === 'dark' ? '暗夜' : '白昼' }}</span>
        </button>
      </div>

      <div class="tb-win-btns">
        <button class="tb-btn" title="最小化" aria-label="最小化窗口" @click="minimizeWin">
          <OxoIcon name="minimize" :size="14" />
        </button>
        <button class="tb-btn close" title="隐藏到托盘" aria-label="隐藏窗口到托盘" @click="hideWin">
          <OxoIcon name="close" :size="14" />
        </button>
      </div>
    </header>

    <nav class="tabs" role="tablist">
      <button
        v-for="t in TABS"
        :key="t.id"
        role="tab"
        :aria-selected="store.activeTab === t.id"
        class="tab"
        :class="{ active: store.activeTab === t.id }"
        @click="store.activeTab = t.id"
      >
        <OxoIcon :name="t.icon" :size="14" />
        <span>{{ t.label }}</span>
      </button>
      <button
        class="ai-status-pill"
        :class="aiPill.stateClass"
        :title="aiPill.title"
        @click="store.activeTab = 'settings'"
      >
        <span class="ai-dot" aria-hidden="true"></span>
        <span>{{ aiPill.label }}</span>
      </button>
      <span class="tab-hint">
        <span class="tab-hint-item"><kbd>{{ store.config.hotkeys.inPlaceTranslate }}</kbd> 原地</span>
        <span class="tab-hint-item"><kbd>{{ store.config.hotkeys.capture }}</kbd> 截图</span>
        <span class="tab-hint-item"><kbd>{{ store.config.hotkeys.captureTable }}</kbd> 表格</span>
        <span class="tab-hint-item"><kbd>{{ store.config.hotkeys.translateClipboard }}</kbd> 译剪贴板</span>
      </span>
    </nav>

    <div v-if="store.hotkeyConflicts.length" class="banner warn">
      <OxoIcon name="alert" :size="15" />
      <span>
        部分热键被其他软件占用（{{ store.hotkeyConflicts.map((c) => c.key).join('、') }}）
      </span>
      <button class="btn btn-sm" @click="resolveHotkeyConflictsAuto">一键切换为 Ctrl+Shift 无冲突组合</button>
    </div>

    <main class="content">
      <ResultPanel
        v-show="store.activeTab === 'text'"
        @translate="runTranslate()"
        @convert-table="convertCurrentToTable"
        @patch-translate-cfg="onQuickConfigPatch"
      />
      <TableEditor v-show="store.activeTab === 'table'" />
      <DocPreview v-show="store.activeTab === 'doc'" />
      <HistoryList v-show="store.activeTab === 'history'" @translate="runTranslate()" />
      <SettingsPanel v-show="store.activeTab === 'settings'" @save="onSaveConfig" />
    </main>

    <PhotoLightbox />

    <transition name="fade">
      <div v-if="store.toast" class="toast">{{ store.toast }}</div>
    </transition>
  </div>
</template>
