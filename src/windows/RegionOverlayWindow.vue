<script setup lang="ts">
import { ref, computed, onMounted, onBeforeUnmount } from 'vue'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { api, copyPlainText } from '../core/ipc'
import { fitOverlayBlocks, type FittedBlockStyle } from '../core/typography'
import OxoIcon from '../components/OxoIcon.vue'
import TechScanLoader from '../components/TechScanLoader.vue'
import type { OverlayBlock, OverlayInitPayload } from '../core/types'

const params = new URLSearchParams(window.location.hash.split('?')[1] || '')
const overlayId = params.get('id') || ''

const payload = ref<OverlayInitPayload | null>(null)
const displayMode = ref<'in_place' | 'bilingual'>('in_place')
const glassPreset = ref<'adaptive' | 'dark' | 'light'>('adaptive')
const showGraphicBackdrop = ref(true)
const peeking = ref(false)
const hovered = ref(false)
const pinned = ref(false)
const moved = ref(false)
const clickThrough = ref(false)
const watching = ref(false)
const opacity = ref(1.0)
const toast = ref('')
const winSize = ref({ w: window.innerWidth, h: window.innerHeight })

const isPinOnly = computed(() => payload.value?.mode === 'pin')
const dpr = computed(() => Math.max(1, payload.value?.scaleFactor || window.devicePixelRatio || 1))
const headerCssH = computed(() => {
  const raw = payload.value?.headerPhysH || Math.round(40 * dpr.value)
  return Math.max(36, Math.round(raw / dpr.value))
})

const stageDims = computed(() => {
  const p = payload.value
  const scale = dpr.value
  const hdr = headerCssH.value
  if (!p) {
    return {
      w: Math.max(200, winSize.value.w),
      h: Math.max(56, winSize.value.h - hdr),
    }
  }
  const origW = Math.max(48, p.physRect.w / scale)
  const origH = Math.max(28, p.physRect.h / scale)
  const baseWinW = Math.max(540, origW)
  const baseStageH = Math.max(56, origH)
  const resizedW = winSize.value.w > baseWinW + 3
  const resizedH = Math.abs(winSize.value.h - hdr - baseStageH) > 3 && winSize.value.h > hdr + 40
  return {
    w: resizedW ? winSize.value.w : origW,
    h: resizedH ? Math.max(40, winSize.value.h - hdr) : origH,
  }
})

const stageStyle = computed(() => ({
  width: `${Math.round(stageDims.value.w)}px`,
  height: `${Math.round(stageDims.value.h)}px`,
}))

const fittedMap = computed<Map<number, FittedBlockStyle>>(() => {
  const p = payload.value
  if (!p || !p.blocks.length) return new Map()
  const cropW = Math.max(1, p.ocr?.cropW || p.physRect.w)
  const cropH = Math.max(1, p.ocr?.cropH || p.physRect.h)
  const sx = stageDims.value.w / cropW
  const sy = stageDims.value.h / cropH
  return fitOverlayBlocks(p.blocks, sx, sy, stageDims.value.h)
})

const combinedTranslated = computed(() =>
  (payload.value?.blocks || []).map((b) => b.translatedText || b.sourceText).join('\n'),
)
const combinedSource = computed(() =>
  (payload.value?.blocks || []).map((b) => b.sourceText).join('\n'),
)

const dirLabel = computed(() => {
  const d = payload.value?.direction || 'auto'
  if (d === 'zh') return '译中文'
  if (d === 'en') return '译 EN'
  if (d === 'ja') return '译日文'
  if (d === 'ko') return '译韩文'
  return '中 / 英'
})

const glassLabel = computed(() =>
  glassPreset.value === 'adaptive' ? '自适应玻璃' : glassPreset.value === 'dark' ? '深色玻璃' : '浅色玻璃',
)

