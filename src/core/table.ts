import type { TableCell, TableModel } from './types'

export interface MatrixSlot {
  text: string
  rowSpan: number
  colSpan: number
  hidden: boolean
}

export function expandTable(model: TableModel): MatrixSlot[][] {
  const { nRows, nCols, cells } = model
  const matrix: MatrixSlot[][] = Array.from({ length: nRows }, () =>
    Array.from({ length: nCols }, () => ({ text: '', rowSpan: 1, colSpan: 1, hidden: false })),
  )
  for (const cell of cells || []) {
    if (cell.r < nRows && cell.c < nCols) {
      const slot = matrix[cell.r][cell.c]
      slot.text = cell.text
      slot.rowSpan = Math.min(Math.max(1, cell.rowSpan || 1), nRows - cell.r)
      slot.colSpan = Math.min(Math.max(1, cell.colSpan || 1), nCols - cell.c)
      for (let i = 0; i < slot.rowSpan; i++) {
        for (let j = 0; j < slot.colSpan; j++) {
          if (i || j) matrix[cell.r + i][cell.c + j].hidden = true
        }
      }
    }
  }
  return matrix
}

export function collapseMatrix(matrix: MatrixSlot[][]): TableModel {
  const nRows = matrix.length
  const nCols = matrix[0]?.length || 0
  const cells: TableCell[] = []
  for (let r = 0; r < nRows; r++) {
    for (let c = 0; c < nCols; c++) {
      const slot = matrix[r][c]
      if (!slot.hidden && (slot.text || slot.rowSpan > 1 || slot.colSpan > 1)) {
        cells.push({ r, c, rowSpan: slot.rowSpan, colSpan: slot.colSpan, text: slot.text })
      }
    }
  }
  return { nRows, nCols, cells }
}

/**
 * Span-safe row removal (fixes legacy oxo-ocr Bug W8 where unrelated merged cells were corrupted):
 * - Master cell starting BEFORE `delRow` and spanning THROUGH `delRow` -> shrinks rowSpan by 1.
 * - Master cell starting AT `delRow` with `rowSpan > 1` -> transfers ownership to `delRow + 1` with `rowSpan - 1`.
 * - Cells not intersecting `delRow` remain 100% untouched!
 */
export function removeRowSafe(matrix: MatrixSlot[][], delRow: number): MatrixSlot[][] {
  if (matrix.length <= 1 || delRow < 0 || delRow >= matrix.length) return matrix
  const next: MatrixSlot[][] = matrix.map((row) => row.map((cell) => ({ ...cell })))
  const nCols = next[0].length

  for (let r = 0; r < next.length; r++) {
    for (let c = 0; c < nCols; c++) {
      const cell = next[r][c]
      if (cell.hidden || cell.rowSpan <= 1) continue
      const endRow = r + cell.rowSpan - 1
      if (r < delRow && endRow >= delRow) {
        cell.rowSpan -= 1
      } else if (r === delRow && delRow + 1 < next.length) {
        const promoted = next[delRow + 1][c]
        promoted.hidden = false
        promoted.text = cell.text
        promoted.rowSpan = cell.rowSpan - 1
        promoted.colSpan = cell.colSpan
      }
    }
  }
  next.splice(delRow, 1)
  return next
}

/**
 * Span-safe column removal (fixes legacy oxo-ocr Bug W8):
 * Only shrinks or promotes cells whose horizontal span actually crosses `delCol`.
 */
export function removeColSafe(matrix: MatrixSlot[][], delCol: number): MatrixSlot[][] {
  if (!matrix.length || matrix[0].length <= 1 || delCol < 0 || delCol >= matrix[0].length) return matrix
  const next: MatrixSlot[][] = matrix.map((row) => row.map((cell) => ({ ...cell })))
  const nCols = next[0].length

  for (let r = 0; r < next.length; r++) {
    for (let c = 0; c < nCols; c++) {
      const cell = next[r][c]
      if (cell.hidden || cell.colSpan <= 1) continue
      const endCol = c + cell.colSpan - 1
      if (c < delCol && endCol >= delCol) {
        cell.colSpan -= 1
      } else if (c === delCol && delCol + 1 < nCols) {
        const promoted = next[r][delCol + 1]
        promoted.hidden = false
        promoted.text = cell.text
        promoted.rowSpan = cell.rowSpan
        promoted.colSpan = cell.colSpan - 1
      }
    }
  }
  for (const row of next) row.splice(delCol, 1)
  return next
}
