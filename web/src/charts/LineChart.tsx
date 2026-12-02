// Daily series with an optional dashed baseline (e.g. resting HR vs its 30-day baseline).
// Gaps (null) break the line. Crosshair + readout line on hover / tap / drag / arrow keys.
import { useWidth, useScrub, Readout, ticks } from './common'
import { shortDate } from '../format'

export type LinePoint = { date: string; value: number | null; baseline?: number | null }

type Props = {
  points: LinePoint[]
  height?: number
  unit: string
  digits?: number
  baselineLabel?: string
  /** Clamp the y domain to include these values (e.g. 0 or 100 for scores). */
  domain?: [number | null, number | null]
  /** Fill under the line; only meaningful when the axis starts at zero. */
  area?: boolean
  /** Smallest y range to show, centred on the data, so a 1 bpm wobble doesn't look like a cliff. */
  minSpan?: number
}

const PAD = { top: 8, right: 14, bottom: 26, left: 36 }
// Below this many days with data, every point gets a dot and the plot is cropped and shorter
// (pages show one "collecting data" note; see SPARSE_DAYS).
export const SPARSE_DAYS = 7
const SPARSE = SPARSE_DAYS

export function LineChart({ points: all, height: fullHeight = 170, unit, digits = 0, baselineLabel, domain, area = false, minSpan = 0 }: Props) {
  const [ref, width] = useWidth<HTMLDivElement>()
  const scrubX = useScrub(ref)
  // While data is sparse, show only the days since the first value, so a few nights fill the plot
  // instead of sitting at the edge of an empty month.
  const count = all.filter((p) => p.value != null).length
  const sparse = count < SPARSE
  const first = all.findIndex((p) => p.value != null)
  const height = sparse ? Math.round(fullHeight * 0.75) : fullHeight
  const points = sparse && first >= 0 ? all.slice(first) : all
  const values = points.flatMap((p) => [p.value, p.baseline ?? null]).filter((v): v is number => v != null)
  const hasData = points.some((p) => p.value != null)
  const dMin = Math.min(...values)
  const dMax = Math.max(...values)
  const pad = Math.max(0, (minSpan - (dMax - dMin)) / 2)
  const lo = domain?.[0] ?? dMin - pad
  const hi = domain?.[1] ?? dMax + pad
  const yt = hasData ? ticks(Math.min(lo, ...values), Math.max(hi, ...values), 4, digits === 0 || hi - lo >= 4 ? 1 : 0) : [0, 1]
  const [y0, y1] = [yt[0], yt[yt.length - 1]]
  const iw = Math.max(width - PAD.left - PAD.right, 1)
  const ih = height - PAD.top - PAD.bottom
  const x = (i: number) => PAD.left + (points.length <= 1 ? iw / 2 : (i / (points.length - 1)) * iw)
  const y = (v: number) => PAD.top + ih - ((v - y0) / (y1 - y0)) * ih

  const segments = (key: 'value' | 'baseline') => {
    const out: string[][] = []
    let cur: string[] = []
    points.forEach((p, i) => {
      const v = p[key]
      if (v == null) {
        if (cur.length) out.push(cur)
        cur = []
      } else cur.push(`${x(i).toFixed(1)},${y(v).toFixed(1)}`)
    })
    if (cur.length) out.push(cur)
    return out
  }
  const latest = [...points].reverse().find((p) => p.value != null)
  const summary = latest?.value != null ? `${count} days with data, latest ${latest.value.toFixed(digits)} ${unit} on ${shortDate(latest.date)}` : `No ${unit} data`
  const lines = segments('value')
  const base = segments('baseline')
  const active = scrubX == null || !width ? null : Math.max(0, Math.min(points.length - 1, Math.round(((scrubX - PAD.left) / iw) * (points.length - 1))))
  const ap = active == null ? null : points[active]
  const labelEvery = Math.max(1, Math.ceil(points.length / Math.max(2, Math.floor(iw / 60))))

  return (
    <div className="chart" ref={ref} role="group" aria-label={summary}>
      {hasData && (
        /* Idle, the readout shows the latest day; inspecting replaces it with the day under the finger. */
        <Readout idle="">
          {(() => {
            const p = ap ?? latest
            if (!p) return null
            return (
              <>
                <b>{shortDate(p.date)}</b>
                <span><i className="key-line" /><b>{p.value == null ? '–' : p.value.toFixed(digits)}</b> {unit}</span>
                {p.baseline != null && <span className="muted"><i className="key-base" />{baselineLabel ?? 'baseline'} <b>{p.baseline.toFixed(digits)}</b></span>}
                {!ap && <span className="pill">latest</span>}
              </>
            )
          })()}
        </Readout>
      )}
      {width > 0 && hasData && (
        <svg width={width} height={height} aria-hidden>
          {yt.map((t) => (
            <g key={t}>
              <line className="gridline" x1={PAD.left} x2={width - PAD.right} y1={y(t)} y2={y(t)} />
              <text className="axis-label" x={PAD.left - 6} y={y(t) + 3} textAnchor="end">{t}</text>
            </g>
          ))}
          {points.map((p, i) =>
            i % labelEvery === 0 ? (
              <text key={p.date} className="axis-label" x={x(i)} y={height - 5} textAnchor="middle">{shortDate(p.date)}</text>
            ) : null,
          )}
          {area && !sparse && lines.map((seg, i) => (
            <path key={`a${i}`} className="area" d={`M${seg[0].split(',')[0]},${y(y0)} L${seg.join(' L')} L${seg[seg.length - 1].split(',')[0]},${y(y0)} Z`} />
          ))}
          {base.map((seg, i) => <polyline key={`b${i}`} className="baseline" points={seg.join(' ')} />)}
          {lines.map((seg, i) => (seg.length > 1 ? <polyline key={`l${i}`} className="line" points={seg.join(' ')} /> : null))}
          {lines.flatMap((seg, i) => (seg.length === 1 || sparse ? seg.map((pt) => <circle key={`d${i}${pt}`} className="dot" r={4} cx={+pt.split(',')[0]} cy={+pt.split(',')[1]} />) : []))}
          {ap && active != null && (
            <g>
              <line className="crosshair" x1={x(active)} x2={x(active)} y1={PAD.top} y2={PAD.top + ih} />
              {ap.value != null && <circle className="dot" r={4.5} cx={x(active)} cy={y(ap.value)} />}
            </g>
          )}
        </svg>
      )}
      {!hasData && <div className="empty">No data in this range yet.</div>}
    </div>
  )
}
