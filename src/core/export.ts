// Zero-dependency OOXML (.xlsx / .docx) + CSV / Markdown / HTML exporter
import type { DocBlock, TableModel } from './types'

const CRC_TABLE = (() => {
  const t = new Uint32Array(256)
  for (let n = 0; n < 256; n++) {
    let c = n
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1
    t[n] = c >>> 0
  }
  return t
})()

function crc32(buf: Uint8Array): number {
  let c = 0xffffffff
  for (let i = 0; i < buf.length; i++) c = CRC_TABLE[(c ^ buf[i]) & 0xff] ^ (c >>> 8)
  return (c ^ 0xffffffff) >>> 0
}

function u16(v: number): Uint8Array {
  return new Uint8Array([v & 0xff, (v >>> 8) & 0xff])
}

function u32(v: number): Uint8Array {
  return new Uint8Array([v & 0xff, (v >>> 8) & 0xff, (v >>> 16) & 0xff, (v >>> 24) & 0xff])
}

function concatU8(arrs: Uint8Array[]): Uint8Array {
  let len = 0
  for (const a of arrs) len += a.length
  const out = new Uint8Array(len)
  let o = 0
  for (const a of arrs) {
    out.set(a, o)
    o += a.length
  }
  return out
}

function zipStore(files: Array<{ name: string; data: string | Uint8Array }>): Uint8Array {
  const enc = new TextEncoder()
  const localParts: Uint8Array[] = []
  const centralParts: Uint8Array[] = []
  let offset = 0
  for (const f of files) {
    const nameB = enc.encode(f.name)
    const data = typeof f.data === 'string' ? enc.encode(f.data) : f.data
    const crc = crc32(data)
    localParts.push(
      new Uint8Array([0x50, 0x4b, 0x03, 0x04]),
      u16(20), u16(0), u16(0), u16(0), u16(0),
      u32(crc), u32(data.length), u32(data.length),
      u16(nameB.length), u16(0), nameB, data,
    )
    centralParts.push(
      new Uint8Array([0x50, 0x4b, 0x01, 0x02]),
      u16(20), u16(20), u16(0), u16(0), u16(0), u16(0),
      u32(crc), u32(data.length), u32(data.length),
      u16(nameB.length), u16(0), u16(0), u16(0), u16(0),
      u32(0), u32(offset), nameB,
    )
    offset += 30 + nameB.length + data.length
  }
  const central = concatU8(centralParts)
  const eocd = concatU8([
    new Uint8Array([0x50, 0x4b, 0x05, 0x06]),
    u16(0), u16(0), u16(files.length), u16(files.length),
    u32(central.length), u32(offset), u16(0),
  ])
  return concatU8([...localParts, central, eocd])
}

