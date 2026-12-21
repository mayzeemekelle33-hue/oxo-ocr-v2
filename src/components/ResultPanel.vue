<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { store, openLightbox, showToast } from '../core/store'
import { api, copyPlainText } from '../core/ipc'
import { detectLangQuick } from '../core/typography'
import OxoIcon from './OxoIcon.vue'
import TechScanLoader from './TechScanLoader.vue'

const emit = defineEmits<{
  (e: 'translate'): void
  (e: 'convert-table'): void
  (e: 'patch-translate-cfg', patch: { autoTranslate?: boolean; direction?: 'auto' | 'zh' | 'en' | 'ja' | 'ko' }): void
}>()

const reOcrEngine = ref(store.config.ocr.engine)
watch(
  () => store.config.ocr.engine,
  (val) => {
    reOcrEngine.value = val
  },
)
const t = computed(() => store.translate)

const engineSubtitle = computed(() => {
  const eng = store.config.ocr.engine
  if (eng === 'paddleocr_vl') return 'PaddleOCR-VL-1.8 (GPU)'
  if (eng === 'local_http') return 'Local HTTP OCR'
  if (eng === 'baidu') return 'Baidu Cloud OCR'
  if (eng === 'vision_llm') return store.config.ocr.visionModel || 'Vision LLM'
  return 'Windows.Media.Ocr'
})

const dirPair = computed(() => {
  const src = t.value.source.trim()
  let from = t.value.fromUsed
  let to = t.value.toUsed
  if (!from || !to) {
    from = detectLangQuick(src)
    const dir = t.value.direction
    to =
      dir === 'zh'
        ? 'zh-CN'
        : dir === 'en'
          ? 'en'
          : dir === 'ja'
            ? 'ja'
            : dir === 'ko'
              ? 'ko'
              : from.startsWith('zh')
                ? 'en'
                : 'zh-CN'
  }
  const lbl = (v: string) => {
    if (v.startsWith('zh')) return '中'
    if (v === 'ja') return '日'
    if (v === 'ko') return '韩'
    return 'EN'
  }
  return { from: lbl(from), to: lbl(to) }
})

function isCjk(ch: string) {
  return /[\u4e00-\u9fff\u3400-\u4dbf\u3000-\u303f\uff00-\uffef]/.test(ch)
}

function joinPlain(text: string): string {
  return text
    .split(/\r?\n/)
    .map((s) => s.trim())
    .filter(Boolean)
    .reduce((acc, line) => {
      if (!acc) return line
      const sep = isCjk(acc[acc.length - 1]) && isCjk(line[0]) ? '' : ' '
      return acc + sep + line
    }, '')
}

async function copyOriginal(mode: 'plain' | 'keep' | 'line' | 'append') {
  const src = t.value.source
  if (!src.trim()) {
    showToast('没有可复制的原文')
    return
  }
  let out = src
  if (mode === 'plain') out = joinPlain(src)
  else if (mode === 'line') out = src.replace(/\r?\n/g, ' ')
  else if (mode === 'append') {
    out = (store.appendBuffer ? store.appendBuffer + '\n' : '') + joinPlain(src)
  }
  const ok = await copyPlainText(out)
  if (mode === 'append' && ok) store.appendBuffer = out
  showToast(ok ? (mode === 'append' ? '已追加并复制' : '已复制原文') : '复制失败')
}

async function copyOutput() {
  if (!t.value.output) return
  showToast((await copyPlainText(t.value.output)) ? '已复制译文' : '复制失败')
}

async function copyBoth() {
  if (!t.value.output) return
  const ok = await copyPlainText(`${t.value.source}\n\n—— 译文 ——\n${t.value.output}`)
  showToast(ok ? '已复制中英对照' : '复制失败')
}

async function inspectOriginalPhoto() {
  if (store.capture.cropUrl) {
    openLightbox(store.capture.cropUrl, '当前识别原图', store.capture.historyId)
    return
  }
  if (store.capture.historyId) {
    try {
      const url = await api.historyGetOriginalImage(store.capture.historyId)
      store.capture.cropUrl = url
      openLightbox(url, '历史识别原图', store.capture.historyId)
      return
    } catch {}
  }
  if (store.capture.thumb) {
    openLightbox(store.capture.thumb, '识别截图缩略图', store.capture.historyId)
  }
}

