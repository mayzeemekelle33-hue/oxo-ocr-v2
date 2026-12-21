<script setup lang="ts">
import { ref, reactive, watch, onMounted } from 'vue'
import { store, clonePlain, THEMES, normalizeTheme, applyThemeToDom, showToast } from '../core/store'
import { api } from '../core/ipc'
import OxoIcon from './OxoIcon.vue'
import type { AppConfig, UiTheme } from '../core/types'

const emit = defineEmits<{ (e: 'save', cfg: AppConfig): void }>()

const draft = reactive<AppConfig>(clonePlain(store.config))
const recording = ref<keyof AppConfig['hotkeys'] | null>(null)
const restartingModels = ref(false)

const secretInputs = reactive({
  baidu_api_key: '',
  baidu_secret_key: '',
  llm_api_key: '',
  vision_api_key: '',
})

const HOTKEY_DEFS: Array<{ id: keyof AppConfig['hotkeys']; label: string }> = [
  { id: 'inPlaceTranslate', label: '选区原地翻译（松手即译）' },
  { id: 'capture', label: '截图识译' },
  { id: 'captureTable', label: '截图表格' },
  { id: 'translateClipboard', label: '剪贴板热翻译 / 图识' },
  { id: 'showMain', label: '显示 / 隐藏主窗' },
  { id: 'unlockClickThrough', label: '解除所有鼠标穿透' },
]

function syncDraft() {
  const plain = clonePlain(store.config)
  plain.uiTheme = normalizeTheme(plain.uiTheme)
  Object.assign(draft, plain)
}

async function refreshDiagnostics() {
  try {
    const [langs, health, localModels, secrets, cacheCount] = await Promise.all([
      api.listOcrLanguages(),
      api.getProviderHealth(),
      api.getLocalModelsStatus().catch(() => null),
      api.secretsList(),
      api.getCacheStats(),
    ])
    store.ocrLanguages = langs
    store.providerHealth = health
    if (localModels) store.localModels = localModels
    store.secretKeys = secrets
    store.cacheCount = cacheCount
  } catch {}
}

async function restartLocalModels() {
  restartingModels.value = true
  try {
    const status = await api.restartLocalModels()
    store.localModels = status
    showToast('本地 GPU 模型服务已重新拉起')
  } catch (e) {
    showToast('重启本地模型失败: ' + String(e))
  } finally {
    restartingModels.value = false
  }
}

async function purgeIdleBackgroundNow() {
  restartingModels.value = true
  try {
    const report = await api.purgeIdleBackground()
    store.localModels = report.status
    const parts: string[] = []
    parts.push(`${report.killedPids.length} 个后台进程`)
    if (report.closedOverlays > 0) parts.push(`${report.closedOverlays} 个闲置浮窗`)
    if (report.clearedCrops > 0) parts.push(`${report.clearedCrops} 张缓存图`)
    if (report.prunedTempFiles > 0) parts.push(`${report.prunedTempFiles} 个孤儿临时图`)
    showToast(`已出清 ${parts.join('、')}（宿主内存 ${report.hostWorkingSetMb.toFixed(1)} MB）`)
  } catch (e) {
    showToast('出清闲置后台失败: ' + String(e))
  } finally {
    restartingModels.value = false
  }
}

function modelStateText(s?: string, pid?: number | null, managed?: boolean) {
  if (s === 'ready') {
    if (pid && !managed) return `孤儿残留 PID ${pid}`
    return '就绪'
  }
  if (s === 'starting') return '加载中'
  if (s === 'sleeping') return '低耗休眠'
  if (s === 'error') return '异常'
  if (s === 'disabled') return '已关闭'
  return '未运行'
}

onMounted(() => {
  syncDraft()
  refreshDiagnostics()
})
watch(
  () => store.activeTab,
  (tab) => {
    if (tab === 'settings') {
      syncDraft()
      refreshDiagnostics()
    }
  },
)

async function startRecord(field: keyof AppConfig['hotkeys']) {
  recording.value = field
  // Pause global shortcuts while recording so pressing an existing hotkey doesn't trigger capture!
  await api.pauseHotkeys(true).catch(() => {})
}

async function stopRecord() {
  if (recording.value !== null) {
    recording.value = null
    await api.pauseHotkeys(false).catch(() => {})
  }
}

