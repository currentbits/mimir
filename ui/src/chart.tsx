// A chart in a reply: small SVG in the app's own look, the same design as the picture a chat app gets (chart.rs).
// Thin marks, a few round gridlines, bars from zero, a legend for two or more series with a shape per series (colour is
// never the only cue), values at the lines' ends. Every point reads on hover, tap and the arrow keys, and a screen
// reader hears a summary; the numbers are a tap away as a table (comparison.tsx).
import './chart.css'
import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { describe, places, thin, tick, ticks, timeline, value as valueOf, type ChartData } from './chart.core'

const TEXT = 11.5
let ctx2d: CanvasRenderingContext2D | null | undefined
/** How wide a label draws in the axis font, to thin and cut them before they collide. */
function width(s: string): number {
  if (ctx2d === undefined) {
    ctx2d = document.createElement('canvas').getContext('2d')
    if (ctx2d) ctx2d.font = `${TEXT}px ${getComputedStyle(document.body).fontFamily || 'system-ui'}`
  }
  return ctx2d ? ctx2d.measureText(s).width : s.length * TEXT * 0.56
}

function fit(s: string, max: number): string {
  if (width(s) <= max) return s
  let t = s
  while (t && width(t + '…') > max) t = t.slice(0, -1)
  return t.trimEnd() + '…'
}

/** A series' marker: circle, square, triangle, diamond. */
export function Shape({ i, x, y, r, className }: { i: number; x: number; y: number; r: number; className?: string }) {
  const s = i % 4
  if (s === 0) return <circle className={className} cx={x} cy={y} r={r} />
  if (s === 1) return <rect className={className} x={x - r * 0.9} y={y - r * 0.9} width={r * 1.8} height={r * 1.8} />
  const k = r * 1.2
  const d = s === 2 ? `M${x} ${y - k}L${x + k * 0.95} ${y + k * 0.7}L${x - k * 0.95} ${y + k * 0.7}Z` : `M${x} ${y - k}L${x + k} ${y}L${x} ${y + k}L${x - k} ${y}Z`
  return <path className={className} d={d} />
}

function barPath(x: number, w: number, base: number, end: number): string {
  const h = Math.abs(end - base), r = Math.min(4, w / 2, h)
  // Rounded at the value's end, square on the baseline.
  if (end <= base) return `M${x} ${base}V${end + r}Q${x} ${end} ${x + r} ${end}H${x + w - r}Q${x + w} ${end} ${x + w} ${end + r}V${base}Z`
  return `M${x} ${base}V${end - r}Q${x} ${end} ${x + r} ${end}H${x + w - r}Q${x + w} ${end} ${x + w} ${end - r}V${base}Z`
}

