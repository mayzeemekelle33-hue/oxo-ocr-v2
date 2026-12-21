<script setup lang="ts">
import { ref, computed, onMounted, onBeforeUnmount } from 'vue'
import { listen } from '@tauri-apps/api/event'
import { api } from '../core/ipc'
import OxoIcon from '../components/OxoIcon.vue'
import type { CaptureSessionMeta, Rect } from '../core/types'

const session = ref<CaptureSessionMeta | null>(null)
const maskOpacity = ref(0.35)
const showMagnifier = ref(true)
const stage = ref<HTMLElement | null>(null)
const imgEl = ref<HTMLImageElement | null>(null)
const loupeCanvas = ref<HTMLCanvasElement | null>(null)

// Selection in CSS pixels relative to full virtual-screen selector stage
const sel = ref<{ x: number; y: number; w: number; h: number } | null>(null)
const cursor = ref({ x: 0, y: 0, hex: '#000000' })
const dragMode = ref<'none' | 'create' | 'move' | 'nw' | 'n' | 'ne' | 'e' | 'se' | 's' | 'sw' | 'w'>('none')
let anchor = { x: 0, y: 0 }
let startSel = { x: 0, y: 0, w: 0, h: 0 }

let backdropCanvas: HTMLCanvasElement | null = null
let backdropCtx: CanvasRenderingContext2D | null = null

const isQuickInPlace = computed(() => session.value?.triggerMode === 'in_place')

const scaleXY = computed(() => {
  const cb = session.value?.captureBounds
  const sw = stage.value?.clientWidth || window.innerWidth || 1
  const sh = stage.value?.clientHeight || window.innerHeight || 1
  if (!cb) return { sx: 1, sy: 1 }
  return { sx: cb.w / sw, sy: cb.h / sh }
})

const physSelection = computed<Rect | null>(() => {
  if (!sel.value || !session.value) return null
  const { sx, sy } = scaleXY.value
  const cb = session.value.captureBounds
  return {
    x: Math.round(cb.x + sel.value.x * sx),
    y: Math.round(cb.y + sel.value.y * sy),
    w: Math.max(1, Math.round(sel.value.w * sx)),
    h: Math.max(1, Math.round(sel.value.h * sy)),
  }
})

const selStyle = computed(() => {
  if (!sel.value) return {}
  return {
    left: `${Math.round(sel.value.x)}px`,
    top: `${Math.round(sel.value.y)}px`,
    width: `${Math.round(sel.value.w)}px`,
    height: `${Math.round(sel.value.h)}px`,
    boxShadow: `0 0 0 100000px rgba(0, 0, 0, ${maskOpacity.value})`,
  }
})

const sizeBadgeStyle = computed(() => {
  if (!sel.value) return {}
  return {
    left: `${Math.round(sel.value.x)}px`,
    top: `${Math.max(4, Math.round(sel.value.y - 26))}px`,
  }
})

const toolbarStyle = computed(() => {
  if (!sel.value) return {}
  const w = window.innerWidth
  const h = window.innerHeight
  const barW = 445
  const below = sel.value.y + sel.value.h + 48 < h
  return {
    left: `${Math.max(8, Math.min(Math.round(sel.value.x + sel.value.w - barW), w - barW - 8))}px`,
    top: `${below ? Math.round(sel.value.y + sel.value.h + 8) : Math.max(8, Math.round(sel.value.y - 44))}px`,
  }
})

const loupeStyle = computed(() => {
  const w = window.innerWidth
  const h = window.innerHeight
  const ox = cursor.value.x + 150 > w ? -142 : 20
  const oy = cursor.value.y + 155 > h ? -148 : 20
  return {
    left: `${Math.round(cursor.value.x + ox)}px`,
    top: `${Math.round(cursor.value.y + oy)}px`,
  }
})

function onImageLoad() {
  if (!imgEl.value) return
  if (!backdropCanvas) backdropCanvas = document.createElement('canvas')
  backdropCanvas.width = imgEl.value.naturalWidth
  backdropCanvas.height = imgEl.value.naturalHeight
  backdropCtx = backdropCanvas.getContext('2d', { willReadFrequently: true })
  backdropCtx?.drawImage(imgEl.value, 0, 0)
}

