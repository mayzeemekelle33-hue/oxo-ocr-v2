<script setup lang="ts">
import { ref, computed, watch, onMounted } from 'vue'
import { store, openLightbox, showToast } from '../core/store'
import { api, copyPlainText } from '../core/ipc'
import OxoIcon from './OxoIcon.vue'
import type { HistoryRecord, OcrResult } from '../core/types'

const emit = defineEmits<{ (e: 'translate'): void }>()

const items = ref<HistoryRecord[]>([])
const filter = ref('all')
const onlyFavorites = ref(false)
const search = ref('')
const loading = ref(false)
const confirmFullClear = ref(false)

const favCount = computed(() => items.value.filter((i) => i.isFavorite).length)

async function refresh() {
  loading.value = true
  try {
    items.value = await api.historyQuery({
      kind: filter.value,
      search: search.value,
      onlyFavorites: onlyFavorites.value,
      limit: store.config.history.maxRecords || 50,
    })
  } catch (e) {
    showToast('加载历史失败: ' + String(e))
  } finally {
    loading.value = false
  }
}

onMounted(refresh)
watch(() => store.historyVersion, refresh)
watch([filter, onlyFavorites, search], refresh)

const KIND_LABEL: Record<string, string> = {
  in_place: '原地翻译',
  text: '文字',
  table: '表格',
  translate: '翻译',
  doc: '文档',
}

function fmt(ts: number) {
  const d = new Date(ts)
  const p = (n: number) => String(n).padStart(2, '0')
  return `${d.getMonth() + 1}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`
}

async function viewOriginalPhoto(it: HistoryRecord) {
  if (it.hasOriginalImage) {
    try {
      const dataUrl = await api.historyGetOriginalImage(it.id)
      openLightbox(dataUrl, `原始截图 · ${fmt(it.createdAt)}`, it.id)
      return
    } catch {}
  }
  if (it.thumbDataUrl) {
    openLightbox(it.thumbDataUrl, `识别截图 · ${fmt(it.createdAt)}`, it.id)
  } else {
    showToast('该条记录没有保存截图')
  }
}

async function openEntry(it: HistoryRecord) {
  store.translate.source = it.sourceText
  store.translate.output = it.translatedText || ''
  store.translate.provider = it.provider || ''
  store.capture.thumb = it.thumbDataUrl || ''
  store.capture.cropId = ''
  store.capture.historyId = it.id
  store.capture.isFavorite = !!it.isFavorite

  if (it.hasOriginalImage) {
    api
      .historyGetOriginalImage(it.id)
      .then((url) => {
        if (store.capture.historyId === it.id) store.capture.cropUrl = url
      })
      .catch(() => {
        store.capture.cropUrl = it.thumbDataUrl || ''
      })
  } else {
    store.capture.cropUrl = it.thumbDataUrl || ''
  }

  if (it.ocrJson) {
    try {
      const parsed = JSON.parse(it.ocrJson) as OcrResult
      store.capture.ocr = parsed
      const [tbl, doc] = await Promise.all([
        api.buildTableFromOcr(parsed, null),
        api.buildDocFromOcr(parsed, null),
      ])
      store.table.model = tbl
      store.table.sourceText = parsed.text
      store.doc.blocks = doc
    } catch {}
  }

  store.activeTab = it.kind === 'table' && store.table.model ? 'table' : 'text'
  if (!it.translatedText && store.config.translate.autoTranslate && it.sourceText.trim()) {
    emit('translate')
  }
  showToast('已载入记录，可点击左上角缩略图参考原图')
}

async function toggleFav(it: HistoryRecord) {
  try {
    const fav = await api.historyToggleFavorite(it.id)
    it.isFavorite = fav
    if (store.capture.historyId === it.id) {
      store.capture.isFavorite = fav
    }
    showToast(fav ? '已加入收藏夹（永久保留，不受 50 条上限清理）' : '已取消收藏')
  } catch (e) {
    showToast('更新收藏状态失败: ' + String(e))
  }
}

async function copyItem(text: string) {
  showToast((await copyPlainText(text)) ? '已复制' : '复制失败')
}

async function del(it: HistoryRecord) {
  await api.historyDelete(it.id)
  if (store.capture.historyId === it.id) {
    store.capture.historyId = null
    store.capture.isFavorite = false
  }
}

async function clearNonFavorites() {
  await api.historyClear(true)
  confirmFullClear.value = false
  showToast('已清理非收藏历史（收藏记录及原图已保留）')
}

async function clearIncludingFavorites() {
  if (!confirmFullClear.value) {
    confirmFullClear.value = true
    setTimeout(() => {
      confirmFullClear.value = false
    }, 3500)
    return
  }
  await api.historyClear(false)
  confirmFullClear.value = false
  store.capture.historyId = null
  store.capture.isFavorite = false
  showToast('全部历史、收藏与临时原图已清空')
}
</script>

