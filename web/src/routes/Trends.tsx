// Trends over 30/90 days or a year. One measure per chart (no dual axes); ring estimates labelled as such.
import { useState } from 'react'
import { useStatus, useToday, useTrends } from '../api/client'
import { LineChart, SPARSE_DAYS } from '../charts/LineChart'
import { Bars } from '../charts/Bars'
import { Calibrating, Loading } from './shared'
import { shortDate } from '../format'
import type { TrendDay } from '../api/types/TrendDay'

/** Days → weeks (dated by their first day, means of the days with data), so a year of gappy
 * days reads as a trend. */
function weekly(days: TrendDay[]): TrendDay[] {
  const weeks: TrendDay[][] = []
  for (const day of days) {
    if (!weeks.length || new Date(day.date).getUTCDay() === 1) weeks.push([])
    weeks[weeks.length - 1].push(day)
  }
  return weeks.map((xs) => {
    const mean = (k: keyof TrendDay) => {
      const v = xs.map((x) => x[k]).filter((x): x is number => typeof x === 'number')
      return v.length ? v.reduce((a, b) => a + b, 0) / v.length : null
    }
    const rounded = (k: keyof TrendDay) => {
      const v = mean(k)
      return v == null ? null : Math.round(v)
    }
    return {
      date: xs[0].date,
      imported: xs.some((x) => x.imported),
      resting_hr: mean('resting_hr'), baseline: mean('baseline'), sleep_score: rounded('sleep_score'), recovery: rounded('recovery'),
      asleep_s: mean('asleep_s'), deep_rem_s: mean('deep_rem_s'), steps: rounded('steps'), spo2_est: mean('spo2_est'), sbp_est: mean('sbp_est'), dbp_est: mean('dbp_est'),
    }
  })
}

export function TrendsPage() {
  const [days, setDays] = useState(30)
  const trends = useTrends(days)
  const today = useToday()
  const daily = trends.data
  // A year is shown as weekly averages; the table view stays daily.
  const d = daily && days > 90 ? weekly(daily) : daily
  const status = useStatus()
  const calibrating = today.data?.night?.recovery.calibrating
  // Same rule as Today: a step count older than 3 h is not "today" yet.
  const stepsCurrent = Date.now() / 1000 - (status.data?.last_sync?.started_at ?? 0) <= 3 * 3600
  const nights = d?.filter((x) => x.sleep_score != null || x.resting_hr != null).length ?? 0
  return (
    <>
      <header className="horizon">
        <div className="page-title">
          <h1>Trends</h1>
          <div className="segmented">
            {[30, 90, 365].map((n) => <button key={n} aria-pressed={days === n} onClick={() => setDays(n)}>{n === 365 ? '1 year' : `${n} days`}</button>)}
          </div>
          <span className="sky-hint">Tap any chart to read a {days > 90 ? 'week' : 'day'}</span>
        </div>
      </header>
      {!d ? <Loading error={trends.error} /> : (
        <div className="grid2">
          {(days > 90 || daily!.some((x) => x.imported)) && (
            <p className="page-note" style={{ gridColumn: '1 / -1' }}>
              {days > 90 && 'Weekly averages. '}
              {daily!.some((x) => x.imported) && `Nights up to ${shortDate(daily!.filter((x) => x.imported).at(-1)!.date)} are imported from SmartHealth: hourly heart rate and no stages, so their sleep scores leave out Deep + REM.`}
            </p>
          )}
          {nights < SPARSE_DAYS && (
            <p className="page-note" style={{ gridColumn: '1 / -1' }}>Collecting data · {nights} of {days} days so far. Charts start at your first night until there's a week of data.</p>
          )}
          <div className="stack">
            <Panel title="Recovery" note="% · from 7 nights">
              {calibrating != null && d.every((x) => x.recovery == null) ? (
                <Calibrating done={calibrating} />
              ) : (
                <LineChart points={d.map((x) => ({ date: x.date, value: x.recovery }))} unit="%" domain={[0, 100]} area />
              )}
            </Panel>
            <Panel title="Sleep score" note="/ 100">
              <LineChart points={d.map((x) => ({ date: x.date, value: x.sleep_score }))} unit="/ 100" domain={[0, 100]} area />
              {calibrating != null && <p className="small muted" style={{ margin: '8px 0 0' }}>Includes early regularity, which settles after 7 nights.</p>}
            </Panel>
            <Panel title="Resting heart rate" note="bpm">
              <LineChart points={d.map((x) => ({ date: x.date, value: x.resting_hr, baseline: x.baseline }))} unit="bpm" minSpan={10} baselineLabel="30-day baseline" />
              <div className="legend"><span><i className="key-line" />Resting HR</span>{d.filter((x) => x.baseline != null).length > 1 && <span><i className="key-base" />30-day baseline</span>}</div>
            </Panel>
          </div>
          <div className="stack">
            <Panel title="Logged sleep" note="hours, before the awake correction">
              <LineChart points={d.map((x) => ({ date: x.date, value: x.asleep_s == null ? null : x.asleep_s / 3600 }))} unit="h" digits={1} domain={[0, null]} area />
            </Panel>
            <Panel title="Steps" note="per day">
              <Bars points={d.map((x) => ({ date: x.date, value: x.steps }))} unit="steps" lastIsCurrent={stepsCurrent} />
            </Panel>
            <details className="panel estimates">
              <summary>Ring estimates: blood pressure &amp; SpO₂</summary>
            <Panel title="Blood pressure (estimate)" note="systolic, mmHg">
                <LineChart points={d.map((x) => ({ date: x.date, value: x.sbp_est }))} unit="mmHg" minSpan={20} />
                <p className="small muted" style={{ margin: '8px 0 0' }}>The ring derives BP and SpO₂ from heart rate; they are not measurements.</p>
              </Panel>
              <Panel title="SpO₂ (estimate)" note="%">
                <LineChart points={d.map((x) => ({ date: x.date, value: x.spo2_est }))} unit="%" digits={1} minSpan={4} />
              </Panel>
            </details>
          </div>
          <div className="panel" style={{ gridColumn: '1 / -1' }}>
            <details>
              <summary>Table view</summary>
              <table className="data">
                <thead><tr><th>Date</th><th>Recovery</th><th>Sleep</th><th>Resting HR</th><th>Logged</th><th>Steps</th></tr></thead>
                <tbody>
                  {[...daily!].reverse().filter((x) => x.sleep_score != null || x.steps != null).map((x) => (
                    <tr key={x.date}>
                      <td>{shortDate(x.date)}</td>
                      <td>{x.recovery ?? '–'}</td>
                      <td>{x.sleep_score ?? '–'}</td>
                      <td>{x.resting_hr?.toFixed(0) ?? '–'}</td>
                      <td>{x.asleep_s != null ? (x.asleep_s / 3600).toFixed(1) + ' h' : '–'}</td>
                      <td>{x.steps?.toLocaleString('en') ?? '–'}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </details>
          </div>
        </div>
      )}
    </>
  )
}

function Panel({ title, note, children }: { title: string; note: string; children: React.ReactNode }) {
  return (
    <div className="panel">
      <div className="panel-head"><h2>{title}</h2><span>{note}</span></div>
      {children}
    </div>
  )
}