function updateLoupe(cssX: number, cssY: number) {
  if (!showMagnifier.value || !backdropCtx || !loupeCanvas.value || !session.value) return
  const { sx, sy } = scaleXY.value
  const px = Math.round(cssX * sx)
  const py = Math.round(cssY * sy)
  const lctx = loupeCanvas.value.getContext('2d')
  if (!lctx) return
  const radius = 6 // 13x13 pixels zoomed 9x -> 117px
  lctx.imageSmoothingEnabled = false
  lctx.fillStyle = '#0f172a'
  lctx.fillRect(0, 0, 117, 117)
  lctx.drawImage(
    backdropCanvas!,
    px - radius,
    py - radius,
    radius * 2 + 1,
    radius * 2 + 1,
    0,
    0,
    117,
    117,
  )
  // Crosshair
  lctx.strokeStyle = 'rgba(56, 189, 248, 0.9)'
  lctx.lineWidth = 1
  lctx.strokeRect(54, 54, 9, 9)

  try {
    const d = backdropCtx.getImageData(
      Math.max(0, Math.min(px, backdropCanvas!.width - 1)),
      Math.max(0, Math.min(py, backdropCanvas!.height - 1)),
      1,
      1,
    ).data
    const hex = '#' + [d[0], d[1], d[2]].map((v) => v.toString(16).padStart(2, '0')).join('').toUpperCase()
    cursor.value = { x: cssX, y: cssY, hex }
  } catch {
    cursor.value = { x: cssX, y: cssY, hex: '#000000' }
  }
}

function clamp(v: number, lo: number, hi: number) {
  return Math.max(lo, Math.min(v, hi))
}

function onPointerDown(e: PointerEvent) {
  if (e.button !== 0 || !stage.value) return
  if ((e.target as HTMLElement).closest('.sel-toolbar')) return
  const rect = stage.value.getBoundingClientRect()
  const cx = clamp(e.clientX - rect.left, 0, rect.width)
  const cy = clamp(e.clientY - rect.top, 0, rect.height)

  const handleEl = (e.target as HTMLElement).closest('[data-handle]') as HTMLElement | null
  if (handleEl && sel.value) {
    dragMode.value = handleEl.dataset.handle as typeof dragMode.value
    anchor = { x: cx, y: cy }
    startSel = { ...sel.value }
    stage.value.setPointerCapture(e.pointerId)
    return
  }

  if (
    sel.value &&
    cx >= sel.value.x &&
    cx <= sel.value.x + sel.value.w &&
    cy >= sel.value.y &&
    cy <= sel.value.y + sel.value.h
  ) {
    dragMode.value = 'move'
    anchor = { x: cx, y: cy }
    startSel = { ...sel.value }
    stage.value.setPointerCapture(e.pointerId)
    return
  }

  dragMode.value = 'create'
  anchor = { x: cx, y: cy }
  sel.value = { x: cx, y: cy, w: 0, h: 0 }
  stage.value.setPointerCapture(e.pointerId)
}

function onPointerMove(e: PointerEvent) {
  if (!stage.value) return
  const rect = stage.value.getBoundingClientRect()
  const cx = clamp(e.clientX - rect.left, 0, rect.width)
  const cy = clamp(e.clientY - rect.top, 0, rect.height)
  updateLoupe(cx, cy)

  if (dragMode.value === 'none') return
  const dx = cx - anchor.x
  const dy = cy - anchor.y

  if (dragMode.value === 'create') {
    sel.value = {
      x: Math.min(anchor.x, cx),
      y: Math.min(anchor.y, cy),
      w: Math.abs(cx - anchor.x),
      h: Math.abs(cy - anchor.y),
    }
  } else if (dragMode.value === 'move') {
    sel.value = {
      x: clamp(startSel.x + dx, 0, rect.width - startSel.w),
      y: clamp(startSel.y + dy, 0, rect.height - startSel.h),
      w: startSel.w,
      h: startSel.h,
    }
  } else {
    let x1 = startSel.x
    let y1 = startSel.y
    let x2 = startSel.x + startSel.w
    let y2 = startSel.y + startSel.h
    if (dragMode.value.includes('w')) x1 = clamp(startSel.x + dx, 0, x2 - 8)
    if (dragMode.value.includes('e')) x2 = clamp(startSel.x + startSel.w + dx, x1 + 8, rect.width)
    if (dragMode.value.includes('n')) y1 = clamp(startSel.y + dy, 0, y2 - 8)
    if (dragMode.value.includes('s')) y2 = clamp(startSel.y + startSel.h + dy, y1 + 8, rect.height)
    sel.value = { x: x1, y: y1, w: x2 - x1, h: y2 - y1 }
  }
}

