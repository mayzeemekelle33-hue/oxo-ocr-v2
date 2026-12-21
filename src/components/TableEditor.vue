<script setup lang="ts">
import { ref, watch } from 'vue'
import { store, clonePlain, showToast } from '../core/store'
import { api, pickSaveFile } from '../core/ipc'
import OxoIcon from './OxoIcon.vue'
import TechScanLoader from './TechScanLoader.vue'
import {
  expandTable,
  collapseMatrix,
  removeRowSafe,
  removeColSafe,
  type MatrixSlot,
} from '../core/table'
import { buildXlsx, buildCsv, buildMarkdown, buildHtmlTable } from '../core/export'

const matrix = ref<MatrixSlot[][]>([])
const active = ref<{ r: number; c: number } | null>(null)
const showSource = ref(false)

watch(
  () => store.table.model,
  (m) => {
    matrix.value = m ? expandTable(clonePlain(m)) : []
    active.value = null
  },
  { immediate: true },
)

const hasModel = () => matrix.value.length > 0

function findCell(r: number, c: number) {
  return matrix.value[r]?.[c]
}

function onCellInput(e: Event, r: number, c: number) {
  const cell = findCell(r, c)
  if (cell) cell.text = (e.target as HTMLElement).textContent || ''
}

function nextVisible(r: number, c: number, dir: 'right' | 'down') {
  const cell = findCell(r, c)
  if (!cell) return null
  if (dir === 'right') {
    for (let cc = c + cell.colSpan; cc < matrix.value[r].length; cc++) {
      if (!matrix.value[r][cc].hidden) return { r, c: cc }
    }
  } else {
    for (let rr = r + cell.rowSpan; rr < matrix.value.length; rr++) {
      if (!matrix.value[rr][c].hidden) return { r: rr, c }
    }
  }
  return null
}

function mergeRight() {
  if (!active.value) return
  const { r, c } = active.value
  const master = findCell(r, c)
  const other = nextVisible(r, c, 'right')
  if (!master || !other) {
    showToast('右侧没有可合并的单元格')
    return
  }
  const om = findCell(other.r, other.c)!
  if (om.rowSpan !== master.rowSpan) {
    showToast('行跨度不同，请先拆分单元格')
    return
  }
  master.text = `${master.text} ${om.text}`.trim()
  master.colSpan += om.colSpan
  for (let i = 0; i < om.rowSpan; i++) {
    for (let k = 0; k < om.colSpan; k++) {
      matrix.value[other.r + i][other.c + k].hidden = true
    }
  }
}

function mergeDown() {
  if (!active.value) return
  const { r, c } = active.value
  const master = findCell(r, c)
  const other = nextVisible(r, c, 'down')
  if (!master || !other) {
    showToast('下方没有可合并的单元格')
    return
  }
  const om = findCell(other.r, other.c)!
  if (om.colSpan !== master.colSpan) {
    showToast('列跨度不同，请先拆分单元格')
    return
  }
  master.text = `${master.text} ${om.text}`.trim()
  master.rowSpan += om.rowSpan
  for (let i = 0; i < om.rowSpan; i++) {
    for (let k = 0; k < om.colSpan; k++) {
      matrix.value[other.r + i][other.c + k].hidden = true
    }
  }
}

function splitCell() {
  if (!active.value) return
  const { r, c } = active.value
  const master = findCell(r, c)
  if (!master || (master.rowSpan === 1 && master.colSpan === 1)) return
  for (let i = 0; i < master.rowSpan; i++) {
    for (let j = 0; j < master.colSpan; j++) {
      if (i || j) {
        const cell = matrix.value[r + i][c + j]
        cell.hidden = false
        cell.text = ''
        cell.rowSpan = 1
        cell.colSpan = 1
      }
    }
  }
  master.rowSpan = 1
  master.colSpan = 1
}

function addRow() {
  matrix.value.push(
    matrix.value[0].map(() => ({ text: '', rowSpan: 1, colSpan: 1, hidden: false })),
  )
}

function addCol() {
  matrix.value.forEach((row) =>
    row.push({ text: '', rowSpan: 1, colSpan: 1, hidden: false }),
  )
}

function removeRow() {
  if (!active.value || matrix.value.length <= 1) return
  matrix.value = removeRowSafe(matrix.value, active.value.r)
  active.value = null
}

function removeCol() {
  if (!active.value || matrix.value[0].length <= 1) return
  matrix.value = removeColSafe(matrix.value, active.value.c)
  active.value = null
}

async function copyRichTable() {
  if (!hasModel()) return
  const html = buildHtmlTable(collapseMatrix(matrix.value))
  try {
    await api.writeHtmlClipboard(html)
    showToast('已复制富文本表格（可直接粘贴进 Excel / Word）')
  } catch (e) {
    showToast('富文本复制失败: ' + String(e))
  }
}

