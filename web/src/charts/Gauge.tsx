// Hero score: a liquid-filled orb, the fill level is value/max, with a big number on top.
// The liquid is tinted from `color` (the recovery zone or lime): lighter at the surface, deeper at the bottom.
// The number is drawn twice: light ink above the waterline and dark ink below it (clipped by the liquid),
// so it stays readable at any fill level.
// With no value yet but a `progress` ([done, total], e.g. calibration nights), the orb stays empty and a
// lime arc on the rim plus "done/total" in the middle show how far along it is.
import { useId } from 'react'

type Props = { value: number | null; max?: number; color: string; caption?: string; progress?: [number, number] }

const RIM_C = 2 * Math.PI * 54

// Bubbles inside the liquid: x, depth as a fraction of the liquid column, radius.
const BUBBLES = [[38, 0.35, 2.2], [52, 0.7, 1.4], [71, 0.25, 1.2], [84, 0.55, 2.6], [63, 0.85, 1.8], [30, 0.75, 1.1]] as const

export function Gauge({ value, max = 100, color, caption, progress }: Props) {
  const id = useId().replace(/:/g, '')
  const frac = value == null ? 0 : Math.max(0, Math.min(1, value / max))
  // Surface height inside the 120×120 box; the orb spans y 6..114.
  const level = 8 + 104 * (1 - frac)
  const crest = `M-10 ${level} Q5 ${level - 5} 20 ${level} T50 ${level} T80 ${level} T110 ${level} T140 ${level}`

  // Digits and caption are separate: when the waterline crosses the digits they sit on a small dark plate
  // in one ink; the caption below always uses the two-tone (light above the liquid, dark in it).
  const numY = caption ? 66 : 74
  const crossesDigits = level > numY - 40 && level < numY + 4
  const num = <text className="orb-num" x={60} y={numY} textAnchor="middle">{value}</text>
  const cap = caption && <text className="orb-cap" x={60} y={84} textAnchor="middle">{caption}</text>

  return (
    <div className={value == null ? 'gauge empty' : 'gauge'}>
      <svg viewBox="0 0 120 120" aria-hidden>
        <defs>
          <linearGradient id={`f${id}`} x1="0" y1="0" x2="0" y2="1">
            <stop offset="0" style={{ stopColor: `color-mix(in srgb, ${color} 55%, #fff)` }} />
            <stop offset="1" style={{ stopColor: `color-mix(in srgb, ${color} 70%, #000)` }} />
          </linearGradient>
          <clipPath id={`c${id}`}><circle cx={60} cy={60} r={54} /></clipPath>
          <clipPath id={`w${id}`}><path d={`${crest} V130 H-10Z`} /></clipPath>
        </defs>
        <g clipPath={`url(#c${id})`}>
          <circle className="orb-bg" cx={60} cy={60} r={54} />
          {value != null && (
            <>
              <path className="orb-fill" d={`${crest} V130 H-10Z`} fill={`url(#f${id})`} />
              {frac > 0.2 && BUBBLES.map(([x, depth, r], i) => <circle key={i} className="orb-bubble" cx={x} cy={level + (112 - level) * depth} r={r} />)}
              <path className="orb-crest" d={crest} fill="none" />
            </>
          )}
          <ellipse className="orb-gloss" cx={44} cy={30} rx={24} ry={11} transform="rotate(-20 44 30)" />
        </g>
        <circle className="orb-rim" cx={60} cy={60} r={54} fill="none" />
        {value == null && progress && <circle className="orb-track" cx={60} cy={60} r={54} fill="none" />}
        {value == null && progress && (
          <circle className="orb-progress" cx={60} cy={60} r={54} fill="none" transform="rotate(-90 60 60)"
            strokeDasharray={`${(RIM_C * progress[0]) / progress[1]} ${RIM_C}`} />
        )}
        {value != null && (
          <>
            {crossesDigits && <rect className="orb-plate" x={34} y={numY - 40} width={52} height={44} rx={20} />}
            <g className="orb-ink light">{num}{cap}</g>
            <g className="orb-ink dark" clipPath={`url(#w${id})`}>{!crossesDigits && num}{cap}</g>
          </>
        )}
      </svg>
      {value != null ? (
        <span className="sr-only">{value} {caption}</span>
      ) : (
        <div className="value">
          {progress ? (
            <>
              <strong>{progress[0]}<span>/{progress[1]}</span></strong>
              <small>nights</small>
            </>
          ) : (
            <strong>–</strong>
          )}
        </div>
      )}
    </div>
  )
}
