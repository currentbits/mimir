// A small Markdown renderer for bot replies. Builds React elements (never raw HTML), so a reply
// can't inject markup. Covers what chat models actually write: paragraphs, lists, headings,
// quotes, code, bold/italic, links, checklists and tables.
import { Icon, tell } from './ui'
import { memo, useEffect, useState, type ReactNode } from 'react'
import { inDesktop, invoke, localInvoke, saveDownload } from './api'
import { ComparisonTable } from './comparison'
import { fingerprint, interactive } from './comparison.core'
import { chartLine, fromBlock, value, type ChartKind } from './chart.core'

// Each block knows the source lines it came from (`at`: first and last, from 0; an item's or a row's too), marked on
// what's rendered as data-lines, so a selection maps back to exact source (comment.tsx).
type Lines = [number, number]
type Block = { at: Lines } & (
  | { kind: 'p' | 'h' | 'quote'; text: string }
  | { kind: 'ul' | 'ol'; items: { text: string; line: number; at: Lines }[] }
  | { kind: 'code'; text: string }
  | { kind: 'table'; rows: string[][]; at_rows: number[]; chart?: { kind: ChartKind; unit: string; title: string } })

const BULLET = /^\s*[-*•]\s+(.*)$/
const NUMBER = /^\s*\d+[.)]\s+(.*)$/

export function blocks(md: string): Block[] {
  const lines = md.replace(/\r/g, '').split('\n')
  const out: Block[] = []
  let para: string[] = []
  let from = 0
  const flush = () => { if (para.length) { out.push({ kind: 'p', text: para.join('\n'), at: [from, from + para.length - 1] }); para = [] } }
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i]
    if (line.trim().startsWith('```')) {
      flush()
      const code: string[] = []
      const start = i
      while (++i < lines.length && !lines[i].trim().startsWith('```')) code.push(lines[i])
      out.push({ kind: 'code', text: code.join('\n'), at: [start, Math.min(i, lines.length - 1)] })
      continue
    }
    const h = line.match(/^#{1,6}\s+(.*)$/)
    const list = line.match(BULLET) ? 'ul' : line.match(NUMBER) ? 'ol' : null
    if (h) { flush(); out.push({ kind: 'h', text: h[1], at: [i, i] }) }
    else if (list) {
      flush()
      const re = list === 'ul' ? BULLET : NUMBER
      const items: { text: string; line: number; at: Lines }[] = []
      for (; i < lines.length; i++) {
        const m = lines[i].match(re)
        if (m) items.push({ text: m[1], line: i, at: [i, i] })
        else if (/^\s{2,}\S/.test(lines[i]) && items.length) { const last = items[items.length - 1]; last.text += ' ' + lines[i].trim(); last.at[1] = i }
        else { i--; break }
      }
      out.push({ kind: list, items, at: [items[0].at[0], items[items.length - 1].at[1]] })
    }
    // A table, or a `chart` tool's numbers: its `[[chart:…]]` line, then a table (chart.core).
    else if (line.trim().startsWith('|') || (chartLine(line) && lines[i + 1]?.trim().startsWith('|'))) {
      flush()
      const rows: string[][] = []
      const atRows: number[] = []
      const start = i
      const chart = chartLine(line) ?? undefined
      if (chart) i++
      for (; i < lines.length && lines[i].trim().startsWith('|'); i++) {
        // The |---|---| line under the header says nothing itself.
        if (!/^[\s|:-]+$/.test(lines[i])) { rows.push(lines[i].trim().replace(/^\||\|$/g, '').split('|').map(c => c.trim())); atRows.push(i) }
      }
      i--
      out.push({ kind: 'table', rows, at_rows: atRows, at: [start, i], chart })
    }
    else if (/^>\s?/.test(line)) { flush(); out.push({ kind: 'quote', text: line.replace(/^>\s?/, ''), at: [i, i] }) }
    else if (!line.trim()) flush()
    else { if (!para.length) from = i; para.push(line) }
  }
  flush()
  return out
}