function blockGlassStyle(b: OverlayBlock) {
  const fit = fittedMap.value.get(b.id)
  let background = b.bgColor
  let color = b.fgColor
  let borderColor = 'rgba(255, 255, 255, 0.34)'

  if (glassPreset.value === 'dark') {
    background = 'rgba(13, 19, 34, 0.78)'
    color = 'rgb(248, 250, 252)'
    borderColor = 'rgba(148, 163, 184, 0.32)'
  } else if (glassPreset.value === 'light') {
    background = 'rgba(255, 255, 255, 0.80)'
    color = 'rgb(15, 23, 42)'
    borderColor = 'rgba(255, 255, 255, 0.72)'
  } else if (color.includes('248')) {
    borderColor = 'rgba(148, 163, 184, 0.30)'
  }

  return {
    left: (fit?.cssX ?? 0) + 'px',
    top: (fit?.cssY ?? 0) + 'px',
    width: (fit?.cssW ?? 44) + 'px',
    minHeight: (fit?.cssH ?? 20) + 'px',
    maxHeight: (fit?.expandedH ?? 48) + 'px',
    background,
    color,
    borderColor,
    fontSize: (fit?.fontSize ?? 13) + 'px',
    lineHeight: fit?.lineHeight ?? 1.26,
  }
}

function flash(msg: string) {
  toast.value = msg
  setTimeout(() => {
    if (toast.value === msg) toast.value = ''
  }, 1600)
}

function cycleGlassPreset() {
  glassPreset.value =
    glassPreset.value === 'adaptive' ? 'dark' : glassPreset.value === 'dark' ? 'light' : 'adaptive'
  flash('已切换为 ' + glassLabel.value)
}

async function cycleDirection() {
  if (!payload.value) return
  const cur = payload.value.direction
  const next = cur === 'auto' ? 'zh' : cur === 'zh' ? 'en' : 'auto'
  payload.value = { ...payload.value, status: 'loading', direction: next }
  await api.overlayRetranslate(overlayId, next)
}

async function copyTranslated() {
  if (await copyPlainText(combinedTranslated.value)) flash('已复制译文')
}

async function copyOriginal() {
  if (await copyPlainText(combinedSource.value)) flash('已复制原文')
}

async function copyShotImage() {
  if (!payload.value?.cropId) return
  try {
    await api.copyCropToClipboard(payload.value.cropId)
    flash('原截图已复制，可 Ctrl+V 粘贴')
  } catch (e) {
    flash('复制截图失败: ' + String(e))
  }
}

async function togglePin() {
  pinned.value = !pinned.value
  await api.overlaySetPinned(overlayId, pinned.value)
  flash(pinned.value ? '已固定置顶' : '已取消固定')
}

async function toggleClickThrough() {
  clickThrough.value = !clickThrough.value
  await api.overlaySetClickThrough(overlayId, clickThrough.value)
}

async function toggleWatch() {
  watching.value = !watching.value
  try {
    await api.overlayToggleWatch(overlayId, watching.value)
    flash(watching.value ? '实时图文追踪已开启' : '实时追踪已停止')
  } catch (e) {
    watching.value = false
    flash(String(e))
  }
}

async function sendToMain(mode: 'text' | 'table' = 'text') {
  await api.overlaySendToMain(overlayId, mode)
}

async function startDrag() {
  moved.value = true
  pinned.value = true
  await api.overlaySetPinned(overlayId, true)
  try {
    await getCurrentWindow().startDragging()
  } catch {}
}

function onHeaderMouseDown(e: MouseEvent) {
  const target = e.target as HTMLElement | null
  if (target?.closest('button, select, input')) return
  startDrag()
}

function onWheel(e: WheelEvent) {
  if (!e.ctrlKey && !isPinOnly.value) return
  e.preventDefault()
  const delta = e.deltaY < 0 ? 0.08 : -0.08
  opacity.value = Math.max(0.25, Math.min(1.0, Math.round((opacity.value + delta) * 100) / 100))
}

async function closeOverlay() {
  await api.overlayClose(overlayId)
}

function onKeyDown(e: KeyboardEvent) {
  if (e.key === 'Escape') {
    e.preventDefault()
    closeOverlay()
  } else if (e.code === 'Space' && !isPinOnly.value) {
    e.preventDefault()
    peeking.value = true
  }
}

function onKeyUp(e: KeyboardEvent) {
  if (e.code === 'Space') peeking.value = false
}

function onResize() {
  winSize.value = { w: window.innerWidth, h: window.innerHeight }
}