async function recordKey(e: KeyboardEvent, field: keyof AppConfig['hotkeys']) {
  e.preventDefault()
  e.stopPropagation()
  if (e.key === 'Escape') {
    await stopRecord()
    return
  }
  const k = e.key
  if (['Control', 'Shift', 'Alt', 'Meta'].includes(k)) return
  const parts: string[] = []
  if (e.ctrlKey) parts.push('Ctrl')
  if (e.altKey) parts.push('Alt')
  if (e.shiftKey) parts.push('Shift')
  if (e.metaKey) parts.push('Super')
  let main = k
  if (/^[a-z]$/i.test(k)) main = k.toUpperCase()
  else if (/^F\d{1,2}$/.test(k)) main = k
  else if (/^[0-9]$/.test(k)) main = k
  else return
  if (!parts.length) return
  draft.hotkeys[field] = parts.join('+') + '+' + main
  await stopRecord()
}

function previewTheme(id: UiTheme) {
  draft.uiTheme = id
  applyThemeToDom(id)
}

function saveAll() {
  emit('save', clonePlain(draft))
}

async function saveSecret(key: keyof typeof secretInputs, label: string) {
  try {
    await api.secretsSet(key, secretInputs[key].trim())
    secretInputs[key] = ''
    store.secretKeys = await api.secretsList()
    showToast(`${label} 已使用 Windows DPAPI 加密保存`)
  } catch (e) {
    showToast('密钥保存失败: ' + String(e))
  }
}

async function clearCache() {
  await api.clearTranslateCache()
  store.cacheCount = 0
  showToast('翻译缓存已清空')
}

async function quitApp() {
  await api.exitApp()
}
</script>