function stamp() {
  const d = new Date()
  const p = (n: number) => String(n).padStart(2, '0')
  return `${d.getFullYear()}${p(d.getMonth() + 1)}${p(d.getDate())}-${p(d.getHours())}${p(d.getMinutes())}${p(d.getSeconds())}`
}

async function doExport(kind: 'xlsx' | 'csv' | 'md' | 'html') {
  if (!hasModel()) return
  const model = collapseMatrix(matrix.value)
  const base = `OXO表格-${stamp()}.${kind}`
  const path = await pickSaveFile(base, kind)
  if (!path) return
  try {
    const enc = new TextEncoder()
    let bytes: Uint8Array
    if (kind === 'xlsx') bytes = buildXlsx(model)
    else if (kind === 'csv') bytes = enc.encode('\ufeff' + buildCsv(model))
    else if (kind === 'md') bytes = enc.encode(buildMarkdown(model))
    else bytes = enc.encode(buildHtmlTable(model))
    await api.saveBinaryFile(path, bytes)
    showToast('已导出: ' + path.split(/[\\/]/).pop())
  } catch (e) {
    showToast('导出失败: ' + String(e))
  }
}
</script>

<template>
  <div class="table-editor">
    <TechScanLoader
      v-if="store.capture.ocrRunning"
      variant="stage"
      mode="table"
      :preview-url="store.capture.cropUrl || store.capture.thumb"
      title="AI 表格结构解析中"
      subtitle="PaddleOCR-VL OTSL 网格还原"
    />
    <div v-else-if="!hasModel()" class="empty">
      <div class="empty-icon"><OxoIcon name="table" :size="22" /></div>
      <p class="empty-title">还没有表格数据</p>
      <p class="dim">按 <kbd>{{ store.config.hotkeys.captureTable }}</kbd> 截取表格区域，或在「识别翻译」页点击「转为表格」</p>
    </div>

    <template v-else>
      <div class="te-bar">
        <div class="btn-group">
          <button class="btn btn-sm" @click="mergeRight" title="向右合并单元格">
            <OxoIcon name="merge-right" :size="13" />
            <span>右合并</span>
          </button>
          <button class="btn btn-sm" @click="mergeDown" title="向下合并单元格">
            <OxoIcon name="merge-down" :size="13" />
            <span>下合并</span>
          </button>
          <button class="btn btn-sm" @click="splitCell" title="拆分单元格">
            <OxoIcon name="split" :size="13" />
            <span>拆分</span>
          </button>
        </div>
        <span class="te-sep"></span>
        <div class="btn-group">
          <button class="btn btn-sm" @click="addRow"><OxoIcon name="plus" :size="12" /><span>行</span></button>
          <button class="btn btn-sm" @click="removeRow"><OxoIcon name="minus" :size="12" /><span>行</span></button>
          <button class="btn btn-sm" @click="addCol"><OxoIcon name="plus" :size="12" /><span>列</span></button>
          <button class="btn btn-sm" @click="removeCol"><OxoIcon name="minus" :size="12" /><span>列</span></button>
        </div>
        <span class="te-sep"></span>
        <button class="btn btn-sm" @click="copyRichTable" title="写入 CF_HTML 剪贴板，可直接粘贴到 Excel / Word">
          <OxoIcon name="copy" :size="13" />
          <span>复制为表格</span>
        </button>
        <button class="btn btn-primary btn-sm" @click="doExport('xlsx')">
          <OxoIcon name="download" :size="13" />
          <span>导出 Excel</span>
        </button>
        <div class="btn-group">
          <button class="btn btn-sm" @click="doExport('csv')">CSV</button>
          <button class="btn btn-sm" @click="doExport('md')">MD</button>
          <button class="btn btn-sm" @click="doExport('html')">HTML</button>
        </div>
        <span class="rw-space"></span>
        <button class="btn ghost btn-sm" @click="showSource = !showSource">{{ showSource ? '隐藏' : '查看' }}原始文字</button>
      </div>

      <div class="te-scroll">
        <table class="te-grid">
          <tr v-for="(row, r) in matrix" :key="r">
            <template v-for="(cell, c) in row" :key="r + '-' + c">
              <td
                v-if="!cell.hidden"
                :rowspan="cell.rowSpan > 1 ? cell.rowSpan : undefined"
                :colspan="cell.colSpan > 1 ? cell.colSpan : undefined"
                :class="{ active: active && active.r === r && active.c === c }"
                contenteditable
                spellcheck="false"
                @click="active = { r, c }"
                @input="onCellInput($event, r, c)"
              >
                {{ cell.text }}
              </td>
            </template>
          </tr>
        </table>
      </div>

      <pre v-if="showSource" class="te-source">{{ store.table.sourceText }}</pre>
    </template>
  </div>
</template>