<template>
  <div class="history-list">
    <div class="hl-bar">
      <button
        class="btn btn-sm fav-filter-btn"
        :class="{ active: onlyFavorites }"
        :aria-pressed="onlyFavorites"
        @click="onlyFavorites = !onlyFavorites"
        title="仅看已收藏的识别记录与原图"
      >
        <OxoIcon name="star" :size="13" :filled="onlyFavorites" />
        <span>{{ onlyFavorites ? '仅看收藏' : '收藏夹' }}</span>
      </button>
      <select v-model="filter" class="sel mini">
        <option value="all">全部类型</option>
        <option value="in_place">原地翻译</option>
        <option value="text">文字识别</option>
        <option value="table">表格</option>
      </select>
      <input
        v-model="search"
        class="inp hl-search"
        placeholder="搜索原文或译文…"
        spellcheck="false"
      />
      <span class="dim tabular">
        {{ items.length }} 条 · 收藏 {{ favCount }}（常规上限 {{ store.config.history.maxRecords }} 条 · 收藏永久保留）
      </span>
      <span class="rw-space"></span>
      <button class="btn btn-sm" @click="refresh" :disabled="loading">
        <OxoIcon name="refresh" :size="13" />
        <span>刷新</span>
      </button>
      <button class="btn btn-sm" @click="clearNonFavorites" title="保留已收藏记录及原图，仅清空普通历史">
        清空非收藏
      </button>
      <button class="btn btn-sm danger" @click="clearIncludingFavorites">
        <OxoIcon name="trash" :size="13" />
        <span>{{ confirmFullClear ? '确认含收藏全清?' : '全部清空' }}</span>
      </button>
    </div>

    <div v-if="!items.length" class="empty">
      <div class="empty-icon"><OxoIcon :name="onlyFavorites ? 'star' : 'history'" :size="22" :filled="onlyFavorites" /></div>
      <p class="empty-title">{{ onlyFavorites ? '收藏夹暂无记录' : '暂无匹配的历史记录' }}</p>
      <p class="dim">
        {{
          onlyFavorites
            ? '点击历史记录右上角「收藏」或在识别页点击「收藏」，即可永久保存文字与高清原图'
            : '默认保留最近 50 条识别记录及原始截图；加入收藏夹的记录不会被自动清理'
        }}
      </p>
    </div>

    <div v-else class="hl-scroll">
      <div
        v-for="it in items"
        :key="it.id"
        class="hl-item"
        :class="{ favorited: it.isFavorite }"
        @click="openEntry(it)"
      >
        <img
          v-if="it.thumbDataUrl"
          :src="it.thumbDataUrl"
          class="hl-thumb clickable"
          alt="原图缩略图"
          title="点击直接查看原始截图"
          @click.stop="viewOriginalPhoto(it)"
        />
        <div class="hl-body">
          <div class="hl-meta">
            <span class="hl-kind" :data-kind="it.kind">{{ KIND_LABEL[it.kind] || it.kind }}</span>
            <span v-if="it.isFavorite" class="chip fav">
              <OxoIcon name="star" :size="11" :filled="true" />
              <span>已收藏</span>
            </span>
            <span class="dim tabular">{{ fmt(it.createdAt) }}</span>
            <span v-if="it.engine" class="chip">{{ it.engine }}</span>
            <span v-if="it.provider" class="chip">{{ it.provider }}</span>
            <span v-if="it.hasOriginalImage" class="chip ok">含高清原图</span>
            <span v-if="it.durationMs" class="dim tabular">{{ it.durationMs }} ms</span>
          </div>
          <div class="hl-text">{{ it.sourceText.slice(0, 140) }}{{ it.sourceText.length > 140 ? '…' : '' }}</div>
          <div v-if="it.translatedText" class="hl-trans">
            {{ it.translatedText.slice(0, 140) }}{{ it.translatedText.length > 140 ? '…' : '' }}
          </div>
        </div>
        <div class="hl-actions" @click.stop>
          <button
            class="btn btn-sm fav-btn"
            :class="{ active: it.isFavorite }"
            :aria-pressed="it.isFavorite"
            @click="toggleFav(it)"
            :title="it.isFavorite ? '取消收藏' : '加入收藏夹（永久保留）'"
          >
            <OxoIcon name="star" :size="13" :filled="it.isFavorite" />
            <span>{{ it.isFavorite ? '已收藏' : '收藏' }}</span>
          </button>
          <button v-if="it.hasOriginalImage || it.thumbDataUrl" class="btn btn-sm" @click="viewOriginalPhoto(it)">
            <OxoIcon name="image" :size="13" />
            <span>原图</span>
          </button>
          <button class="btn btn-sm" @click="openEntry(it)">打开</button>
          <button class="btn btn-sm" @click="copyItem(it.translatedText || it.sourceText)">
            <OxoIcon name="copy" :size="13" />
            <span>复制</span>
          </button>
          <button class="btn btn-sm danger" aria-label="删除此条记录" title="删除" @click="del(it)">
            <OxoIcon name="trash" :size="13" />
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
