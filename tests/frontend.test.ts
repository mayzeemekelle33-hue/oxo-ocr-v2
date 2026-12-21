import { describe, it, expect } from 'vitest'
import { reactive } from 'vue'
import { store, clonePlain, normalizeTheme, DEFAULT_CONFIG } from '../src/core/store'
import { fitOverlayBlocks, detectLangQuick } from '../src/core/typography'
import { expandTable, collapseMatrix, removeRowSafe, removeColSafe } from '../src/core/table'
import { buildXlsx, buildDocx, buildCsv, buildMarkdown, buildHtmlTable } from '../src/core/export'
import type { OverlayBlock, TableModel, DocBlock } from '../src/core/types'

describe('In-Region Overlay Typography Auto-Fitter', () => {
  it('shrinks font & elastically expands without overlapping block below for ZH->EN expansion', () => {
    const blocks: OverlayBlock[] = [
      {
        id: 0,
        x: 10,
        y: 10,
        w: 110,
        h: 24,
        origLineCount: 1,
        avgLineHeight: 20,
        sourceText: '保存当前配置',
        translatedText: 'Save Current Configuration Settings Immediately',
        detectedLang: 'zh-CN',
        bgColor: 'rgb(255,255,255)',
        fgColor: 'rgb(17,24,39)',
        isNoisyBg: false,
        skipTranslate: false,
        cached: false,
      },
      {
        id: 1,
        x: 10,
        y: 70,
        w: 110,
        h: 24,
        origLineCount: 1,
        avgLineHeight: 20,
        sourceText: '取消',
        translatedText: 'Cancel',
        detectedLang: 'zh-CN',
        bgColor: 'rgb(255,255,255)',
        fgColor: 'rgb(17,24,39)',
        isNoisyBg: false,
        skipTranslate: false,
        cached: false,
      },
    ]

    const fitted = fitOverlayBlocks(blocks, 1, 1, 140)
    const f0 = fitted.get(0)!
    const f1 = fitted.get(1)!
    expect(f0.fontSize).toBeGreaterThanOrEqual(10)
    expect(f0.expandedH).toBeGreaterThan(24)
    // Must not overlap block 1 starting at y=70!
    expect(f0.cssY + f0.expandedH).toBeLessThanOrEqual(f1.cssY)
  })

  it('detects Chinese, Japanese, Korean, and English accurately', () => {
    expect(detectLangQuick('中英双语翻译测试')).toBe('zh-CN')
    expect(detectLangQuick('Fast in-region OCR overlay')).toBe('en')
    expect(detectLangQuick('こんにちは世界')).toBe('ja')
    expect(detectLangQuick('안녕하세요 테스트')).toBe('ko')
  })

  it('defaults local GPU config cleanly at v7 with lazy idle optimization', () => {
    expect(DEFAULT_CONFIG.version).toBe(7)
    expect(DEFAULT_CONFIG.localAiLazyStart).toBe(true)
    expect(DEFAULT_CONFIG.localAiIdleUnloadMinutes).toBe(3)
    expect(DEFAULT_CONFIG.ocr.engine).toBe('paddleocr_vl')
    expect(DEFAULT_CONFIG.ocr.paddleVlEnabled).toBe(true)
    expect(DEFAULT_CONFIG.ocr.fallbackToWinrt).toBe(true)
    expect(DEFAULT_CONFIG.translate.hyMt2Enabled).toBe(true)
  })
})