let unlistenUpdate: (() => void) | null = null
let unlistenCT: (() => void) | null = null

onMounted(async () => {
  api.frontendReady('overlay').catch(() => {})
  window.addEventListener('keydown', onKeyDown)
  window.addEventListener('keyup', onKeyUp)
  window.addEventListener('resize', onResize)

  try {
    const cfg = await api.getConfig()
    displayMode.value = cfg.overlay.defaultStyle === 'bilingual' ? 'bilingual' : 'in_place'
    glassPreset.value = cfg.overlay.glassPreset || 'adaptive'
  } catch {}

  if (overlayId) {
    const init = await api.getOverlayPayload(overlayId)
    if (init) {
      payload.value = init
      if (init.mode === 'pin') pinned.value = true
    }
  }

  unlistenUpdate = await listen<OverlayInitPayload>('overlay:updated', (ev) => {
    payload.value = ev.payload
  })
  unlistenCT = await listen<boolean>('overlay:click-through-changed', (ev) => {
    clickThrough.value = ev.payload
    if (!ev.payload) flash('已解除鼠标穿透')
  })
})

onBeforeUnmount(() => {
  window.removeEventListener('keydown', onKeyDown)
  window.removeEventListener('keyup', onKeyUp)
  window.removeEventListener('resize', onResize)
  unlistenUpdate?.()
  unlistenCT?.()
})
</script>