<template>
  <div class="settings">
    <section>
      <h3>
        <OxoIcon :name="draft.uiTheme === 'light' ? 'sun' : 'moon'" :size="15" />
        <span>旗舰双主题（暗夜光学 / 白昼镜面）</span>
      </h3>
      <div class="theme-grid-2">
        <button
          v-for="th in THEMES"
          :key="th.id"
          class="theme-card"
          :class="{ active: draft.uiTheme === th.id }"
          :aria-pressed="draft.uiTheme === th.id"
          @click="previewTheme(th.id)"
        >
          <div class="theme-preview" :style="{ background: th.swatchBg }">
            <div class="theme-preview-bar" :style="{ background: th.swatchSurface }"></div>
            <div class="theme-preview-bar" :style="{ background: th.swatchSurface, flex: 1 }"></div>
            <div class="theme-preview-dot" :style="{ background: th.swatchAccent }"></div>
          </div>
          <div class="theme-card-head">
            <span class="theme-card-title">
              <OxoIcon :name="th.id === 'dark' ? 'moon' : 'sun'" :size="14" />
              <span>{{ th.label }}</span>
            </span>
            <span v-if="draft.uiTheme === th.id" class="chip accent">
              <OxoIcon name="check" :size="11" />
              <span>当前</span>
            </span>
          </div>
          <div class="theme-card-sub">{{ th.subtitle }}</div>
        </button>
      </div>
    </section>

    <section>
      <h3>
        <OxoIcon name="bolt" :size="15" />
        <span>全局热键</span>
      </h3>
      <div v-for="h in HOTKEY_DEFS" :key="h.id" class="row">
        <label>{{ h.label }}</label>
        <input
          class="inp hotkey"
          :value="draft.hotkeys[h.id]"
          readonly
          :class="{ recording: recording === h.id }"
          :placeholder="recording === h.id ? '请按下新组合键 (Esc取消)…' : '点击录制'"
          @click="startRecord(h.id)"
          @keydown="recordKey($event, h.id)"
          @blur="stopRecord"
        />
      </div>
    </section>

    <section>
      <h3>
        <OxoIcon name="bolt" :size="15" />
        <span>本地 RTX GPU AI 运行状态（PaddleOCR-VL-1.8 + Hy-MT2-1.8B）</span>
      </h3>
      <div class="local-ai-grid" v-if="store.localModels">
        <div
          v-for="m in [store.localModels.ocr, store.localModels.translate]"
          :key="m.name"
          class="local-ai-card"
        >
          <div class="local-ai-head">
            <span class="local-ai-title">
              <span class="ai-dot" :class="m.state"></span>
              <span>{{ m.name }}</span>
            </span>
            <span
              class="chip"
              :class="{
                ok: m.state === 'ready' && m.managed,
                warn: m.state === 'ready' && !m.managed,
                bad: m.state === 'error',
                accent: m.state === 'starting',
              }"
            >
              {{ modelStateText(m.state, m.pid, m.managed) }}
              <template v-if="m.vramUsedMb > 0"> · {{ m.vramUsedMb }}MB</template>
            </span>
          </div>
          <div class="dim tabular">
            {{ m.endpoint || '-' }} · {{ m.device }}<template v-if="m.pid"> · PID {{ m.pid }}</template>
          </div>
          <div v-if="m.lastError" class="local-ai-err">{{ m.lastError }}</div>
        </div>
      </div>
      <div class="row">
        <label>启动时不预加载本地 GPU 模型（待机零显存，识别/翻译时按需唤醒）</label>
        <input type="checkbox" v-model="draft.localAiLazyStart" />
      </div>
      <div class="row">
        <label>空闲自动休眠卸载时间（分钟，设为 0 则常驻不自动休眠）</label>
        <input type="number" class="inp num" min="0" max="120" v-model.number="draft.localAiIdleUnloadMinutes" />
      </div>
      <div class="row">
        <label>本地模型与闲置后台控制（变更路径后点击“保存全部设置”生效）</label>
        <div class="inline-pair">
          <button class="btn btn-sm" @click="refreshDiagnostics">刷新状态</button>
          <button class="btn btn-sm" :disabled="restartingModels" @click="purgeIdleBackgroundNow">一键出清闲置后台</button>
          <button class="btn btn-sm" :disabled="restartingModels" @click="restartLocalModels">
            <OxoIcon name="refresh" :size="13" />
            <span>{{ restartingModels ? '处理中…' : '唤醒 / 重启服务' }}</span>
          </button>
        </div>
      </div>
    </section>

    <section>
      <h3>OCR 识别引擎</h3>
      <div class="row">
        <label>默认识别引擎</label>
        <select v-model="draft.ocr.engine" class="sel">
          <option value="paddleocr_vl">PaddleOCR-VL-1.8（本地 GPU 多模态识别，支持表格与坐标）</option>
          <option value="winrt">Windows.Media.Ocr（内置零体积，40–120ms）</option>
          <option value="local_http">本地 PP-OCR / Umi-OCR HTTP 服务（高精度离线）</option>
          <option value="baidu">百度智能云精准版（含词框坐标）</option>
          <option value="vision_llm">Vision LLM（GPT-4o-mini / Qwen-VL / Ollama）</option>
        </select>
      </div>
      <div class="row">
        <label>启用本地 PaddleOCR-VL-1.8（支持自动启动 & WinRT 无缝回退）</label>
        <div class="inline-pair">
          <label class="m-switch"><input type="checkbox" v-model="draft.ocr.paddleVlEnabled" /> 启用</label>
          <label class="m-switch"><input type="checkbox" v-model="draft.ocr.paddleVlAutoStart" /> 自启</label>
          <label class="m-switch"><input type="checkbox" v-model="draft.ocr.fallbackToWinrt" /> 异常回退 WinRT</label>
        </div>
      </div>
      <div class="row">
        <label>PaddleOCR-VL 模型目录 / 服务地址</label>
        <div class="inline-pair">
          <input class="inp" v-model="draft.ocr.paddleVlModelDir" placeholder="C:\Users\NO boy\Downloads\models\PaddlePaddle--PaddleOCR-VL-1.8" />
          <input class="inp short" v-model="draft.ocr.paddleVlUrl" placeholder="http://127.0.0.1:18181" />
        </div>
      </div>
      <div class="row">
        <label>Python CUDA 解释器路径（留空自动探测 runtime\ocr-venv）</label>
        <input class="inp" v-model="draft.ocr.paddleVlPythonPath" placeholder="自动探测 runtime\ocr-venv\Scripts\python.exe" />
      </div>
      <div class="row">
        <label>本地 WinRT 语种</label>
        <select v-model="draft.ocr.localLang" class="sel">
          <option value="auto">自动（优先中文简体，兼容中英混排）</option>
          <option v-for="lp in store.ocrLanguages" :key="lp.tag" :value="lp.tag">
            {{ lp.displayName }} ({{ lp.tag }})
          </option>
        </select>
      </div>
      <p class="dim">
        当前系统已装 OCR 语言包：
        {{ store.ocrLanguages.length ? store.ocrLanguages.map((l) => l.tag).join('、') : '未检测到' }}
      </p>
      <div class="row">
        <label>小图自动 2× Lanczos3 放大增强</label>
        <input type="checkbox" v-model="draft.ocr.upscaleSmall" />
      </div>
      <div class="row">
        <label>本地 PP-OCR / Umi-OCR 地址</label>
        <input class="inp" v-model="draft.ocr.localHttpUrl" placeholder="http://127.0.0.1:1224/api/ocr" />
      </div>
      <div class="row">
        <label>Vision LLM Endpoint / Model</label>
        <div class="inline-pair">
          <input class="inp" v-model="draft.ocr.visionBaseUrl" placeholder="https://api.openai.com/v1" />
          <input class="inp short" v-model="draft.ocr.visionModel" placeholder="gpt-4o-mini" />
        </div>
      </div>
    </section>

    <section>
      <h3>极速翻译路由 & 缓存</h3>
      <div class="row">
        <label>翻译通道</label>
        <select v-model="draft.translate.provider" class="sel">
          <option value="auto">智能竞速路由（Hy-MT2 本地 GPU 优先 / 有道国内直连 / Edge / Google）</option>
          <option value="hy_mt2">强制本地 Hy-MT2-1.8B（RTX GPU 离线翻译 ~100ms）</option>
          <option value="youdao">有道国内直连（无需代理/无需 Key）</option>
          <option value="local_nmt">强制本地离线 NMT（MTranServer ~20–60ms）</option>
          <option value="edge">Microsoft Edge 批量</option>
          <option value="google">Google gtx（需代理可达）</option>
          <option value="llm">LLM 大模型翻译（DeepSeek / Qwen / Ollama）</option>
          <option value="mymemory">MyMemory（并发分片兜底）</option>
        </select>
      </div>
      <div class="row">
        <label>启用 Tier-0a 本地 GPU 翻译 Hy-MT2-1.8B-GGUF</label>
        <div class="inline-pair">
          <label class="m-switch"><input type="checkbox" v-model="draft.translate.hyMt2Enabled" /> 启用</label>
          <label class="m-switch"><input type="checkbox" v-model="draft.translate.hyMt2AutoStart" /> 自启</label>
        </div>
      </div>
      <div class="row">
        <label>Hy-MT2 模型目录 / llama-server 地址</label>
        <div class="inline-pair">
          <input class="inp" v-model="draft.translate.hyMt2ModelDir" placeholder="C:\Users\NO boy\Downloads\models\Tencent-Hunyuan--Hy-MT2-1.8B-GGUF" />
          <input class="inp short" v-model="draft.translate.hyMt2Url" placeholder="http://127.0.0.1:18182" />
        </div>
      </div>
      <div class="row">
        <label>启用 Tier-0b 本地 HTTP NMT 优先（MTranServer）</label>
        <input type="checkbox" v-model="draft.translate.localNmtEnabled" />
      </div>
      <div class="row">
        <label>本地 NMT 服务地址</label>
        <input class="inp" v-model="draft.translate.localNmtUrl" placeholder="http://127.0.0.1:8989/translate" />
      </div>
      <div class="row">
        <label>LLM 翻译 Endpoint / Model</label>
        <div class="inline-pair">
          <input class="inp" v-model="draft.translate.llmBaseUrl" placeholder="https://api.deepseek.com/v1" />
          <input class="inp short" v-model="draft.translate.llmModel" placeholder="deepseek-chat" />
        </div>
      </div>
      <div class="row">
        <label>实时通道健康与 EWMA 延迟</label>
        <div class="health-chips">
          <span
            v-for="p in store.providerHealth"
            :key="p.id"
            class="chip"
            :class="{ ok: p.healthy, bad: !p.healthy }"
            :title="p.lastError || '健康'"
          >
            {{ p.id }} · {{ p.ewmaMs }}ms
          </span>
        </div>
      </div>
      <div class="row">
        <label>BLAKE3 持久化翻译缓存（当前 {{ store.cacheCount }} 条，命中 &lt; 2ms）</label>
        <button class="btn btn-sm" @click="clearCache">清空缓存</button>
      </div>
    </section>

    <section>
      <h3>选区截图与实时毛玻璃浮层</h3>
      <div class="row">
        <label>默认原地翻译显示样式</label>
        <select v-model="draft.overlay.defaultStyle" class="sel">
          <option value="in_place">沉浸式毛玻璃原地圆角框</option>
          <option value="bilingual">双语对照毛玻璃浮层</option>
        </select>
      </div>
      <div class="row">
        <label>译文区毛玻璃质感预设</label>
        <select v-model="draft.overlay.glassPreset" class="sel">
          <option value="adaptive">智能自适应磨砂玻璃（随原图明暗自动调节）</option>
          <option value="dark">深邃暗夜磨砂玻璃</option>
          <option value="light">清透浅色磨砂玻璃</option>
        </select>
      </div>
      <div class="row">
        <label>实时监控区域刷新间隔（ms）</label>
        <input type="number" class="inp num" min="250" max="3000" step="50" v-model.number="draft.overlay.watchIntervalMs" />
      </div>
      <div class="row">
        <label>截图遮罩不透明度 {{ Math.round(draft.capture.maskOpacity * 100) }}%</label>
        <input type="range" min="0.1" max="0.7" step="0.05" v-model.number="draft.capture.maskOpacity" />
      </div>
      <div class="row">
        <label>显示像素放大镜（13×13 精密对齐）</label>
        <input type="checkbox" v-model="draft.capture.showMagnifier" />
      </div>
      <div class="row">
        <label>Alt+O 默认截图模式</label>
        <select v-model="draft.capture.defaultMode" class="sel">
          <option value="in_place">选区原地翻译</option>
          <option value="text">文字识别</option>
          <option value="table">表格还原</option>
        </select>
      </div>
    </section>

    <section>
      <h3>DPAPI 加密密钥保险箱（可选云端 / LLM）</h3>
      <p class="dim">所有密钥通过 Windows DPAPI（CryptProtectData）加密存储，不以明文落盘。输入空值保存即可清除。</p>
      <div class="row">
        <label>百度 OCR API Key <span v-if="store.secretKeys.includes('baidu_api_key')" class="chip ok">已存</span></label>
        <div class="inline-pair">
          <input class="inp" type="password" v-model="secretInputs.baidu_api_key" placeholder="输入新 Key" />
          <button class="btn btn-sm" @click="saveSecret('baidu_api_key', '百度 API Key')">存入</button>
        </div>
      </div>
      <div class="row">
        <label>百度 OCR Secret Key <span v-if="store.secretKeys.includes('baidu_secret_key')" class="chip ok">已存</span></label>
        <div class="inline-pair">
          <input class="inp" type="password" v-model="secretInputs.baidu_secret_key" placeholder="输入新 Secret" />
          <button class="btn btn-sm" @click="saveSecret('baidu_secret_key', '百度 Secret Key')">存入</button>
        </div>
      </div>
      <div class="row">
        <label>LLM 翻译 API Key <span v-if="store.secretKeys.includes('llm_api_key')" class="chip ok">已存</span></label>
        <div class="inline-pair">
          <input class="inp" type="password" v-model="secretInputs.llm_api_key" placeholder="DeepSeek / OpenAI Key" />
          <button class="btn btn-sm" @click="saveSecret('llm_api_key', 'LLM Key')">存入</button>
        </div>
      </div>
      <div class="row">
        <label>Vision OCR API Key <span v-if="store.secretKeys.includes('vision_api_key')" class="chip ok">已存</span></label>
        <div class="inline-pair">
          <input class="inp" type="password" v-model="secretInputs.vision_api_key" placeholder="Vision LLM Key" />
          <button class="btn btn-sm" @click="saveSecret('vision_api_key', 'Vision Key')">存入</button>
        </div>
      </div>
    </section>

    <section>
      <h3>
        <OxoIcon name="settings" :size="15" />
        <span>常规与历史（默认保留 50 条及原始截图）</span>
      </h3>
      <div class="row">
        <label>开机自动启动（静默最小化至系统托盘，不弹窗）</label>
        <input type="checkbox" v-model="draft.autostart" />
      </div>
      <div class="row">
        <label>记录 SQLite 识别/翻译历史及原图</label>
        <input type="checkbox" v-model="draft.history.enabled" />
      </div>
      <div class="row">
        <label>历史条数上限 / 保留天数</label>
        <div class="inline-pair">
          <input type="number" class="inp num" min="5" max="500" v-model.number="draft.history.maxRecords" />
          <input type="number" class="inp num" min="1" max="90" v-model.number="draft.history.retentionDays" />
        </div>
      </div>
      <div class="row actions-end">
        <button class="btn danger" @click="quitApp">退出 OXO OCR</button>
        <button class="btn btn-primary" :disabled="store.settingsSaving" @click="saveAll">
          <OxoIcon name="check" :size="14" />
          <span>{{ store.settingsSaving ? '保存中…' : '保存全部设置' }}</span>
        </button>
      </div>
    </section>
  </div>
</template>
