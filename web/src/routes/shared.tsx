// Pieces shared by several screens.
import { useState } from 'react'
import { useProfile, useSaveProfile } from '../api/client'
import type { Profile } from '../api/types/Profile'
import type { Part } from '../api/types/Part'
import type { Zone } from '../api/types/Zone'

/** Nights before Recovery has a baseline; mirrors CALIBRATION_NIGHTS in crates/server/src/insights.rs. */
export const CALIBRATION_NIGHTS = 7

export const ZONE_COLOR: Record<Zone, string> = { green: 'var(--good)', yellow: 'var(--warn)', red: 'var(--bad)' }
export const ZONE_LABEL: Record<Zone, string> = { green: 'Recovered', yellow: 'Moderate', red: 'Low' }

export function Loading({ error }: { error?: Error | null }) {
  return error ? <div className="error">Couldn't load: {error.message}</div> : <div className="empty">Loading…</div>
}

/**
 * How resting HR compares with its baseline, in words (so lime "good" never relies on colour alone).
 * `short` drops "baseline" for narrow KPI columns where the label already says what it is.
 */
export function baselineCaption(rhr: number | null | undefined, baseline: number | null | undefined, short = false) {
  if (rhr == null || baseline == null) return short ? 'baseline soon' : 'baseline after a few nights'
  const d = Math.round(rhr - baseline)
  const tail = short ? ' usual' : ' baseline'
  return d < 0 ? `▼ ${-d} below${tail}` : d > 0 ? `▲ ${d} above${tail}` : 'at baseline'
}

/** Recovery has no score until it has a baseline: show how many nights are in and how many to go. */
export function Calibrating({ done }: { done: number }) {
  const left = Math.max(0, CALIBRATION_NIGHTS - done)
  return (
    <div className="calibrating">
      <div className="part">
        <b>Calibrating your baseline</b>
        <span className="num">{done}<span className="muted"> / {CALIBRATION_NIGHTS} nights</span></span>
        <div className="bar"><i style={{ width: `${(done / CALIBRATION_NIGHTS) * 100}%` }} /></div>
        <small>Recovery compares each night's resting heart rate with your own baseline. The first score appears after {left} more {left === 1 ? 'night' : 'nights'} of wear.</small>
      </div>
    </div>
  )
}

/**
 * One word for the night, so the Sleep orb's lime fill never reads as "good" on its own.
 * A short night (under 70 % of the duration points) is named as such whatever the total.
 */
export function nightWord(sleep: { total: number; duration: Part }): string {
  if (sleep.total < 70 && sleep.duration.points < sleep.duration.max * 0.7) return 'Short night'
  return sleep.total >= 85 ? 'Great night' : sleep.total >= 70 ? 'Good night' : sleep.total >= 55 ? 'Fair night' : 'Rough night'
}

/** A score part as shown: `provisional` parts are still settling and carry a "settling" tag next to their points. */
type ShownPart = Part & { provisional?: boolean }

/** Sleep-score parts; while the baseline week is still filling, regularity is provisional. */
export function sleepParts(sleep: { duration: Part; composition: Part; regularity: Part }, calibrating: boolean): [string, ShownPart][] {
  const regularity: ShownPart = calibrating
    ? { ...sleep.regularity, provisional: true, detail: `Provisional: ${sleep.regularity.detail.charAt(0).toLowerCase()}${sleep.regularity.detail.slice(1)}. Counts in the score, but settles once there's a week of nights.` }
    : sleep.regularity
  // Imported nights have no stages: their Deep + REM part is out of 0 and left out.
  const parts: [string, ShownPart][] = [['Duration', sleep.duration], ['Deep + REM', sleep.composition], ['Regularity', regularity]]
  return parts.filter(([, p]) => p.max > 0)
}

/**
 * Whole-number points that add up to `total` (largest-remainder rounding), so the breakdown never
 * disagrees with the score above it by a rounding point.
 */
