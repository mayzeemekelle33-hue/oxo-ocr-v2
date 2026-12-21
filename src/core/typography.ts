import type { OverlayBlock } from './types'

export interface FittedBlockStyle {
  fontSize: number
  lineHeight: number
  cssX: number
  cssY: number
  cssW: number
  cssH: number
  expandedH: number
  clipped: boolean
}

let measureCanvas: HTMLCanvasElement | null = null

function getCtx(): CanvasRenderingContext2D | null {
  if (typeof document === 'undefined') return null
  if (!measureCanvas) measureCanvas = document.createElement('canvas')
  return measureCanvas.getContext('2d')
}

export function measureWrappedLines(text: string, fontSize: number, maxWidth: number): number {
  const safeW = Math.max(16, maxWidth)
  const ctx = getCtx()
  if (ctx) {
    ctx.font = `500 ${fontSize}px "Microsoft YaHei UI", "Segoe UI", system-ui, sans-serif`
  }
  const widthOf = (s: string): number => {
    if (ctx) return ctx.measureText(s).width
    let w = 0
    for (const ch of s) {
      w += /[\u4e00-\u9fff\u3400-\u4dbf\u3000-\u303f\uff00-\uffef]/.test(ch) ? fontSize : fontSize * 0.56
    }
    return w
  }

  let totalLines = 0
  for (const para of text.split(/\r?\n/)) {
    if (!para.trim()) {
      totalLines += 1
      continue
    }
    const tokens = para.match(/[A-Za-z0-9_.'-]+|\s+|./gu) || [para]
    let lineW = 0
    let lines = 1
    for (const tok of tokens) {
      const tw = widthOf(tok)
      if (lineW > 0 && lineW + tw > safeW) {
        lines += 1
        lineW = tok.trim() ? tw : 0
      } else {
        lineW += tw
      }
    }
    totalLines += lines
  }
  return Math.max(1, totalLines)
}

/**
 * Adaptive CJK↔EN Typography Auto-Fitter:
 * Binary-searches optimal font size inside [10, maxFont] and applies elastic vertical expansion
 * into free clearance without overlapping blocks underneath.
 */
export function fitOverlayBlocks(
  blocks: OverlayBlock[],
  scaleX: number,
  scaleY: number,
  containerCssH: number,
): Map<number, FittedBlockStyle> {
  const result = new Map<number, FittedBlockStyle>()
  const cssBlocks = blocks.map((b) => ({
    b,
    cssX: b.x * scaleX,
    cssY: b.y * scaleY,
    cssW: Math.max(20, b.w * scaleX),
    cssH: Math.max(16, b.h * scaleY),
    origLineCssH: Math.max(11, b.avgLineHeight * scaleY),
  }))

  for (const item of cssBlocks) {
    const { b, cssX, cssY, cssW, cssH, origLineCssH } = item
    const text = b.translatedText || b.sourceText
    const padX = 4
    const innerW = Math.max(14, cssW - padX * 2)

    let freeBelow = Math.max(0, containerCssH - (cssY + cssH) - 2)
    for (const other of cssBlocks) {
      if (other.b.id === b.id) continue
      const horizOverlap = Math.min(cssX + cssW, other.cssX + other.cssW) - Math.max(cssX, other.cssX)
      if (horizOverlap > 4 && other.cssY >= cssY + cssH - 2) {
        freeBelow = Math.min(freeBelow, Math.max(0, other.cssY - (cssY + cssH) - 3))
      }
    }

    const maxFont = Math.min(32, Math.max(11, origLineCssH * 0.88))
    const minFont = 10
    const lineHeightFactor = 1.24

    let lo = minFont
    let hi = maxFont
    let bestFont = minFont

    for (let iter = 0; iter < 6; iter++) {
      const mid = (lo + hi) / 2
      const lines = measureWrappedLines(text, mid, innerW)
      const neededH = lines * mid * lineHeightFactor + 4
      if (neededH <= cssH * 1.06) {
        bestFont = mid
        lo = mid
      } else {
        hi = mid
      }
    }

    const finalLines = measureWrappedLines(text, bestFont, innerW)
    const neededH = Math.ceil(finalLines * bestFont * lineHeightFactor + 4)
    const maxAllowedH = cssH + Math.min(freeBelow, 80)
    const expandedH = Math.max(cssH, Math.min(neededH, maxAllowedH))
    const clipped = neededH > expandedH + 2

    result.set(b.id, {
      fontSize: Math.round(bestFont * 10) / 10,
      lineHeight: lineHeightFactor,
      cssX,
      cssY,
      cssW,
      cssH,
      expandedH,
      clipped,
    })
  }

  return result
}

export function detectLangQuick(text: string): 'zh-CN' | 'en' | 'ja' | 'ko' {
  if (/[\u3040-\u30ff]/.test(text)) return 'ja'
  const hangul = (text.match(/[\uac00-\ud7af\u1100-\u11ff]/g) || []).length
  const cjk = (text.match(/[\u4e00-\u9fff\u3400-\u4dbf]/g) || []).length
  if (hangul > 0 && hangul >= cjk) return 'ko'
  const latin = (text.match(/[A-Za-z]/g) || []).length
  return cjk * 2 > latin ? 'zh-CN' : 'en'
}
