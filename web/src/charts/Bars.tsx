// Daily bars (steps). The last bar is today and gets the lime "now" accent.
import { useWidth, useScrub, Readout, ticks } from './common'
import { shortDate } from '../format'

type Props = {
  points: { date: string; value: number | null }[]
  unit: string
  height?: number
  /** False when the last day is only partially synced: it then drops the lime "now" accent. */
  lastIsCurrent?: boolean
}

const PAD = { top: 8, right: 14, bottom: 26, left: 42 }
// Below this many days with data, show a "collecting data" note (as LineChart does).
const SPARSE = 7
const MIN_BAR = 6

export function Bars({ points: all, unit, height = 150, lastIsCurrent = true }: Props) {
  const [ref, width] = useWidth<HTMLDivElement>()
  const scrubX = useScrub(ref)
  // While data is sparse, show only the days since the first value.
  const count = all.filter((p) => p.value != null).length
  const first = all.findIndex((p) => p.value != null)
  const points = count < SPARSE && first >= 0 ? all.slice(first) : all
  const max = Math.max(1, ...points.map((p) => p.value ?? 0))
  const yt = ticks(0, max, 3, 1)
  const top = yt[yt.length - 1]
  const iw = Math.max(width - PAD.left - PAD.right, 1)
  const ih = height - PAD.top - PAD.bottom
  const slot = iw / Math.max(points.length, 1)
  const gap = Math.min(2, slot * 0.3)
  const y = (v: number) => PAD.top + ih - (v / top) * ih
  const active = scrubX == null ? null : Math.max(0, Math.min(points.length - 1, Math.floor((scrubX - PAD.left) / slot)))
  const ap = active == null ? null : points[active]
  const labelEvery = Math.max(1, Math.ceil(points.length / Math.max(2, Math.floor(iw / 60))))
  const fmt = (v: number) => (v >= 1000 ? `${+(v / 1000).toFixed(1)}k` : String(v))

  return (
    <div className="chart" ref={ref} role="group" aria-label={`${count} days with data, latest ${(points[points.length - 1]?.value ?? 0).toLocaleString('en')} ${unit} today`}>
      {/* Idle, the readout shows the latest day; inspecting replaces it with the day under the finger. */}
      <Readout idle="">
        {(ap ?? points[points.length - 1]) && (() => {
          const p = ap ?? points[points.length - 1]
          return <><b>{shortDate(p.date)}</b><span><b>{p.value == null ? '–' : p.value.toLocaleString('en')}</b> {unit}</span>{!ap && <span className="pill">latest</span>}</>
        })()}
      </Readout>
      {width > 0 && (
        <svg width={width} height={height} aria-hidden>
          {yt.map((t) => (
            <g key={t}>
              <line className="gridline" x1={PAD.left} x2={width - PAD.right} y1={y(t)} y2={y(t)} />
              <text className="axis-label" x={PAD.left - 6} y={y(t) + 3} textAnchor="end">{fmt(t)}</text>
            </g>
          ))}
          {points.map((p, i) => {
            const v = p.value ?? 0
            const h = Math.max(0, y(0) - y(v))
            const r = Math.min(4, (slot - gap) / 2, h)
            const bx = PAD.left + i * slot + gap / 2
            const bw = Math.max(slot - gap, MIN_BAR)
            // Rounded data end, square at the baseline.
            const d = h <= 0 ? '' : `M${bx},${y(0)} V${y(v) + r} Q${bx},${y(v)} ${bx + r},${y(v)} H${bx + bw - r} Q${bx + bw},${y(v)} ${bx + bw},${y(v) + r} V${y(0)} Z`
            return (
              <g key={p.date} opacity={active == null || active === i ? 1 : 0.55}>
                {d && <path className={`bar-mark${i === points.length - 1 && lastIsCurrent ? ' today' : ''}`} d={d} />}
                {i % labelEvery === 0 && <text className="axis-label" x={bx + bw / 2} y={height - 5} textAnchor="middle">{shortDate(p.date)}</text>}
              </g>
            )
          })}
        </svg>
      )}
    </div>
  )
}