export function Chart({ data }: { data: ChartData }) {
  const box = useRef<HTMLDivElement>(null)
  const [w, setW] = useState(520)
  const [at, setAt] = useState<number | null>(null)
  const [said, setSaid] = useState('')
  const sum = useId()
  useEffect(() => {
    const el = box.current
    if (!el) return
    // As narrow as its bubble gets (a 320 px phone): never wider than the room it has.
    const ro = new ResizeObserver(([e]) => setW(Math.max(120, Math.round(e.contentRect.width))))
    ro.observe(el)
    return () => ro.disconnect()
  }, [])

  const { kind, labels, series, unit } = data
  const n = labels.length
  // With as many decimals as it takes to tell its numbers apart.
  const digits = useMemo(() => places(data), [data])
  const value = (v: number, u: string) => valueOf(v, u, digits)
  // A line's dates sit where they fall in time.
  const when = useMemo(() => kind === 'line' ? data.at ?? timeline(labels) : null, [kind, data.at, labels])
  const narrow = w < 420
  const h = narrow ? 190 : 230
  const layout = useMemo(() => {
    const vals = series.flatMap(s => s.values.filter((v): v is number => v !== null))
    let lo = Math.min(...vals), hi = Math.max(...vals)
    if (kind === 'bar') { lo = Math.min(lo, 0); hi = Math.max(hi, 0) }
    const t = ticks(lo, hi, narrow ? 4 : 5)
    const ymin = t.ticks[0], ymax = t.ticks[t.ticks.length - 1]
    const reach = Math.max(Math.abs(ymin), Math.abs(ymax))
    const tickText = t.ticks.map(v => tick(v, t.step, reach, unit))
    const ends = kind === 'line' ? series.map(s => { const i = s.values.findLastIndex(v => v !== null); return i < 0 ? null : { i, v: s.values[i]! } }) : []
    const endRoom = kind === 'line' ? Math.max(0, ...ends.map(e => e ? width(valueOf(e.v, unit, digits)) : 0)) + 12 : 4
    const x0 = Math.max(...tickText.map(width)) + 8, x1 = w - endRoom, y0 = 8, y1 = h - 24
    const slot = (x1 - x0) / n
    const xOf = (i: number) => kind === 'bar' ? x0 + slot * (i + 0.5) : when ? x0 + (x1 - x0) * (when[i] - when[0]) / (when[n - 1] - when[0])
      : n === 1 ? (x0 + x1) / 2 : x0 + (x1 - x0) * i / (n - 1)
    const yOf = (v: number) => y1 - (v - ymin) / (ymax - ymin) * (y1 - y0)
    const shownLabels = labels.map(l => fit(l, narrow ? 80 : 110))
    const shown = thin(labels.map((_, i) => xOf(i)), shownLabels.map(width), 0, w)
    return { t, ymin, ymax, tickText, ends, x0, x1, y0, y1, slot, xOf, yOf, shownLabels, shown }
  }, [series, kind, unit, labels, n, w, h, narrow, when, digits])
  const { t, ymin, ymax, tickText, x0, x1, y0, y1, slot, xOf, yOf, shownLabels, shown } = layout

  const k = series.length
  const gap = slot > 12 ? 2 : 1
  const bw = Math.min(24, Math.max(1, (slot * 0.72 - gap * (k - 1)) / k))
  const group = bw * k + gap * (k - 1)
  const base = yOf(Math.min(Math.max(0, ymin), ymax))
  const few = n <= 24

  const point = (i: number) => `${labels[i]}: ${series.map(s => `${k > 1 ? s.name + ' ' : ''}${s.values[i] === null ? 'no number' : value(s.values[i]!, unit)}`).join(', ')}`
  const go = (i: number | null) => { setAt(i); if (i !== null) setSaid(point(i)) }
  const keys = (e: React.KeyboardEvent) => {
    const next = e.key === 'ArrowRight' || e.key === 'ArrowDown' ? Math.min(n - 1, (at ?? -1) + 1)
      : e.key === 'ArrowLeft' || e.key === 'ArrowUp' ? Math.max(0, (at ?? n) - 1)
      : e.key === 'Home' ? 0 : e.key === 'End' ? n - 1 : null
    if (next !== null) { e.preventDefault(); go(next) }
    else if (e.key === 'Escape' && at !== null) { e.stopPropagation(); setAt(null) }
  }

  // Values at the lines' ends, unless they'd sit on top of each other (the legend, tooltip and table have them then).
  const ends = layout.ends.flatMap((e, j) => e ? [{ j, y: yOf(e.v), text: value(e.v, unit) }] : []).sort((a, b) => a.y - b.y)
  const endsFit = ends.every((e, i) => i === 0 || e.y - ends[i - 1].y >= 14)
  const tips = kind === 'bar' && k === 1 && n <= 12

  // Beside the point, on the side with more room, so it never covers the title, the switch or the legend.
  const tipLeft = at === null || xOf(at) < w / 2
  const tipX = at === null ? 0 : xOf(at) + (tipLeft ? 12 : -12)
  // Never past the chart's edge, where it would be cut off (a narrow phone): over the point then, but readable.
  const tip = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    const el = tip.current
    if (!el) return
    const own = el.offsetWidth
    el.style.left = `${tipLeft ? Math.max(0, Math.min(tipX, w - own)) : Math.min(w, Math.max(tipX, own))}px`
  }, [at, tipX, tipLeft, w])
  return (
    <figure className="chart" ref={box}>
      {k > 1
        ? <ul className="chart-legend">{series.map((s, j) => <li key={j}><svg width={12} height={12} aria-hidden="true"><Shape i={kind === 'line' ? j : 1} x={6} y={6} r={4.2} className={`chart-c${j}`} /></svg>{s.name}</li>)}</ul>
        : !data.title && <figcaption className="chart-caption">{series[0].name}</figcaption>}
      <div className="chart-plot" tabIndex={0} role="group" aria-roledescription="chart" aria-label={`${data.title || series.map(s => s.name).join(', ')}. Arrow keys read each point.`}
        aria-describedby={sum} onKeyDown={keys} onBlur={() => setAt(null)}
        onPointerLeave={e => { if (e.pointerType === 'mouse') setAt(null) }}>
        <svg width={w} height={h} aria-hidden="true">
          {t.ticks.map((v, i) => (
            <g key={i}>
              <line className={v === 0 ? 'chart-zero' : 'chart-grid'} x1={x0} x2={x1} y1={Math.round(yOf(v)) + 0.5} y2={Math.round(yOf(v)) + 0.5} />
              <text className="chart-tick" x={x0 - 6} y={yOf(v) + 4} textAnchor="end">{tickText[i]}</text>
            </g>
          ))}
          {ymin < 0 && ymax > 0 && !t.ticks.includes(0) && <line className="chart-zero" x1={x0} x2={x1} y1={yOf(0)} y2={yOf(0)} />}
          {shown.map(({ i, x }) => <text key={i} className="chart-tick" x={x} y={h - 6} textAnchor="middle">{shownLabels[i]}</text>)}
          {at !== null && (kind === 'bar'
            ? <rect className="chart-band" x={xOf(at) - slot / 2} width={slot} y={y0} height={y1 - y0} rx={4} />
            : <line className="chart-cross" x1={xOf(at)} x2={xOf(at)} y1={y0} y2={y1} />)}
          {kind === 'bar' ? series.map((s, j) => (
            <g key={j} className={`chart-bars chart-c${j}`}>
              {s.values.map((v, i) => {
                if (v === null) return null
                const x = xOf(i) - group / 2 + j * (bw + gap)
                const end = v === 0 ? base : yOf(v) === base ? base - Math.sign(v) : yOf(v)
                return (
                  <g key={i}>
                    {v !== 0 && <path d={barPath(x, bw, base, end)} />}
                    {tips && width(value(v, unit)) < slot - 4 && <text className="chart-value" x={x + bw / 2} y={v >= 0 ? end - 5 : end + 13} textAnchor="middle">{value(v, unit)}</text>}
                  </g>
                )
              })}
            </g>
          )) : series.map((s, j) => {
            let d = '', open = false
            s.values.forEach((v, i) => {
              // A gap breaks the line rather than bridging what isn't known.
              if (v === null) { open = false; return }
              d += `${open ? 'L' : 'M'}${xOf(i).toFixed(1)} ${yOf(v).toFixed(1)}`
              open = true
            })
            const lastI = layout.ends[j]?.i
            return (
              <g key={j} className={`chart-line chart-c${j}`}>
                <path className="chart-stroke" d={d} />
                {s.values.map((v, i) => {
                  if (v === null) return null
                  const alone = (s.values[i - 1] ?? null) === null && (s.values[i + 1] ?? null) === null
                  return (few || alone || i === lastI || i === at) && <Shape key={i} i={j} x={xOf(i)} y={yOf(v)} r={i === at ? 5 : i === lastI ? 4.5 : 3.5} className="chart-dot" />
                })}
              </g>
            )
          })}
          {kind === 'line' && endsFit && ends.map(e => <text key={e.j} className="chart-value" x={x1 + 8} y={e.y + 4}>{e.text}</text>)}
          {/* Hit areas bigger than the marks: a band per point, the plot's full height. */}
          {labels.map((_, i) => {
            // From halfway to the point before to halfway to the next (dates in time sit unevenly).
            const from = kind === 'bar' || n === 1 ? xOf(i) - slot / 2 : i === 0 ? 0 : (xOf(i - 1) + xOf(i)) / 2
            const to = kind === 'bar' || n === 1 ? xOf(i) + slot / 2 : i === n - 1 ? w : (xOf(i) + xOf(i + 1)) / 2
            return <rect key={i} className="chart-hit" x={from} width={Math.max(0, to - from)} y={0} height={h}
              onPointerEnter={e => { if (e.pointerType === 'mouse') go(i) }} onPointerDown={() => go(at === i ? null : i)} />
          })}
        </svg>
        {at !== null && (
          <div className={`chart-tip${tipLeft ? '' : ' flip'}`} ref={tip} aria-hidden="true">
            <b>{labels[at]}</b>
            {series.map((s, j) => (
              <span key={j}>
                {k > 1 && <svg width={10} height={10}><Shape i={kind === 'line' ? j : 1} x={5} y={5} r={3.6} className={`chart-c${j}`} /></svg>}
                {k > 1 && <span className="chart-tip-name">{s.name}</span>}
                <span className="chart-tip-v">{s.values[at] === null ? '–' : value(s.values[at]!, unit)}</span>
              </span>
            ))}
          </div>
        )}
      </div>
      <span id={sum} className="cmp-sr">{describe(data)}</span>
      <span className="cmp-sr" role="status" aria-live="polite">{said}</span>
    </figure>
  )
}
