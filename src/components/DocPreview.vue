<script setup lang="ts">
import { ref, watch } from 'vue'
import { store, clonePlain, showToast } from '../core/store'
import { api, pickSaveFile } from '../core/ipc'
import { buildDocx, buildHtmlDoc, expandForRender } from '../core/export'
import OxoIcon from './OxoIcon.vue'
import type { DocBlock } from '../core/types'

const blocks = ref<DocBlock[]>([])

watch(
  () => store.doc.blocks,
  (b) => {
    blocks.value = b ? clonePlain(b) : []
  },
  { immediate: true },
)

const KINDS = [
  { id: 'h1', label: '标题 1' },
  { id: 'h2', label: '标题 2' },
  { id: 'h3', label: '标题 3' },
  { id: 'p', label: '正文' },
  { id: 'li-ul', label: '无序列表' },
  { id: 'li-ol', label: '有序列表' },
] as const

function blockText(b: DocBlock) {
  return b.kind.startsWith('li') ? (b.items || []).join('\n') : b.text
}

function setBlockText(b: DocBlock, val: string) {
  if (b.kind.startsWith('li')) b.items = val.split('\n')
  else b.text = val
}

async function reanalyze() {
  if (!store.capture.ocr) {
    showToast('请先截图识别')
    return
  }
  blocks.value = await api.buildDocFromOcr(store.capture.ocr, store.capture.cropId || null)
  showToast('已按混合版面算法重新分析（含内嵌表格）')
}

async function doExport(kind: 'docx' | 'doc') {
  if (!blocks.value.length) return
  const base = `OXO文档-${new Date().toISOString().slice(0, 10)}.${kind}`
  const path = await pickSaveFile(base, kind)
  if (!path) return
  try {
    const bytes =
      kind === 'docx'
        ? buildDocx(blocks.value)
        : new TextEncoder().encode(buildHtmlDoc(blocks.value))
    await api.saveBinaryFile(path, bytes)
    showToast('已导出: ' + path.split(/[\\/]/).pop())
  } catch (e) {
    showToast('导出失败: ' + String(e))
  }
}
</script>

<template>
  <div class="doc-preview">
    <div v-if="!blocks.length" class="empty">
      <div class="empty-icon"><OxoIcon name="doc" :size="22" /></div>
      <p class="empty-title">还没有文档数据</p>
      <p class="dim">截图识别后自动分析为标题 / 段落 / 列表 / 内嵌表格混合块，可直接微调并导出 Word</p>
    </div>

    <template v-else>
      <div class="dp-bar">
        <button class="btn btn-primary btn-sm" @click="doExport('docx')">
          <OxoIcon name="download" :size="13" />
          <span>导出 .docx</span>
        </button>
        <button class="btn btn-sm" @click="doExport('doc')">
          <OxoIcon name="file-text" :size="13" />
          <span>导出 .doc（HTML 兼容）</span>
        </button>
        <button class="btn btn-sm" @click="reanalyze">
          <OxoIcon name="refresh" :size="13" />
          <span>重新分析</span>
        </button>
        <span class="dim">支持正文与内嵌表格混合导出</span>
      </div>

      <div class="dp-list">
        <div v-for="(b, i) in blocks" :key="i" class="dp-block">
          <template v-if="b.kind === 'table' && b.table">
            <span class="dp-tag">内嵌表格 ({{ b.table.nRows }}×{{ b.table.nCols }})</span>
            <div class="dp-mini-table-wrap">
              <table class="dp-mini-table">
                <tr v-for="(row, r) in expandForRender(b.table)" :key="r">
                  <td v-for="(cell, c) in row" :key="c">{{ cell }}</td>
                </tr>
              </table>
            </div>
          </template>
          <template v-else>
            <select v-model="b.kind" class="sel dp-kind">
              <option v-for="k in KINDS" :key="k.id" :value="k.id">{{ k.label }}</option>
            </select>
            <textarea
              :value="blockText(b)"
              class="dp-text"
              :class="b.kind"
              rows="2"
              spellcheck="false"
              @input="setBlockText(b, ($event.target as HTMLTextAreaElement).value)"
            ></textarea>
          </template>
        </div>
      </div>
    </template>
  </div>
</template>
