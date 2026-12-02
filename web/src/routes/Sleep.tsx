// Sleep: night picker, stages with heart rate below, score breakdown, naps.
import { useNavigate, useSearch } from '@tanstack/react-router'
import { useNight, useNights } from '../api/client'
import { Hypnogram } from '../charts/Hypnogram'
import { baselineCaption, Breakdown, sleepParts, Loading } from './shared'
import { clock, dayLabel, duration, round } from '../format'

export function SleepPage() {
  const nights = useNights()
  const search = useSearch({ from: '/sleep' })
  const navigate = useNavigate({ from: '/sleep' })
  const list = nights.data ?? []
  const date = search.date ?? list[0]?.date
  const detail = useNight(date)
  const i = list.findIndex((n) => n.date === date)
  const go = (j: number) => navigate({ search: { date: list[j].date } })

  if (!nights.data) return <Loading error={nights.error} />
  return (
    <>
      <header className="horizon">
        <div className="page-title">
          <h1>Sleep</h1>
          <div className="pager">
            <button aria-label="Earlier night" disabled={i < 0 || i >= list.length - 1} onClick={() => go(i + 1)}><svg viewBox="0 0 24 24" aria-hidden><path d="M15 6l-6 6 6 6" /></svg></button>
            <span>{date ? dayLabel(date) : '–'}</span>
            <button aria-label="Later night" disabled={i <= 0} onClick={() => go(i - 1)}><svg viewBox="0 0 24 24" aria-hidden><path d="M9 6l6 6-6 6" /></svg></button>
          </div>
        </div>
      </header>
      {!list.length && <div className="panel empty">No nights recorded yet.</div>}
      {date && !detail.data && <Loading error={detail.error} />}
      {detail.data && (() => {
        const { night: n, stages, hr, naps } = detail.data
        return (
          <div className="stack">
            <div className="kpis">
              <div className="kpi"><span>Sleep score</span><strong className={n.sleep.total >= 80 ? 'good' : undefined}>{n.sleep.total}</strong><small>{n.recovery.score == null ? 'of 100 · still settling' : 'of 100'}</small></div>
              <div className="kpi"><span>Logged</span><strong>{duration(n.asleep_s)}</strong><small>{clock(n.start, n.utc_offset)}–{clock(n.end, n.utc_offset)}</small></div>
              <div className="kpi"><span>Resting HR</span><strong className={n.resting_hr != null && n.recovery.baseline != null && n.resting_hr <= n.recovery.baseline ? 'good' : undefined}>{round(n.resting_hr)}<small>bpm</small></strong><small className={n.resting_hr != null && n.recovery.baseline != null && Math.round(n.resting_hr - n.recovery.baseline) > 0 ? 'warn' : undefined}>{baselineCaption(n.resting_hr, n.recovery.baseline)}</small></div>
              <div className="kpi"><span>Scored sleep</span><strong>{duration(n.asleep_s - n.probably_awake_s)}</strong><small>{n.imported ? 'no awake correction (hourly HR)' : `minus ${duration(n.probably_awake_s)} probably awake`}</small></div>
            </div>
            {n.imported && <p className="page-note">Imported from SmartHealth: bed and wake times with hourly heart rate, no stages. The score is duration and regularity, scaled to 100.</p>}
            <div className="panel">
              <div className="panel-head"><h2>{n.imported ? 'Heart rate' : <>Stages &amp; heart rate</>}</h2></div>
              <Hypnogram start={n.start} end={n.end} utcOffset={n.utc_offset} stages={stages} hr={hr} restingHr={n.resting_hr} probablyAwake={n.probably_awake} />
              {!n.imported && <div className="stages">
                {(['deep', 'rem', 'light', 'awake'] as const).map((s) => {
                  const secs = s === 'deep' ? n.deep_s : s === 'rem' ? n.rem_s : s === 'light' ? n.light_s : n.awake_s
                  return (
                    <div className="tile" key={s}>
                      <span><i className={`key-swatch stage-${s}`} />{s === 'rem' ? 'REM' : s[0].toUpperCase() + s.slice(1)}</span>
                      <strong>{duration(secs)}</strong>
                      <span>{pct(secs, n.asleep_s + n.awake_s)}</span>
                    </div>
                  )
                })}
              </div>}
            </div>
            <div className="grid2">
              <div className="panel">
                <div className="panel-head"><h2>Sleep score</h2><span>{n.sleep.total} / 100</span></div>
                <Breakdown parts={sleepParts(n.sleep, n.recovery.score == null)} total={n.sleep.total} />
              </div>
              <div className="panel">
                <div className="panel-head"><h2>Naps</h2><span>shown, not scored</span></div>
                {naps.length ? (
                  <div className="rows">
                    {naps.map((nap) => (
                      <div className="row" key={nap.start}><span>{clock(nap.start, n.utc_offset)}–{clock(nap.end, n.utc_offset)}</span><span>{duration(nap.asleep_s)}</span></div>
                    ))}
                  </div>
                ) : (
                  <div className="empty">No naps on this day.</div>
                )}
              </div>
            </div>
          </div>
        )
      })()}
    </>
  )
}

/** Share of the night, with "<1 %" instead of a misleading "0 %" for short stretches. */
function pct(secs: number, total: number) {
  if (!total) return ''
  const p = (secs / total) * 100
  return secs > 0 && p < 1 ? '<1 %' : `${Math.round(p)} %`
}