/** Open links in the user's browser, never inside the app window. */
export function openLink(e: React.MouseEvent<HTMLAnchorElement>) {
  e.preventDefault()
  const url = e.currentTarget.href
  if (inDesktop) localInvoke('open_url', { url }).catch(e => tell(`Couldn't open the link: ${e}`))
  else window.open(url, '_blank', 'noopener,noreferrer')
}

const INLINE = /(`[^`\n]+`)|(\*\*[^*\n]+\*\*)|(\*[^*\s][^*\n]*\*)|((?<![\w])_[^_\s][^_\n]*_(?![\w]))|(\[[^\]\n]+\]\(https?:\/\/[^\s)]+\))|(https?:\/\/[^\s<>]*[^\s<>.,;:!?)\]'"])/g

export function inline(text: string): ReactNode[] {
  const out: ReactNode[] = []
  let last = 0
  let k = 0
  for (const m of text.matchAll(INLINE)) {
    const t = m[0]
    if (m.index! > last) out.push(...breaks(text.slice(last, m.index), k++))
    if (m[1]) out.push(<code key={k++}>{t.slice(1, -1)}</code>)
    else if (m[2]) out.push(<strong key={k++}>{inline(t.slice(2, -2))}</strong>)
    else if (m[3] || m[4]) out.push(<em key={k++}>{inline(t.slice(1, -1))}</em>)
    else if (m[5]) {
      const [, label, href] = t.match(/^\[([^\]]+)\]\((.+)\)$/)!
      // Every labelled link says where it really goes (as the browser reads the address: look-alike letters show as
      // xn--…), unless the label is just that address.
      const target = (() => { try { return new URL(href).hostname.toLowerCase().replace(/^www\./, '') } catch { return '' } })()
      const plain = label.replace(/[*_`]/g, '').trim().toLowerCase().replace(/^https?:\/\//, '').replace(/^www\./, '').replace(/\/.*$/, '')
      out.push(<a key={k++} href={href} onClick={openLink} title={href}>{inline(label)}{target && plain !== target && <small className="link-real"> ({target})</small>}</a>)
    } else out.push(<a key={k++} href={t} onClick={openLink}>{t.replace(/^https?:\/\//, '')}</a>)
    last = m.index! + t.length
  }
  if (last < text.length) out.push(...breaks(text.slice(last), k++))
  return out
}

/** Single newlines inside a paragraph stay line breaks. */
function breaks(s: string, key: number): ReactNode[] {
  return s.split('\n').flatMap((part, i) => i ? [<br key={`${key}-${i}`} />, part] : [part])
}

const BOX = /^\[([ xX])\]\s+(.*)$/s
const lines = (at: Lines) => `${at[0]}-${at[1]}`

// memo: a chat redraws on every poll, and its old replies haven't changed.
// onTick: checklist items can be ticked (a pinned card), with the line's number and text as written.
export const Markdown = memo(function Markdown({ text, caret, onTick, tracker }: { tracker?: import('./tracker-save').TrackerSource; text: string; caret?: boolean; onTick?: (line: number, was: string) => void }) {
  const bs = blocks(text)
  const src = text.replace(/\r/g, '').split('\n')
  const item = (it: { text: string; line: number }) => {
    const box = it.text.match(BOX)
    if (!box) return inline(it.text)
    const on = box[1] !== ' '
    return <label className={`md-check${on ? ' done' : ''}`}><input type="checkbox" checked={on} disabled={!onTick} onChange={() => onTick?.(it.line, src[it.line])} />{inline(box[2])}</label>
  }
  return (
    <div className="md">
      {bs.map((b, i) => {
        const end = caret && i === bs.length - 1 ? <span className="caret" /> : null
        const at = lines(b.at)
        switch (b.kind) {
          case 'h': return <p key={i} className="md-h" data-lines={at}>{inline(b.text)}{end}</p>
          case 'quote': return <blockquote key={i} data-lines={at}>{inline(b.text)}{end}</blockquote>
          case 'code': return <pre key={i} data-lines={at}><code>{b.text}</code>{end}</pre>
          case 'ul': return <ul key={i} className={b.items.every(t => BOX.test(t.text)) ? 'md-checks' : undefined}>{b.items.map((t, j) => <li key={j} data-lines={lines(t.at)}>{item(t)}{j === b.items.length - 1 && end}</li>)}</ul>
          case 'ol': return <ol key={i}>{b.items.map((t, j) => <li key={j} data-lines={lines(t.at)}>{item(t)}{j === b.items.length - 1 && end}</li>)}</ol>
          // A finished table worth comparing gets sorting, a shortlist and export; one still streaming in, or a small
          // one, stays plain. The key resets those controls whenever the table's content changes. Its rows can be
          // sorted, so only the table as a whole knows its lines.
          // A chart tool's numbers show as a chart first, their table a tap away, with the values written out in it.
          case 'table': {
            const drawn = b.chart && !end ? fromBlock(b.chart, b.rows) : null
            if (drawn) {
              const rows = b.rows.map((r, j) => j ? r.map((c, k) => k && c !== '' ? value(Number(c), drawn.unit) : c) : r)
              return <div key={`${i}:${fingerprint(b.rows)}`} data-lines={at}><ComparisonTable rows={rows} render={inline} chart={drawn} /></div>
            }
            const title = b.chart?.title ? <p className="md-h">{b.chart.title}</p> : null
            return !end && interactive(b.rows) ? <div key={`${i}:${fingerprint(b.rows)}`} data-lines={at}>{title}<ComparisonTable source={b.chart ? undefined : tracker} rows={b.rows} render={inline} /></div> : (
            <div key={i} className="md-table" data-lines={at}>{title}<table>
              <thead><tr data-lines={lines([b.at_rows[0], b.at_rows[0]])}>{b.rows[0]?.map((c, j) => <th key={j}>{inline(c)}</th>)}</tr></thead>
              <tbody>{b.rows.slice(1).map((r, j) => <tr key={j} data-lines={lines([b.at_rows[j + 1], b.at_rows[j + 1]])}>{r.map((c, k) => <td key={k}>{inline(c)}</td>)}</tr>)}</tbody>
            </table>{end}</div>
          )
          }
          default: return <p key={i} data-lines={at}>{inline(b.text)}{end}</p>
        }
      })}
      {caret && bs.length === 0 && <span className="caret" />}
    </div>
  )
})

const SENT = /^\s*\[\[file:([^\]]+)\]\]\s*$/

