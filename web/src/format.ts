// Display helpers. Times are shown in the zone the record was taken in: `ts + utcOffset` read as UTC.
// English, 24-hour, metric (NOTES.md → v1 spec).

const pad = (n: number) => String(n).padStart(2, '0')

export function clock(ts: number, utcOffset: number): string {
  const d = new Date((ts + utcOffset) * 1000)
  return `${pad(d.getUTCHours())}:${pad(d.getUTCMinutes())}`
}

export function duration(secs: number): string {
  const m = Math.round(secs / 60)
  return m >= 60 ? `${Math.floor(m / 60)}h ${pad(m % 60)}m` : `${m}m`
}

const days = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat']
const months = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec']

/** `2026-10-30` → `Fri 30 Oct` */
export function dayLabel(date: string): string {
  const d = new Date(`${date}T12:00:00Z`)
  return `${days[d.getUTCDay()]} ${d.getUTCDate()} ${months[d.getUTCMonth()]}`
}

/** `2026-10-30` → `30 Oct` */
export function shortDate(date: string): string {
  const d = new Date(`${date}T12:00:00Z`)
  return `${d.getUTCDate()} ${months[d.getUTCMonth()]}`
}

export function ago(ts: number): string {
  const s = Date.now() / 1000 - ts
  if (s < 90) return 'just now'
  if (s < 3600) return `${Math.round(s / 60)} min ago`
  if (s < 48 * 3600) return `${Math.round(s / 3600)} h ago`
  return `${Math.round(s / 86400)} days ago`
}

export const round = (v: number | null | undefined, digits = 0) => (v == null ? '–' : v.toFixed(digits))