function esc(s: unknown): string {
  return String(s ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&apos;')
}

function colName(c: number): string {
  let s = ''
  let n = c + 1
  while (n > 0) {
    const m = (n - 1) % 26
    s = String.fromCharCode(65 + m) + s
    n = Math.floor((n - 1) / 26)
  }
  return s
}

const XLSX_STYLES = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
<fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts>
<fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills>
<borders count="2"><border><left/><right/><top/><bottom/><diagonal/></border>
<border><left style="thin"><color rgb="FF999999"/></left><right style="thin"><color rgb="FF999999"/></right><top style="thin"><color rgb="FF999999"/></top><bottom style="thin"><color rgb="FF999999"/></bottom><diagonal/></border></borders>
<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>
<cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>
<xf numFmtId="0" fontId="0" fillId="0" borderId="1" xfId="0" applyBorder="1" applyAlignment="1"><alignment vertical="top" wrapText="1"/></xf></cellXfs>
</styleSheet>`

export function buildXlsx(model: TableModel): Uint8Array {
  const { nRows, nCols, cells } = model
  const masters: Array<Array<(typeof cells)[number] | null>> = Array.from({ length: nRows }, () =>
    new Array(nCols).fill(null),
  )
  for (const cell of cells || []) {
    if (cell.r < nRows && cell.c < nCols) masters[cell.r][cell.c] = cell
  }
  const merges: string[] = []
  const rowsXml: string[] = []
  for (let r = 0; r < nRows; r++) {
    const cs: string[] = []
    for (let c = 0; c < nCols; c++) {
      const ref = `${colName(c)}${r + 1}`
      const m = masters[r][c]
      if (m) {
        const rs = m.rowSpan || 1
        const cspan = m.colSpan || 1
        if (rs > 1 || cspan > 1) {
          merges.push(`<mergeCell ref="${ref}:${colName(c + cspan - 1)}${r + rs}"/>`)
        }
        cs.push(`<c r="${ref}" s="1" t="inlineStr"><is><t xml:space="preserve">${esc(m.text)}</t></is></c>`)
      } else {
        cs.push(`<c r="${ref}" s="1"/>`)
      }
    }
    rowsXml.push(`<row r="${r + 1}">${cs.join('')}</row>`)
  }
  return zipStore([
    {
      name: '[Content_Types].xml',
      data: `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/></Types>`,
    },
    {
      name: '_rels/.rels',
      data: `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>`,
    },
    {
      name: 'xl/workbook.xml',
      data: `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="OXO" sheetId="1" r:id="rId1"/></sheets></workbook>`,
    },
    {
      name: 'xl/_rels/workbook.xml.rels',
      data: `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>`,
    },
    { name: 'xl/styles.xml', data: XLSX_STYLES },
    {
      name: 'xl/worksheets/sheet1.xml',
      data: `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>${rowsXml.join('')}</sheetData>${merges.length ? `<mergeCells count="${merges.length}">${merges.join('')}</mergeCells>` : ''}</worksheet>`,
    },
  ])
}

export function expandForRender(model: TableModel): string[][] {
  const matrix = Array.from({ length: model.nRows }, () => new Array<string>(model.nCols).fill(''))
  const covered = new Set<string>()
  for (const cell of model.cells || []) {
    if (cell.r < model.nRows && cell.c < model.nCols) {
      matrix[cell.r][cell.c] = cell.text
      for (let i = 0; i < (cell.rowSpan || 1); i++) {
        for (let j = 0; j < (cell.colSpan || 1); j++) {
          if (i || j) covered.add(`${cell.r + i}:${cell.c + j}`)
        }
      }
    }
  }
  for (const key of covered) {
    const [r, c] = key.split(':').map(Number)
    if (r < model.nRows && c < model.nCols) matrix[r][c] = ''
  }
  return matrix
}

export function buildCsv(model: TableModel): string {
  const matrix = expandForRender(model)
  const q = (s: string) => (/[",\r\n]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s)
  return matrix.map((row) => row.map(q).join(',')).join('\r\n')
}

export function buildMarkdown(model: TableModel): string {
  const matrix = expandForRender(model)
  if (!matrix.length) return ''
  const clean = (s: string) => s.replace(/\|/g, '\\|').replace(/\r?\n/g, '<br>')
  const lines = [
    '| ' + matrix[0].map(clean).join(' | ') + ' |',
    '|' + matrix[0].map(() => ' --- ').join('|') + '|',
  ]
  for (let r = 1; r < matrix.length; r++) {
    lines.push('| ' + matrix[r].map(clean).join(' | ') + ' |')
  }
  return lines.join('\n')
}

export function buildHtmlTable(model: TableModel): string {
  const covered = new Set<string>()
  const masters = new Map<string, (typeof model.cells)[number]>()
  for (const cell of model.cells || []) {
    masters.set(`${cell.r}:${cell.c}`, cell)
    for (let i = 0; i < (cell.rowSpan || 1); i++) {
      for (let j = 0; j < (cell.colSpan || 1); j++) {
        if (i || j) covered.add(`${cell.r + i}:${cell.c + j}`)
      }
    }
  }
  let html = '<table border="1" cellspacing="0" cellpadding="4" style="border-collapse:collapse">\n'
  for (let r = 0; r < model.nRows; r++) {
    html += '<tr>'
    for (let c = 0; c < model.nCols; c++) {
      if (covered.has(`${r}:${c}`)) continue
      const cell = masters.get(`${r}:${c}`) || { text: '', rowSpan: 1, colSpan: 1 }
      const attrs = [
        cell.rowSpan > 1 ? ` rowspan="${cell.rowSpan}"` : '',
        cell.colSpan > 1 ? ` colspan="${cell.colSpan}"` : '',
      ].join('')
      html += `<td${attrs}>${esc(cell.text).replace(/\r?\n/g, '<br>')}</td>`
    }
    html += '</tr>\n'
  }
  return html + '</table>'
}

const DOCX_STYLES = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:eastAsia="Microsoft YaHei"/><w:sz w:val="22"/></w:rPr></w:rPrDefault></w:docDefaults>
<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>
<w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:pPr><w:outlineLvl w:val="0"/><w:spacing w:before="240" w:after="120"/></w:pPr><w:rPr><w:b/><w:sz w:val="36"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:basedOn w:val="Normal"/><w:pPr><w:outlineLvl w:val="1"/><w:spacing w:before="200" w:after="100"/></w:pPr><w:rPr><w:b/><w:sz w:val="30"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Heading3"><w:name w:val="heading 3"/><w:basedOn w:val="Normal"/><w:pPr><w:outlineLvl w:val="2"/><w:spacing w:before="160" w:after="80"/></w:pPr><w:rPr><w:b/><w:sz w:val="26"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="ListPara"><w:name w:val="List Paragraph"/><w:basedOn w:val="Normal"/><w:pPr><w:ind w:left="420"/></w:pPr></w:style>
</w:styles>`

function wp(text: string, style: string | null = null): string {
  const pPr = style ? `<w:pPr><w:pStyle w:val="${style}"/></w:pPr>` : ''
  const runs = String(text ?? '')
    .split(/\r?\n/)
    .map((seg) => `<w:r><w:t xml:space="preserve">${esc(seg)}</w:t></w:r>`)
    .join('')
  return `<w:p>${pPr}${runs}</w:p>`
}

function docxTable(model: TableModel): string {
  const byPos = new Map<string, (typeof model.cells)[number]>()
  for (const cell of model.cells || []) byPos.set(`${cell.r}:${cell.c}`, cell)
  const vmerge = new Array<number>(model.nCols).fill(0)
  const rowsXml: string[] = []
  for (let r = 0; r < model.nRows; r++) {
    const tcs: string[] = []
    let c = 0
    while (c < model.nCols) {
      if (vmerge[c] > 0) {
        tcs.push('<w:tc><w:tcPr><w:vMerge/></w:tcPr><w:p/></w:tc>')
        vmerge[c]--
        c++
        continue
      }
      const cell = byPos.get(`${r}:${c}`)
      if (cell) {
        const rs = cell.rowSpan || 1
        const cs = cell.colSpan || 1
        let tcPr = ''
        if (cs > 1) tcPr += `<w:gridSpan w:val="${cs}"/>`
        if (rs > 1) {
          tcPr += '<w:vMerge w:val="restart"/>'
          for (let k = 0; k < cs; k++) vmerge[c + k] = rs - 1
        }
        tcs.push(`<w:tc><w:tcPr>${tcPr}</w:tcPr>${wp(cell.text)}</w:tc>`)
        c += cs
      } else {
        tcs.push('<w:tc><w:tcPr/><w:p/></w:tc>')
        c++
      }
    }
    rowsXml.push(`<w:tr>${tcs.join('')}</w:tr>`)
  }
  const borders =
    '<w:tblBorders>' +
    ['top', 'left', 'bottom', 'right', 'insideH', 'insideV']
      .map((s) => `<w:${s} w:val="single" w:sz="4" w:color="999999"/>`)
      .join('') +
    '</w:tblBorders>'
  const grid = `<w:tblGrid>${Array.from({ length: model.nCols }, () => '<w:gridCol w:w="2400"/>').join('')}</w:tblGrid>`
  return `<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/>${borders}</w:tblPr>${grid}${rowsXml.join('')}</w:tbl>`
}

export function buildDocx(blocks: DocBlock[]): Uint8Array {
  const body: string[] = []
  for (const b of blocks || []) {
    switch (b.kind) {
      case 'h1': body.push(wp(b.text, 'Heading1')); break
      case 'h2': body.push(wp(b.text, 'Heading2')); break
      case 'h3': body.push(wp(b.text, 'Heading3')); break
      case 'li-ul': (b.items || []).forEach((it) => body.push(wp('• ' + it, 'ListPara'))); break
      case 'li-ol': (b.items || []).forEach((it, i) => body.push(wp(`${i + 1}. ` + it, 'ListPara'))); break
      case 'table':
        if (b.table) {
          body.push(docxTable(b.table))
          body.push(wp(''))
        }
        break
      default: body.push(wp(b.text))
    }
  }
  const document = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>${body.join('')}<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1800" w:bottom="1440" w:left="1800"/></w:sectPr></w:body></w:document>`
  return zipStore([
    {
      name: '[Content_Types].xml',
      data: `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/></Types>`,
    },
    {
      name: '_rels/.rels',
      data: `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>`,
    },
    {
      name: 'word/_rels/document.xml.rels',
      data: `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>`,
    },
    { name: 'word/styles.xml', data: DOCX_STYLES },
    { name: 'word/document.xml', data: document },
  ])
}

export function buildHtmlDoc(blocks: DocBlock[]): string {
  const out: string[] = []
  for (const b of blocks || []) {
    switch (b.kind) {
      case 'h1': out.push(`<h1>${esc(b.text)}</h1>`); break
      case 'h2': out.push(`<h2>${esc(b.text)}</h2>`); break
      case 'h3': out.push(`<h3>${esc(b.text)}</h3>`); break
      case 'li-ul': out.push('<ul>' + (b.items || []).map((i) => `<li>${esc(i)}</li>`).join('') + '</ul>'); break
      case 'li-ol': out.push('<ol>' + (b.items || []).map((i) => `<li>${esc(i)}</li>`).join('') + '</ol>'); break
      case 'table': if (b.table) out.push(buildHtmlTable(b.table)); break
      default: out.push(`<p>${esc(b.text).replace(/\r?\n/g, '<br>')}</p>`)
    }
  }
  return `<!DOCTYPE html><html><head><meta charset="utf-8"><style>body{font-family:"Microsoft YaHei",Calibri;line-height:1.6}table{border-collapse:collapse}td{border:1px solid #999;padding:4px 8px}</style></head><body>${out.join('\n')}</body></html>`
}
