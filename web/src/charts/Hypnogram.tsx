// One night: the ring's sleep stages as rows (awake on top, deep at the bottom), heart rate
// below on the same time axis with resting HR dashed, and "probably awake" spans (the v1
// correction) shaded across both. Without stages (imported nights) only the HR band is drawn.
import { useWidth, useScrub, Readout, ticks } from './common'
import { clock } from '../format'
import type { StageSpan } from '../api/types/StageSpan'
import type { Hr } from '../api/types/Hr'
import type { Span } from '../api/types/Span'

type Props = {
  start: number
  end: number
  utcOffset: number
  stages: StageSpan[]
  hr: Hr[]
  restingHr: number | null
  probablyAwake: Span[]
}

type StageName = StageSpan['stage']
const ROWS: StageName[] = ['awake', 'rem', 'light', 'deep']
export const STAGE_LABEL: Record<StageName, string> = { awake: 'Awake', rem: 'REM', light: 'Light', deep: 'Deep', unknown: 'Unknown' }

const PAD = { left: 44, right: 8 }
const ROW_H = 28
const GAP = 26
const HR_H = 120
const AXIS_H = 18

export function Hypnogram({ start, end, utcOffset, stages, hr, restingHr, probablyAwake }: Props) {
  const [ref, width] = useWidth<HTMLDivElement>()
  const scrubX = useScrub(ref)
  const iw = Math.max(width - PAD.left - PAD.right, 1)
  // HR is shown from 30 min before to 30 min after the session; stages fill the middle.
  const t0 = Math.min(start, hr[0]?.ts ?? start)
  const t1 = Math.max(end, hr[hr.length - 1]?.ts ?? end)
  const x = (ts: number) => PAD.left + ((ts - t0) / Math.max(t1 - t0, 1)) * iw
  const STAGES_H = stages.length ? ROWS.length * ROW_H : 0
  const hrTop = stages.length ? STAGES_H + GAP : 8
  const bpm = hr.map((h) => h.bpm).concat(restingHr ? [restingHr] : [])
  // The axis tops out at resting + 35 bpm so wake-up spikes don't flatten the night. Values above it
  // are drawn flat along the top, which is labelled "N+" (those stretches are hatched as probably awake).
  const cap = restingHr != null ? Math.round(restingHr + 35) : Infinity
  const maxBpm = Math.max(...bpm)
  const clipped = bpm.length > 0 && maxBpm + 3 > cap
  const top = clipped ? cap : maxBpm + 3
  const yt = bpm.length ? ticks(Math.min(...bpm) - 3, top, 3, 1).filter((t) => t <= top) : [40, 80]
  const y0 = yt[0]
  const y1 = clipped ? cap : yt[yt.length - 1]
  const y = (v: number) => hrTop + HR_H - ((Math.min(v, y1) - y0) / (y1 - y0)) * HR_H
  const height = hrTop + HR_H + AXIS_H
  // Back-to-back spans of the same stage (gaps under 2 min) are drawn as one block.
  const blocks = stages.reduce<StageSpan[]>((out, s) => {
    const prev = out[out.length - 1]
    if (prev && prev.stage === s.stage && s.ts - (prev.ts + prev.secs) < 120) prev.secs = s.ts + s.secs - prev.ts
    else out.push({ ...s })
    return out
  }, [])
  const rowOf = (s: StageName) => Math.max(0, ROWS.indexOf(s === 'unknown' ? 'light' : s))

  // Hour labels on whole hours of local time.
  const hours: number[] = []
  const firstHour = Math.ceil((t0 + utcOffset) / 3600) * 3600 - utcOffset
  const stepH = iw < 420 ? 2 : 1
  for (let t = firstHour; t <= t1; t += 3600 * stepH) hours.push(t)

  const tAt = scrubX == null ? null : t0 + ((scrubX - PAD.left) / iw) * (t1 - t0)
  const stageAt = tAt == null ? null : stages.find((s) => tAt >= s.ts && tAt < s.ts + s.secs) ?? null
  const hrAt = tAt == null || !hr.length ? null : hr.reduce((a, b) => (Math.abs(b.ts - tAt) < Math.abs(a.ts - tAt) ? b : a))
  const awakeAt = tAt != null && probablyAwake.some((a) => tAt >= a.start && tAt < a.end)

  return (
    <div className="chart" ref={ref} role="group" aria-label={`Sleep stages and heart rate from ${clock(start, utcOffset)} to ${clock(end, utcOffset)}${restingHr != null ? `, resting ${Math.round(restingHr)} bpm` : ''}`}>
      {/* Fixed readout above the plot instead of a floating card, so nothing covers the night being read. */}
      <Readout idle="Tap or drag the chart to read a moment">
        {tAt != null && (
          <>
            <b>{clock(tAt, utcOffset)}</b>
            {stageAt ? <span><i className={`key-swatch stage-${stageAt.stage}`} />{STAGE_LABEL[stageAt.stage]}</span> : <span className="muted">outside session</span>}
            {hrAt && <span><b>{hrAt.bpm}</b> bpm</span>}
            {awakeAt && <span className="muted">probably awake</span>}
          </>
        )}
      </Readout>
      {width > 0 && (
        <svg width={width} height={height} aria-hidden>
          <defs>
            <pattern id="awake-hatch" width="6" height="6" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
              <line x1="0" y1="0" x2="0" y2="6" className="awake-hatch" />
            </pattern>
          </defs>
          {stages.length > 0 && <line className="band-split" x1={0} x2={width} y1={STAGES_H + GAP / 2} y2={STAGES_H + GAP / 2} />}
          {stages.length > 0 && ROWS.map((r, i) => (
            <g key={r}>
              <line className="gridline" x1={PAD.left} x2={width - PAD.right} y1={(i + 1) * ROW_H} y2={(i + 1) * ROW_H} />
              <text className="axis-label" x={PAD.left - 6} y={i * ROW_H + ROW_H / 2 + 3} textAnchor="end">{STAGE_LABEL[r]}</text>
            </g>
          ))}
          {probablyAwake.map((a) => (
            <g key={a.start}>
              <rect className="awake-overlay" x={x(a.start)} width={Math.max(x(a.end) - x(a.start), 2)} y={0} height={hrTop + HR_H} />
              <rect fill="url(#awake-hatch)" x={x(a.start)} width={Math.max(x(a.end) - x(a.start), 2)} y={hrTop} height={HR_H} />
            </g>
          ))}
          {blocks.map((s) => (
            <rect
              key={s.ts}
              className={`stage-${s.stage}`}
              x={x(s.ts)}
              width={Math.max(x(s.ts + s.secs) - x(s.ts), 4)}
              y={rowOf(s.stage) * ROW_H + 4}
              height={ROW_H - 8}
              rx={2}
            />
          ))}
          {yt.map((t) => (
            <g key={t}>
              <line className="gridline" x1={PAD.left} x2={width - PAD.right} y1={y(t)} y2={y(t)} />
              <text className="axis-label" x={PAD.left - 6} y={y(t) + 3} textAnchor="end">{t}</text>
            </g>
          ))}
          {clipped && <text className="axis-label" x={PAD.left - 6} y={y(cap) + 3} textAnchor="end">{cap}+</text>}
          {restingHr != null && <line className="baseline" x1={PAD.left} x2={width - PAD.right} y1={y(restingHr)} y2={y(restingHr)} />}
          {hr.length > 1 && <polyline className="line" points={hr.map((h) => `${x(h.ts).toFixed(1)},${y(h.bpm).toFixed(1)}`).join(' ')} />}
          {hours.map((t) => (
            <text key={t} className="axis-label" x={x(t)} y={height - 4} textAnchor="middle">{clock(t, utcOffset)}</text>
          ))}
          {tAt != null && scrubX != null && (
            <g>
              <line className="crosshair" x1={scrubX} x2={scrubX} y1={0} y2={hrTop + HR_H} />
              {hrAt && <circle className="dot" r={4.5} cx={x(hrAt.ts)} cy={y(hrAt.bpm)} />}
            </g>
          )}
        </svg>
      )}

      <div className="legend">
        <span><i className="key-line" />Heart rate</span>
        <span><i className="key-base" />Resting HR</span>
        {stages.length > 0 && <span><i className="key-swatch awake-swatch" />Probably awake (HR 25+ over resting)</span>}
        {clipped && <span>{cap}+ · higher readings drawn at the top</span>}
      </div>
    </div>
  )
}
