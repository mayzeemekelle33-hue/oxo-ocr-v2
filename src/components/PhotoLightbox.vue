<script setup lang="ts">
import { ref, watch, onMounted, onBeforeUnmount } from 'vue'
import { store, closeLightbox, showToast } from '../core/store'
import { api } from '../core/ipc'
import OxoIcon from './OxoIcon.vue'

const scale = ref(1)

watch(
  () => store.lightbox.open,
  (open) => {
    if (open) scale.value = 1
  },
)

function zoom(delta: number) {
  scale.value = Math.max(0.25, Math.min(4, Math.round((scale.value + delta) * 100) / 100))
}

function onWheel(e: WheelEvent) {
  e.preventDefault()
  zoom(e.deltaY < 0 ? 0.15 : -0.15)
}

async function copyImage() {
  try {
    if (store.lightbox.historyId) {
      await api.copyHistoryImageToClipboard(store.lightbox.historyId)
      showToast('原图已复制到剪贴板，可直接 Ctrl+V 粘贴')
    } else if (store.capture.cropId) {
      await api.copyCropToClipboard(store.capture.cropId)
      showToast('截图已复制到剪贴板，可直接 Ctrl+V 粘贴')
    }
  } catch (e) {
    showToast('复制图片失败: ' + String(e))
  }
}

function onKey(e: KeyboardEvent) {
  if (store.lightbox.open && e.key === 'Escape') {
    e.preventDefault()
    e.stopPropagation()
    closeLightbox()
  }
}

onMounted(() => window.addEventListener('keydown', onKey, true))
onBeforeUnmount(() => window.removeEventListener('keydown', onKey, true))
</script>

<template>
  <transition name="fade">
    <div v-if="store.lightbox.open" class="lb-mask" role="dialog" aria-modal="true" :aria-label="store.lightbox.title" @click.self="closeLightbox" @wheel="onWheel">
      <div class="lb-card">
        <header class="lb-head">
          <span class="lb-title">{{ store.lightbox.title }}</span>
          <div class="lb-controls">
            <button class="btn btn-sm btn-icon" aria-label="缩小图片" title="缩小" @click="zoom(-0.25)">
              <OxoIcon name="zoom-out" :size="14" />
            </button>
            <span class="lb-zoom" @click="scale = 1" title="点击复位 100%">{{ Math.round(scale * 100) }}%</span>
            <button class="btn btn-sm btn-icon" aria-label="放大图片" title="放大" @click="zoom(0.25)">
              <OxoIcon name="zoom-in" :size="14" />
            </button>
            <button class="btn btn-sm" @click="copyImage">
              <OxoIcon name="copy-image" :size="13" />
              <span>复制原图</span>
            </button>
            <button class="btn btn-sm danger" @click="closeLightbox">
              <OxoIcon name="close" :size="13" />
              <span>关闭 Esc</span>
            </button>
          </div>
        </header>
        <div class="lb-stage" @click.self="closeLightbox">
          <img
            :src="store.lightbox.url"
            class="lb-img"
            :style="{ transform: `scale(${scale})` }"
            draggable="false"
            alt="Original Screenshot"
          />
        </div>
      </div>
    </div>
  </transition>
</template>