/** A reply's text without the `[[file:…]]` lines for files the bot sent, and their names. */
export function splitSent(text: string): [string, string[]] {
  const files: string[] = []
  const kept = text.split('\n').filter(l => { const m = l.match(SENT); if (m) files.push(m[1]); return !m })
  return [kept.join('\n').trimEnd(), files]
}

/** A file a bot sent to the chat: a photo shown in place, anything else a chip that saves it. */
export function SentFile({ chatId, name }: { chatId: number; name: string }) {
  const [file, setFile] = useState<{ name: string; data: string } | null>(null)
  const [gone, setGone] = useState(false)
  useEffect(() => { invoke<{ name: string; data: string }>('sent_file', { chatId, name }).then(setFile, () => setGone(true)) }, [chatId, name])
  const shown = file?.name ?? name.replace(/^sent--?\d+-[0-9a-f]+-/, '')
  if (file && /\.(jpe?g|png|gif|webp)$/i.test(file.name)) {
    const type = /\.png$/i.test(file.name) ? 'png' : /\.gif$/i.test(file.name) ? 'gif' : /\.webp$/i.test(file.name) ? 'webp' : 'jpeg'
    return <img className="sent-photo" src={`data:image/${type};base64,${file.data}`} alt={shown} />
  }
  const save = () => {
    if (!file) return
    saveDownload(file.name, Uint8Array.from(atob(file.data), c => c.charCodeAt(0)), 'application/octet-stream').then(where => tell(`Saved ${file.name} to ${where}.`), e => tell(`Couldn't save it: ${e}`))
  }
  return <button className="btn sent-file" disabled={!file} onClick={save} title={gone ? 'This file is gone (sent files are kept 60 days)' : 'Save'}><Icon name="file" size={14} />{shown}</button>
}