describe('Span-Safe Table Editor (Fixes Legacy Bug W8)', () => {
  it('removeRowSafe leaves unrelated merged cells intact and shrinks intersecting spans', () => {
    const model: TableModel = {
      nRows: 4,
      nCols: 2,
      cells: [
        // Unrelated 2-row merged cell on rows 0..1
        { r: 0, c: 0, rowSpan: 2, colSpan: 1, text: 'TopMerged' },
        { r: 0, c: 1, rowSpan: 1, colSpan: 1, text: 'R0C1' },
        { r: 1, c: 1, rowSpan: 1, colSpan: 1, text: 'R1C1' },
        // Bottom 2-row merged cell on rows 2..3
        { r: 2, c: 0, rowSpan: 2, colSpan: 1, text: 'BotMerged' },
        { r: 2, c: 1, rowSpan: 1, colSpan: 1, text: 'R2C1' },
        { r: 3, c: 1, rowSpan: 1, colSpan: 1, text: 'R3C1' },
      ],
    }

    const matrix = expandTable(model)
    // Delete row 3 -> TopMerged (rows 0..1) MUST keep rowSpan=2; BotMerged (rows 2..3) shrinks to rowSpan=1!
    const after = removeRowSafe(matrix, 3)
    expect(after.length).toBe(3)
    expect(after[0][0].rowSpan).toBe(2)
    expect(after[2][0].rowSpan).toBe(1)

    // Delete row 0 -> TopMerged promotes to new row 0 with rowSpan=1
    const after2 = removeRowSafe(after, 0)
    expect(after2.length).toBe(2)
    expect(after2[0][0].text).toBe('TopMerged')
    expect(after2[0][0].rowSpan).toBe(1)
    expect(after2[0][0].hidden).toBe(false)
  })

  it('removeColSafe preserves unrelated colSpans', () => {
    const model: TableModel = {
      nRows: 2,
      nCols: 3,
      cells: [
        { r: 0, c: 0, rowSpan: 1, colSpan: 2, text: 'HeaderAB' },
        { r: 0, c: 2, rowSpan: 1, colSpan: 1, text: 'C' },
        { r: 1, c: 0, rowSpan: 1, colSpan: 1, text: 'A' },
        { r: 1, c: 1, rowSpan: 1, colSpan: 1, text: 'B' },
        { r: 1, c: 2, rowSpan: 1, colSpan: 1, text: 'C2' },
      ],
    }
    const matrix = expandTable(model)
    const after = removeColSafe(matrix, 2)
    expect(after[0].length).toBe(2)
    expect(after[0][0].colSpan).toBe(2) // Unrelated merge untouched!
    const collapsed = collapseMatrix(after)
    expect(collapsed.nCols).toBe(2)
  })
})

describe('Zero-Dependency OOXML Exporters (.xlsx / .docx)', () => {
  it('generates valid ZIP PK-header xlsx and hybrid docx', () => {
    const tbl: TableModel = {
      nRows: 2,
      nCols: 2,
      cells: [
        { r: 0, c: 0, rowSpan: 1, colSpan: 2, text: 'Summary' },
        { r: 1, c: 0, rowSpan: 1, colSpan: 1, text: 'CN' },
        { r: 1, c: 1, rowSpan: 1, colSpan: 1, text: 'EN' },
      ],
    }
    const xlsx = buildXlsx(tbl)
    expect(xlsx[0]).toBe(0x50)
    expect(xlsx[1]).toBe(0x4b)
    expect(buildCsv(tbl)).toContain('Summary')
    expect(buildMarkdown(tbl)).toContain('| --- |')
    expect(buildHtmlTable(tbl)).toContain('colspan="2"')

    const blocks: DocBlock[] = [
      { kind: 'h1', text: 'Title', items: [] },
      { kind: 'p', text: 'Body paragraph', items: [] },
      { kind: 'table', text: '', items: [], table: tbl },
    ]
    const docx = buildDocx(blocks)
    expect(docx[0]).toBe(0x50)
    expect(docx[1]).toBe(0x4b)
  })
})

describe('Vue Reactive Proxy Clone Safety (Fixes Blank Settings Tab)', () => {
  it('clonePlain safely deep-copies reactive Proxy configs where structuredClone throws', () => {
    const reactiveCfg = reactive(clonePlain(DEFAULT_CONFIG))
    expect(() => structuredClone(reactiveCfg)).toThrow()
    expect(() => structuredClone(store.config)).toThrow()

    const cloned = clonePlain(reactiveCfg)
    expect(cloned).toEqual(DEFAULT_CONFIG)
    expect(cloned).not.toBe(reactiveCfg)
    cloned.uiTheme = 'light'
    expect(reactiveCfg.uiTheme).toBe('dark')
    expect(normalizeTheme('obsidian')).toBe('dark')
    expect(normalizeTheme('frost')).toBe('light')
  })
})