<template>
  <div
    class="ov-root"
    :class="{
      'is-hovered': hovered,
      'is-peeking': peeking,
      'is-loading': payload?.status === 'loading',
      'is-pin': isPinOnly,
    }"
    @mouseenter="hovered = true"
    @mouseleave="hovered = false; peeking = false"
    @wheel="onWheel"
  >
    <!-- Dedicated Control Header Bar strictly ABOVE the translation content area (never covers text) -->
    <header class="ov-header" :style="{ height: headerCssH + 'px' }">
      <div class="ov-bar" @mousedown="onHeaderMouseDown">
        <button class="ov-drag" title="按住拖拽移动浮层（拖出后自动贴图）" aria-label="拖拽移动浮层" @mousedown.prevent.stop="startDrag">
          <OxoIcon name="grip" :size="13" />
        </button>

        <template v-if="!isPinOnly">
          <span class="ov-sep" aria-hidden="true"></span>
          <button
            class="ov-btn"
            :class="{ on: displayMode === 'bilingual' }"
            :aria-pressed="displayMode === 'bilingual'"
            @click="displayMode = displayMode === 'in_place' ? 'bilingual' : 'in_place'"
            title="切换：毛玻璃原地框 / 双语对照浮层"
          >
            <OxoIcon name="bilingual" :size="12" />
            <span>{{ displayMode === 'in_place' ? '双语' : '原地' }}</span>
          </button>
          <button class="ov-btn" @click="cycleGlassPreset" :title="'切换毛玻璃风格：' + glassLabel">
            <OxoIcon name="glass" :size="12" />
            <span>{{ glassPreset === 'adaptive' ? '玻璃' : glassPreset === 'dark' ? '暗玻' : '亮玻' }}</span>
          </button>
          <button
            class="ov-btn"
            :class="{ on: showGraphicBackdrop }"
            :aria-pressed="showGraphicBackdrop"
            @click="showGraphicBackdrop = !showGraphicBackdrop"
            title="切换图文背景：冻结原图 vs 纯透视实时背景"
          >
            <OxoIcon name="backdrop" :size="12" />
            <span>图文</span>
          </button>
          <button
            class="ov-btn icon-only"
            aria-label="悬停或按住 Space 对比原图"
            @mouseenter="peeking = true"
            @mouseleave="peeking = false"
            title="悬停或按住 Space 对比原图"
          >
            <OxoIcon name="eye" :size="13" />
          </button>
          <button class="ov-btn" @click="cycleDirection" title="切换中英翻译方向">
            <OxoIcon name="swap" :size="12" />
            <span>{{ dirLabel }}</span>
          </button>
          <span class="ov-sep" aria-hidden="true"></span>
          <button class="ov-btn" @click="copyTranslated" title="复制译文">
            <OxoIcon name="copy" :size="12" />
            <span>译文</span>
          </button>
          <button class="ov-btn" @click="copyShotImage" title="复制原截图到剪贴板">
            <OxoIcon name="copy-image" :size="12" />
            <span>截图</span>
          </button>
          <button
            class="ov-btn icon-only"
            :class="{ on: watching }"
            :aria-pressed="watching"
            aria-label="实时监控区域图文变化并自动翻译"
            @click="toggleWatch"
            title="实时监控区域图文变化并自动翻译"
          >
            <OxoIcon name="watch" :size="13" />
          </button>
          <button
            class="ov-btn icon-only"
            :class="{ on: clickThrough }"
            :aria-pressed="clickThrough"
            aria-label="鼠标穿透 (Alt+Shift+P 解除)"
            @click="toggleClickThrough"
            title="鼠标穿透 (Alt+Shift+P 解除)"
          >
            <OxoIcon name="ghost" :size="13" />
          </button>
        </template>

        <span class="ov-sep" aria-hidden="true"></span>
        <button
          class="ov-btn icon-only"
          :class="{ on: pinned }"
          :aria-pressed="pinned"
          aria-label="固定置顶"
          @click="togglePin"
          title="固定置顶"
        >
          <OxoIcon name="pin" :size="13" :filled="pinned" />
        </button>
        <button class="ov-btn icon-only" aria-label="发送到主窗口编辑导出" @click="sendToMain('text')" title="发送到主窗口编辑/导出">
          <OxoIcon name="send-out" :size="13" />
        </button>
        <span v-if="payload && !isPinOnly && payload.status === 'ready'" class="ov-meta tabular">
          {{ payload.provider }} · {{ payload.ocrMs + payload.translateMs }}ms
        </span>
        <button class="ov-btn icon-only close" aria-label="关闭浮层 (Esc)" @click="closeOverlay" title="关闭 (Esc)">
          <OxoIcon name="close" :size="13" />
        </button>
      </div>
    </header>

    <!-- Translation Content Area STRICTLY BELOW header bar -->
    <main class="ov-stage" :style="[stageStyle, { opacity }]">
      <img
        v-if="payload && (isPinOnly || moved || showGraphicBackdrop)"
        class="ov-backdrop"
        :src="payload.cropUrl"
        draggable="false"
        alt=""
      />

      <TechScanLoader
        v-if="payload?.status === 'loading'"
        variant="overlay"
        mode="in_place"
        :compact="stageDims.w < 230 || stageDims.h < 96"
        :title="displayMode === 'bilingual' ? '双语光学解析中' : '选区图文解析中'"
        subtitle="PaddleOCR-VL · Hy-MT2"
      />

      <div v-else-if="payload?.error && !payload.blocks.length" class="ov-empty-notice">
        <span>{{ payload.error }}</span>
        <button class="ov-mini-btn" @click="closeOverlay">关闭 Esc</button>
      </div>

      <!-- MODE 1: Smart In-Place Frosted Glass Rounded Frames -->
      <template v-else-if="payload && !isPinOnly && displayMode === 'in_place'">
        <div
          v-for="b in payload.blocks"
          :key="b.id"
          class="ov-block ov-frosted"
          :class="{ 'is-clipped': fittedMap.get(b.id)?.clipped }"
          :style="blockGlassStyle(b)"
          :title="b.translatedText + '\n---\n' + b.sourceText"
        >
          {{ b.translatedText || b.sourceText }}
        </div>
      </template>

      <!-- MODE 2: Bilingual Frosted Glass Card -->
      <div
        v-else-if="payload && !isPinOnly && displayMode === 'bilingual'"
        class="ov-bilingual"
        :class="'glass-' + glassPreset"
      >
        <div v-for="b in payload.blocks" :key="b.id" class="ov-bi-item">
          <div class="ov-bi-dst">{{ b.translatedText }}</div>
          <div class="ov-bi-src">{{ b.sourceText }}</div>
        </div>
      </div>

      <div v-if="toast" class="ov-toast">{{ toast }}</div>
    </main>
  </div>
</template>