function roundTo(parts: ShownPart[], total: number): number[] {
  const floors = parts.map((p) => Math.floor(p.points))
  let left = total - floors.reduce((a, b) => a + b, 0)
  const order = parts.map((p, i) => [p.points - floors[i], i] as const).sort((a, b) => b[0] - a[0])
  for (const [, i] of order) if (left-- > 0) floors[i]++
  return floors
}

/** One component of a score with its bar and explanation; `total` makes the shown points sum to it. */
export function Breakdown({ parts, total }: { parts: [string, ShownPart][]; total?: number }) {
  const shown = total == null ? parts.map(([, p]) => Math.round(p.points)) : roundTo(parts.map(([, p]) => p), total)
  return (
    <div className="breakdown">
      {parts.map(([label, p], i) => (
        <div className={p.provisional ? 'part provisional' : 'part'} key={label}>
          <b>{label}</b>
          <span className="num">{shown[i]}<span className="muted"> / {p.max}</span>{p.provisional && <span className="early">settling</span>}</span>
          <div className="bar"><i style={{ width: `${(p.points / p.max) * 100}%` }} /></div>
          <small>{p.detail}</small>
        </div>
      ))}
    </div>
  )
}

/** Profile fields, used by onboarding and Settings. */
export function ProfileForm({ submitLabel, onDone, skippable }: { submitLabel: string; onDone?: () => void; skippable?: boolean }) {
  const profile = useProfile()
  const save = useSaveProfile()
  const [draft, setDraft] = useState<Profile | null>(null)
  const [saved, setSaved] = useState(false)
  if (!profile.data) return <Loading error={profile.error} />
  const p = draft ?? profile.data
  const set = (patch: Partial<Profile>) => { setDraft({ ...p, ...patch }); setSaved(false) }
  const num = (v: string) => (v === '' ? null : Number(v))
  const submit = (values: Profile) => save.mutate({ ...values, onboarded: true }, { onSuccess: () => { setDraft(null); setSaved(true); onDone?.() } })
  return (
    <form onSubmit={(e) => { e.preventDefault(); submit(p) }}>
      <div className="rows">
        <label className="row"><span>Age</span><input type="number" inputMode="numeric" min={10} max={100} value={p.age ?? ''} onChange={(e) => set({ age: num(e.target.value) })} /></label>
        <label className="row">
          <span>Sex</span>
          <select value={p.sex ?? ''} onChange={(e) => set({ sex: e.target.value === '' ? null : (e.target.value as Profile['sex']) })}>
            <option value="">–</option>
            <option value="male">Male</option>
            <option value="female">Female</option>
          </select>
        </label>
        <label className="row"><span>Waist (cm, optional)</span><input type="number" inputMode="numeric" placeholder="optional" value={p.waist_cm ?? ''} onChange={(e) => set({ waist_cm: num(e.target.value) })} /></label>
        <label className="row">
          <span>Activity (optional)</span>
          <select value={p.activity ?? ''} onChange={(e) => set({ activity: e.target.value || null })}>
            <option value="">–</option>
            <option value="low">Low</option>
            <option value="moderate">Moderate</option>
            <option value="high">High</option>
          </select>
        </label>
        <label className="row"><span>Sleep target (h)</span><input type="number" inputMode="decimal" step={0.25} min={4} max={12} value={p.sleep_target_h} onChange={(e) => set({ sleep_target_h: Number(e.target.value) })} /></label>
      </div>
      {save.error && <div className="error">{save.error.message}</div>}
      <div className="btn-row">
        {(draft || skippable) && <button className="btn" type="submit" disabled={save.isPending}>{submitLabel}</button>}
        {skippable && <button className="btn secondary" type="button" onClick={() => submit(profile.data!)}>Skip for now</button>}
        {saved && !draft ? <span className="saved" role="status">✓ Saved</span> : !draft && !skippable && <span className="hint">Edit a field to save changes</span>}
      </div>
    </form>
  )
}