function onPointerUp(e: PointerEvent) {
  const wasCreate = dragMode.value === 'create'
  dragMode.value = 'none'
  // Instant In-Place Translate on mouse-up in Alt+Q mode (hold Shift to fine-tune before confirming!)
  if (wasCreate && isQuickInPlace.value && !e.shiftKey && sel.value && sel.value.w >= 12 && sel.value.h >= 12) {
    submit('in_place')
  }
}

function releaseBackdropMemory() {
  session.value = null
  sel.value = null
  dragMode.value = 'none'
  if (backdropCanvas) {
    backdropCanvas.width = 0
    backdropCanvas.height = 0
    backdropCtx = null
    backdropCanvas = null
  }
}

async function submit(action: 'in_place' | 'text' | 'table' | 'pin' | 'copy') {
  if (!session.value) return
  let rect = physSelection.value
  if (!rect || rect.w < 6 || rect.h < 6) {
    rect = { ...session.value.captureBounds }
  }
  const sid = session.value.sessionId
  releaseBackdropMemory()
  try {
    await api.confirmSelection(sid, rect, action)
  } catch {
    await api.cancelSelection().catch(() => {})
  }
}

async function cancel() {
  releaseBackdropMemory()
  await api.cancelSelection()
}

async function switchMonitor() {
  if (!session.value || session.value.monitors.length <= 1) return
  const nextIdx = (session.value.activeMonitorIndex + 1) % session.value.monitors.length
  const mode = session.value.triggerMode
  sel.value = null
  dragMode.value = 'none'
  try {
    session.value = await api.switchCaptureMonitor(nextIdx, mode)
  } catch {}
}

function onKeyDown(e: KeyboardEvent) {
  if (e.key === 'Escape') {
    e.preventDefault()
    cancel()
  } else if (e.key === 'Tab') {
    e.preventDefault()
    switchMonitor()
  } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'c' && sel.value && sel.value.w > 6) {
    e.preventDefault()
    submit('copy')
  } else if (e.key === 'Enter') {
    e.preventDefault()
    const def = session.value?.triggerMode || 'text'
    submit(def === 'table' ? 'table' : def === 'in_place' ? 'in_place' : 'text')
  } else if (e.key.toLowerCase() === 'q' && sel.value && sel.value.w > 6) {
    e.preventDefault()
    submit('in_place')
  } else if (e.key.toLowerCase() === 'b' && sel.value && sel.value.w > 6) {
    e.preventDefault()
    submit('table')
  } else if (e.key.toLowerCase() === 'p' && sel.value && sel.value.w > 6) {
    e.preventDefault()
    submit('pin')
  } else if (sel.value && ['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight'].includes(e.key)) {
    e.preventDefault()
    const step = e.shiftKey ? 10 : 1
    if (e.key === 'ArrowUp') sel.value.y = Math.max(0, sel.value.y - step)
    if (e.key === 'ArrowDown') sel.value.y += step
    if (e.key === 'ArrowLeft') sel.value.x = Math.max(0, sel.value.x - step)
    if (e.key === 'ArrowRight') sel.value.x += step
  }
}

let unlistenOpen: (() => void) | null = null
let unlistenClosed: (() => void) | null = null

onMounted(async () => {
  api.frontendReady('selector').catch(() => {})
  window.addEventListener('keydown', onKeyDown, true)
  try {
    const [cfg, active] = await Promise.all([api.getConfig(), api.getActiveCaptureSession()])
    maskOpacity.value = cfg.capture.maskOpacity
    showMagnifier.value = cfg.capture.showMagnifier
    if (active) session.value = active
  } catch {}

  unlistenOpen = await listen<CaptureSessionMeta>('selector:open', async (ev) => {
    sel.value = null
    dragMode.value = 'none'
    session.value = ev.payload
    try {
      const cfg = await api.getConfig()
      maskOpacity.value = cfg.capture.maskOpacity
      showMagnifier.value = cfg.capture.showMagnifier
    } catch {}
  })

  unlistenClosed = await listen('selector:closed', () => {
    releaseBackdropMemory()
  })
})

onBeforeUnmount(() => {
  window.removeEventListener('keydown', onKeyDown, true)
  unlistenOpen?.()
  unlistenClosed?.()
  releaseBackdropMemory()
})
</script>