async function copyCurrentImage() {
  try {
    if (store.capture.cropId) {
      await api.copyCropToClipboard(store.capture.cropId)
      showToast('截图已复制到剪贴板，可直接 Ctrl+V 粘贴')
    } else if (store.capture.historyId) {
      await api.copyHistoryImageToClipboard(store.capture.historyId)
      showToast('原图已复制到剪贴板，可直接 Ctrl+V 粘贴')
    }
  } catch (e) {
    showToast('复制图片失败: ' + String(e))
  }
}

function onToggleAuto(e: Event) {
  const checked = (e.target as HTMLInputElement).checked
  store.config.translate.autoTranslate = checked
  emit('patch-translate-cfg', { autoTranslate: checked })
}

function onDirectionChange(e: Event) {
  const val = (e.target as HTMLSelectElement).value as 'auto' | 'zh' | 'en' | 'ja' | 'ko'
  store.translate.direction = val
  emit('patch-translate-cfg', { direction: val })
  if (store.translate.source.trim()) emit('translate')
}

async function reRunOcr() {
  if (!store.capture.cropId) return
  store.capture.ocrRunning = true
  try {
    await api.reOcrCrop(store.capture.cropId, { engine: reOcrEngine.value, mode: 'text' })
  } catch (e) {
    store.capture.ocrRunning = false
    showToast('重新识别失败: ' + String(e))
  }
}

async function toggleFavoriteCurrent() {
  const id = store.capture.historyId
  if (!id) return
  try {
    const fav = await api.historyToggleFavorite(id)
    store.capture.isFavorite = fav
    showToast(fav ? '已加入收藏夹（永久保留原文与原图）' : '已取消收藏')
  } catch (e) {
    showToast('切换收藏失败: ' + String(e))
  }
}
</script>

