// Today: the two hero scores, last night, resting HR vs baseline, steps, fitness age.
// Ring battery lives in Settings; Today only warns (banner) when it runs low.
import { useEffect, useRef, useState } from 'react'
import { Link } from '@tanstack/react-router'
import { useToday, useTrends } from '../api/client'
import { Gauge } from '../charts/Gauge'
import { LineChart, SPARSE_DAYS } from '../charts/LineChart'
import { baselineCaption, Breakdown, sleepParts, CALIBRATION_NIGHTS, Loading, nightWord, ProfileForm, ZONE_COLOR, ZONE_LABEL } from './shared'
import { clock, dayLabel, duration, round } from '../format'

export function TodayPage() {
  const today = useToday()
  const trends = useTrends(30)
  const [open, setOpen] = useState<'recovery' | 'sleep' | null>(null)
  const breakdown = useRef<HTMLDivElement>(null)
  // Opening a score's breakdown brings it into view (it renders below the sky, often under the fold).
  useEffect(() => {
    if (open) breakdown.current?.scrollIntoView({ block: 'nearest' })
  }, [open])
  if (!today.data) return <Loading error={today.error} />
  const t = today.data
  if (!t.profile.onboarded) return <Onboarding />
  const n = t.night
  const rec = n?.recovery
  const rhrCaption = baselineCaption(n?.resting_hr, rec?.baseline, true)
  const rhrUp = n?.resting_hr != null && rec?.baseline != null && Math.round(n.resting_hr - rec.baseline) > 0
  const early = rec?.score == null
  const rhrDays = trends.data?.filter((d) => d.resting_hr != null).length ?? 0
  // Steps reset at local midnight; before the first sync of the day the stored count is yesterday's.
  const midnight = new Date().setHours(0, 0, 0, 0) / 1000
  const lastSync = t.status.last_sync?.started_at ?? 0
  const syncedToday = lastSync >= midnight
  const syncedAt = new Date(lastSync * 1000).toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' })
  const stepsStale = Date.now() / 1000 - lastSync > 3 * 3600
  const stepsCurrent = syncedToday && !stepsStale
  const nightsLeft = Math.max(0, CALIBRATION_NIGHTS - (rec?.calibrating ?? 0))

  return (
    <>
      <header className="horizon hero">
        <div className="page-title">
          <h1>Today</h1>
          <span>{n ? `Night of ${dayLabel(n.date)}` : 'No nights yet'}</span>
        </div>
        <div className="scores">
          <button className="score" onClick={() => setOpen(open === 'recovery' ? null : 'recovery')} aria-expanded={open === 'recovery'} aria-controls={open === 'recovery' ? 'breakdown' : undefined}>
            <Gauge value={rec?.score ?? null} color={rec?.zone ? ZONE_COLOR[rec.zone] : 'var(--faint)'} caption="%"
              progress={rec && rec.score == null ? [rec.calibrating ?? 0, CALIBRATION_NIGHTS] : undefined} />
            <span>Recovery</span>
            {rec?.zone ? (
              <span className={`tag zone-${rec.zone}`}><i />{ZONE_LABEL[rec.zone]}</span>
            ) : (
              <small>{rec ? `${nightsLeft} more nights to go` : 'Needs a night of data'}</small>
            )}
          </button>
          <button className="score" onClick={() => setOpen(open === 'sleep' ? null : 'sleep')} aria-expanded={open === 'sleep'} aria-controls={open === 'sleep' ? 'breakdown' : undefined}>
            <Gauge value={n?.sleep.total ?? null} color="var(--lime)" caption="/ 100" />
            <span>Sleep</span>
            <small>{n ? `${nightWord(n.sleep)} · ${duration(n.asleep_s - n.probably_awake_s)}` : 'Needs a night of data'}</small>
            {n && early && <small className="settling-note">score still settling</small>}
          </button>
        </div>
      </header>
      <div className="stack">
        {t.warnings.map((w) => <div className="banner" key={w}>{w}</div>)}

        {open && n && (
          <div className="panel" ref={breakdown} id="breakdown">
            <div className="panel-head">
              <h2>{open === 'sleep' ? 'Sleep score' : 'Recovery score'}</h2>
              <button className="close" onClick={() => setOpen(null)} aria-label="Close breakdown">×</button>
            </div>
            {open === 'sleep' ? (
              <Breakdown parts={sleepParts(n.sleep, n.recovery.score == null)} total={n.sleep.total} />
            ) : (
              <Breakdown parts={[['Resting heart rate', n.recovery.rhr], ['Sleep', n.recovery.sleep]]} />
            )}
          </div>
        )}

        <div className="kpis three">
          <div className="kpi">
            <span>Resting HR</span>
            {/* Lime marks good news: resting HR at or below the baseline. */}
            <strong className={n?.resting_hr != null && rec?.baseline != null && n.resting_hr <= rec.baseline ? 'good' : undefined}>{round(n?.resting_hr)}<small>bpm</small></strong>
            {/* Above the usual resting HR is the early recovery warning, so it reads in amber, not muted. */}
            <small className={rhrUp ? 'warn' : undefined}>{rhrCaption}</small>
          </div>
          <div className="kpi">
            <span>Steps today</span>
            {/* A count from a sync hours ago would read as today's total, so it waits for a fresh sync. */}
            <strong className={stepsCurrent && t.steps_today ? undefined : 'dim'}>{stepsCurrent ? t.steps_today?.toLocaleString('en') ?? '–' : '–'}</strong>
            <small>{!syncedToday ? 'waiting for today’s sync' : stepsStale ? `last sync ${syncedAt}` : !t.steps_today ? 'none yet today' : t.steps_week_avg != null ? `7-day avg ${Math.round(t.steps_week_avg).toLocaleString('en')}` : 'as of last sync'}</small>
          </div>
          <div className="kpi">
            <span>Fitness age</span>
            {/* Fitness age waits for the same baseline as Recovery: a couple of nights is too few to show a number. */}
            <strong className={early ? 'dim' : undefined}>{t.fitness && !early ? <>{t.fitness.fitness_age.toFixed(0)}<small>yrs est.</small></> : '–'}</strong>
            <small>{!t.fitness ? <Link to="/settings">set age &amp; sex</Link> : early ? `${nightsLeft} nights to go` : `VO₂max ≈ ${t.fitness.vo2max.toFixed(0)}`}</small>
          </div>
        </div>

        <div className="grid2">
          <div className="panel">
            <div className="panel-head">
              <h2>Last night</h2>
              {n && <Link to="/sleep" search={{ date: n.date }} className="more">Details ›</Link>}
            </div>
            {n ? (
              <>
                <div className="pair">
                  <div className="tile"><span className="small muted">Asleep</span><div className="num">{duration(n.asleep_s - n.probably_awake_s)}</div><small className="muted">{n.probably_awake_s > 0 ? `${duration(n.asleep_s)} logged` : 'ring-logged'}</small></div>
                  <div className="tile"><span className="small muted">In bed</span><div className="num">{clock(n.start, n.utc_offset)}–{clock(n.end, n.utc_offset)}</div><small className="muted">{duration(n.end - n.start)} in bed</small></div>
                </div>
                <div className="stages">
                  {(['deep', 'rem', 'light', 'awake'] as const).map((s) => (
                    <div className="tile" key={s}>
                      <span><i className={`key-swatch stage-${s}`} />{s === 'rem' ? 'REM' : s[0].toUpperCase() + s.slice(1)}</span>
                      <strong>{duration(s === 'deep' ? n.deep_s : s === 'rem' ? n.rem_s : s === 'light' ? n.light_s : n.awake_s)}</strong>
                    </div>
                  ))}
                </div>
                {n.probably_awake_s > 0 && (
                  <p className="small muted pa-note">
                    {duration(n.probably_awake_s)} probably awake (heart rate 25+ above resting).
                  </p>
                )}
              </>
            ) : (
              <div className="empty">No sleep recorded yet. Wear the ring overnight and let it sync.</div>
            )}
          </div>
          <div className="panel">
            <div className="panel-head"><h2>Resting HR</h2><span>{rhrDays < SPARSE_DAYS ? `collecting · ${rhrDays} of 30 days` : '30 days'}</span></div>
            {trends.data ? (
              <>
                <LineChart points={trends.data.map((d) => ({ date: d.date, value: d.resting_hr, baseline: d.baseline }))} unit="bpm" minSpan={10} baselineLabel="30-day baseline" />
                <div className="legend"><span><i className="key-line" />Resting HR (lowest 30 min asleep)</span>{trends.data.filter((d) => d.baseline != null).length > 1 && <span><i className="key-base" />30-day baseline</span>}</div>
              </>
            ) : (
              <Loading error={trends.error} />
            )}
          </div>
        </div>
      </div>
    </>
  )
}

function Onboarding() {
  return (
    <div className="onboarding">
      <h1>Welcome.</h1>
      <p>Your age and sex turn resting heart rate into a fitness-age estimate. Everything else works without them, and you can change them any time in Settings.</p>
      <div className="panel">
        <ProfileForm submitLabel="Continue" skippable />
      </div>
    </div>
  )
}