<template>
  <div
    ref="stage"
    class="sel-stage"
    @pointerdown="onPointerDown"
    @pointermove="onPointerMove"
    @pointerup="onPointerUp"
    @contextmenu.prevent="cancel"
    @dblclick="submit(isQuickInPlace ? 'in_place' : 'text')"
  >
    <img
      v-if="session"
      ref="imgEl"
      class="sel-shot"
      :src="session.imageUrl"
      draggable="false"
      alt=""
      @load="onImageLoad"
    />

    <!-- Initial full dim when no selection yet -->
    <div
      v-if="!sel"
      class="sel-dim-full"
      :style="{ background: `rgba(0,0,0,${maskOpacity})` }"
    ></div>

    <!-- Active selection frame with 8 resize handles -->
    <div v-if="sel" class="sel-box" :style="selStyle">
      <div class="sel-h nw" data-handle="nw"></div>
      <div class="sel-h n" data-handle="n"></div>
      <div class="sel-h ne" data-handle="ne"></div>
      <div class="sel-h e" data-handle="e"></div>
      <div class="sel-h se" data-handle="se"></div>
      <div class="sel-h s" data-handle="s"></div>
      <div class="sel-h sw" data-handle="sw"></div>
      <div class="sel-h w" data-handle="w"></div>
    </div>

    <!-- Physical pixel size indicator -->
    <div v-if="physSelection && sel && sel.w > 4" class="sel-badge" :style="sizeBadgeStyle">
      {{ physSelection.w }} × {{ physSelection.h }} px
      <span v-if="isQuickInPlace" class="sel-badge-tag">原地翻译 · 松手即译</span>
    </div>

    <!-- Pixel magnifier loupe -->
    <div
      v-if="showMagnifier && session && (dragMode === 'create' || !sel)"
      class="sel-loupe"
      :style="loupeStyle"
    >
      <canvas ref="loupeCanvas" width="117" height="117"></canvas>
      <div class="sel-loupe-meta">
        <span>{{ Math.round(cursor.x * scaleXY.sx) }}, {{ Math.round(cursor.y * scaleXY.sy) }}</span>
        <span>{{ cursor.hex }}</span>
      </div>
    </div>

    <!-- Floating Action Toolbar -->
    <div
      v-if="sel && sel.w > 8 && sel.h > 8 && dragMode === 'none'"
      class="sel-toolbar"
      :style="toolbarStyle"
      @pointerdown.stop
    >
      <button class="st-btn accent" @click="submit('in_place')" title="实时图文毛玻璃翻译 (Q)">
        <OxoIcon name="translate-region" :size="13" />
        <span>原地翻译</span>
      </button>
      <button class="st-btn" @click="submit('text')" title="提取文字到主窗口 (Enter)">
        <OxoIcon name="translate" :size="13" />
        <span>文字</span>
      </button>
      <button class="st-btn" @click="submit('table')" title="表格结构还原 (B)">
        <OxoIcon name="table" :size="13" />
        <span>表格</span>
      </button>
      <button class="st-btn" @click="submit('copy')" title="直接复制截图到剪贴板，可 Ctrl+V 粘贴 (Ctrl+C)">
        <OxoIcon name="copy-image" :size="13" />
        <span>复制图</span>
      </button>
      <button class="st-btn" @click="submit('pin')" title="贴图置顶 (P)">
        <OxoIcon name="pin" :size="13" />
        <span>贴图</span>
      </button>
      <button class="st-btn danger" aria-label="取消选区 (Esc)" @click="cancel" title="取消 (Esc / 右键)">
        <OxoIcon name="close" :size="13" />
      </button>
    </div>

    <div class="sel-tip">
      <template v-if="isQuickInPlace">
        <span class="tab-hint-item"><OxoIcon name="crop" :size="13" /> 拖拽框选区域，松手立即呈现毛玻璃图文翻译</span>
        <span class="tab-hint-item"><kbd>Shift</kbd> 微调</span>
        <span class="tab-hint-item"><kbd>Ctrl+C</kbd> 复制截图</span>
        <span class="tab-hint-item"><kbd>Esc</kbd> 取消</span>
      </template>
      <template v-else>
        <span class="tab-hint-item"><kbd>Tab</kbd> 切屏</span>
        <span class="tab-hint-item"><kbd>Q</kbd> 原地翻译</span>
        <span class="tab-hint-item"><kbd>Enter</kbd> 文字</span>
        <span class="tab-hint-item"><kbd>B</kbd> 表格</span>
        <span class="tab-hint-item"><kbd>Ctrl+C</kbd> 复制截图</span>
        <span class="tab-hint-item"><kbd>P</kbd> 贴图</span>
        <span class="tab-hint-item"><kbd>Esc</kbd> 取消</span>
      </template>
    </div>
  </div>
</template>