<template>
  <div class="rw">
    <TechScanLoader
      v-if="store.capture.ocrRunning"
      variant="stage"
      mode="ocr"
      :preview-url="store.capture.cropUrl || store.capture.thumb"
      title="AI 视觉引擎识别中"
      :subtitle="engineSubtitle"
    />
    <div v-if="store.capture.error && !store.capture.ocrRunning" class="banner-line err">
      <OxoIcon name="alert" :size="15" />
      <span>{{ store.capture.error }}</span>
    </div>

    <div class="rw-head">
      <div v-if="store.capture.thumb || store.capture.cropUrl" class="rw-thumbwrap">
        <img
          :src="store.capture.thumb || store.capture.cropUrl"
          class="rw-thumb clickable"
          alt="选区原图"
          title="点击放大查看原始截图"
          @click="inspectOriginalPhoto"
        />
        <div class="meta">
          <span v-if="store.capture.ocr?.engine" class="chip">{{ store.capture.ocr.engine }}</span>
          <span v-if="store.capture.ocr" class="chip tabular">{{ store.capture.ocr.durationMs }} ms</span>
          <button class="btn btn-sm" @click="inspectOriginalPhoto" title="查看高清原图">
            <OxoIcon name="zoom-in" :size="13" />
            <span>原图</span>
          </button>
          <button
            v-if="store.capture.cropId || store.capture.historyId"
            class="btn btn-sm"
            @click="copyCurrentImage"
            title="复制截图到剪贴板，可随处 Ctrl+V 粘贴"
          >
            <OxoIcon name="copy-image" :size="13" />
            <span>复制图</span>
          </button>
        </div>
      </div>

      <label class="m-switch" title="识别后自动执行中英互译（持久化保存）">
        <input type="checkbox" :checked="store.config.translate.autoTranslate" @change="onToggleAuto" />
        <span>自动翻译</span>
      </label>

      <select :value="store.translate.direction" class="sel mini" title="翻译方向" @change="onDirectionChange">
        <option value="auto">智能互译</option>
        <option value="zh">译为中文</option>
        <option value="en">译为英文</option>
        <option value="ja">译为日文</option>
        <option value="ko">译为韩文</option>
      </select>

      <template v-if="store.capture.cropId">
        <select v-model="reOcrEngine" class="sel mini" title="重识别引擎">
          <option value="paddleocr_vl">PaddleOCR-VL (GPU)</option>
          <option value="winrt">WinRT 本地</option>
          <option value="local_http">PP-OCR 本地服务</option>
          <option value="baidu">百度精准 (含坐标)</option>
          <option value="vision_llm">Vision LLM</option>
        </select>
        <button class="btn btn-sm" :disabled="store.capture.ocrRunning" @click="reRunOcr">
          <OxoIcon name="refresh" :size="13" />
          <span>重识别</span>
        </button>
      </template>

      <button
        v-if="store.capture.historyId"
        class="btn btn-sm fav-btn"
        :class="{ active: store.capture.isFavorite }"
        :aria-pressed="store.capture.isFavorite"
        @click="toggleFavoriteCurrent"
        :title="store.capture.isFavorite ? '取消收藏' : '加入收藏夹（不受 50 条滚动清理）'"
      >
        <OxoIcon name="star" :size="13" :filled="store.capture.isFavorite" />
        <span>{{ store.capture.isFavorite ? '已收藏' : '收藏' }}</span>
      </button>

      <span class="rw-space"></span>

      <button v-if="store.capture.ocr" class="btn btn-sm" :class="{ 'is-selected': store.capture.looksLikeTable }" @click="$emit('convert-table')">
        <OxoIcon name="table" :size="13" />
        <span>转为表格</span>
      </button>
      <button class="btn btn-primary btn-sm" :disabled="t.running || !t.source.trim()" @click="$emit('translate')">
        <OxoIcon name="translate" :size="13" />
        <span>{{ t.running ? '翻译中…' : '翻 译' }}</span>
      </button>
    </div>

    <div class="rw-grid">
      <section class="rw-col">
        <div class="rw-col-head">
          <span class="rw-label">原文（直接输入 / 拖入图片 / Ctrl+V 粘贴截图）</span>
          <div class="btn-group rw-copygroup">
            <button class="btn btn-sm" @click="copyOriginal('plain')" title="智能合并断行复制">
              <OxoIcon name="copy" :size="12" />
              <span>复制</span>
            </button>
            <button class="btn btn-sm" @click="copyOriginal('keep')" title="保留换行复制">按行</button>
            <button class="btn btn-sm" @click="copyOriginal('line')" title="拼成一行">一行</button>
            <button class="btn btn-sm" @click="copyOriginal('append')" title="累加复制缓冲">追加</button>
          </div>
        </div>
        <textarea
          v-model="store.translate.source"
          class="rw-text"
          spellcheck="false"
          placeholder="输入文本或直接按 Ctrl+V 粘贴截图即可识别翻译&#10;按 Alt+Q 框选后直接在选区内呈现毛玻璃中英翻译&#10;按 Alt+O 截图提取文字，或直接拖入 PNG/JPG 图片"
          @keydown.ctrl.enter.prevent="$emit('translate')"
        ></textarea>
      </section>

      <section class="rw-col out">
        <div class="rw-col-head">
          <span class="badge-dir">
            <span>{{ dirPair.from }}</span>
            <OxoIcon name="swap" :size="11" />
            <span>{{ dirPair.to }}</span>
          </span>
          <span v-if="t.provider && !t.running" class="dim tabular" style="display:inline-flex;align-items:center;gap:5px;">
            <span>via {{ t.provider }}</span>
            <span v-if="t.cached" class="chip ok">
              <OxoIcon name="bolt" :size="11" />
              <span>缓存</span>
            </span>
            <span>{{ t.durationMs }} ms</span>
          </span>
          <span class="rw-space"></span>
          <div class="btn-group">
            <button class="btn btn-sm" :disabled="!t.output" @click="copyOutput">
              <OxoIcon name="copy" :size="12" />
              <span>复制译文</span>
            </button>
            <button class="btn btn-sm" :disabled="!t.output" @click="copyBoth">中英对照</button>
          </div>
        </div>
        <div v-if="t.running" class="tech-tr-hud" role="status" aria-live="polite">
          <div class="tech-tr-beam" aria-hidden="true"></div>
          <div class="tech-tr-row">
            <span class="tech-tr-orb" aria-hidden="true"></span>
            <span class="tech-tr-label">Hy-MT2 / 智能路由神经翻译中…</span>
            <span class="tech-eq sm" aria-hidden="true">
              <i></i><i></i><i></i>
            </span>
          </div>
        </div>
        <textarea
          :value="t.error || t.output"
          readonly
          class="rw-text"
          :class="{ err: t.error }"
          spellcheck="false"
          :placeholder="t.running ? '正在极速翻译…' : '译文'"
        ></textarea>
      </section>
    </div>
  </div>
</template>
