<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'

const props = withDefaults(
  defineProps<{
    variant?: 'overlay' | 'stage'
    mode?: 'ocr' | 'table' | 'translate' | 'in_place'
    title?: string
    subtitle?: string
    previewUrl?: string
    compact?: boolean
  }>(),
  {
    variant: 'stage',
    mode: 'ocr',
    title: '光学识别解析中',
    subtitle: '',
    previewUrl: '',
    compact: false,
  },
)

const elapsedMs = ref(0)
let timer: ReturnType<typeof setInterval> | null = null
const startTs = performance.now()

onMounted(() => {
  timer = setInterval(() => {
    elapsedMs.value = Math.max(0, Math.round(performance.now() - startTs))
  }, 100)
})

onBeforeUnmount(() => {
  if (timer) clearInterval(timer)
})

const stageLabel = computed(() => {
  const ms = elapsedMs.value
  if (props.mode === 'in_place') {
    if (ms < 400) return '选区光学特征采样'
    if (ms < 1000) return 'PaddleOCR-VL 视觉定位'
    return 'Hy-MT2 原地语义翻译'
  }
  if (props.mode === 'table') {
    if (ms < 400) return '单元格网格线探测'
    if (ms < 1000) return 'OTSL 表格结构推理'
    return '行列跨度矩阵重构'
  }
  if (props.mode === 'translate') {
    if (ms < 300) return '源语种神经编码'
    return 'Hy-MT2 语义解码中'
  }
  if (ms < 400) return '高分辨率像素预处理'
  if (ms < 1000) return 'PaddleOCR-VL 多模态推理'
  return '版面文本流重组中'
})

const elapsedText = computed(() => `${(elapsedMs.value / 1000).toFixed(1)}s`)
</script>

<template>
  <div
    class="tech-scan"
    :class="[`variant-${variant}`, { 'is-compact': compact }]"
    role="status"
    aria-live="polite"
  >
    <img
      v-if="variant === 'stage' && previewUrl"
      :src="previewUrl"
      class="tech-scan-preview"
      alt=""
      draggable="false"
    />
    <div class="tech-scan-scrim" aria-hidden="true"></div>
    <div class="tech-scan-grid" aria-hidden="true"></div>

    <!-- Sweeping cyan-indigo optical laser line -->
    <div class="tech-scan-beam" aria-hidden="true"></div>

    <!-- Optical viewfinder corner brackets -->
    <template v-if="!compact">
      <span class="tech-corner tl" aria-hidden="true"></span>
      <span class="tech-corner tr" aria-hidden="true"></span>
      <span class="tech-corner bl" aria-hidden="true"></span>
      <span class="tech-corner br" aria-hidden="true"></span>
    </template>

    <!-- Holographic Telemetry Capsule -->
    <div class="tech-scan-hud">
      <div class="tech-orb" aria-hidden="true">
        <svg viewBox="0 0 44 44" class="tech-orb-svg">
          <defs>
            <linearGradient id="oxoTechGrad" x1="0%" y1="0%" x2="100%" y2="100%">
              <stop offset="0%" stop-color="#38bdf8" />
              <stop offset="100%" stop-color="#818cf8" />
            </linearGradient>
          </defs>
          <circle
            cx="22"
            cy="22"
            r="18.5"
            fill="none"
            stroke="url(#oxoTechGrad)"
            stroke-width="1.5"
            stroke-dasharray="14 7 4 7"
            class="tech-ring-outer"
          />
          <circle
            cx="22"
            cy="22"
            r="12.5"
            fill="none"
            stroke="#38bdf8"
            stroke-opacity="0.78"
            stroke-width="1.6"
            stroke-dasharray="26 18"
            class="tech-ring-inner"
          />
          <circle cx="22" cy="22" r="3.4" fill="url(#oxoTechGrad)" class="tech-core-pulse" />
        </svg>
      </div>

      <div class="tech-hud-body">
        <div class="tech-hud-top">
          <span class="tech-hud-title">{{ title }}</span>
          <span class="tech-eq" aria-hidden="true">
            <i></i><i></i><i></i>
          </span>
          <span class="tech-hud-time tabular">{{ elapsedText }}</span>
        </div>
        <div v-if="!compact" class="tech-hud-sub">
          <span class="tech-stage-pill">{{ stageLabel }}</span>
          <span v-if="subtitle" class="tech-engine-tag">{{ subtitle }}</span>
        </div>
      </div>
    </div>
  </div>
</template>
