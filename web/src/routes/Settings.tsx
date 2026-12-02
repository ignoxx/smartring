// Settings: profile, ring status, sync history, and the browser Sync for trips.
import { useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { api, useStatus } from '../api/client'
import { browserSync, webBluetoothAvailable } from '../sync'
import { Loading, ProfileForm } from './shared'
import { ago } from '../format'

export function SettingsPage() {
  const status = useStatus()
  const qc = useQueryClient()
  const [log, setLog] = useState<string[]>([])
  const [busy, setBusy] = useState(false)
  const append = (l: string) => setLog((x) => [...x, l])

  const sync = async () => {
    setBusy(true)
    setLog([])
    try {
      const r = await browserSync(append)
      append(`done: sync #${r.syncId}, ${r.frames} frames stored`)
      await qc.invalidateQueries()
    } catch (e) {
      append(`failed: ${e instanceof Error ? e.message : String(e)}`)
    } finally {
      setBusy(false)
    }
  }
  const s = status.data
  const [allSyncs, setAllSyncs] = useState(false)

  return (
    <>
      <header className="horizon"><div className="page-title"><h1>Settings</h1></div></header>
      <div className="grid2">
        <div className="stack">
          <div className="panel">
            <div className="panel-head"><h2>Profile</h2><span>feeds fitness age &amp; sleep score</span></div>
            <ProfileForm submitLabel="Save" />
          </div>
          <div className="panel">
            <div className="panel-head">{webBluetoothAvailable() ? <><h2>Sync from this device</h2><span>for trips</span></> : <><h2>Sync</h2><span>the Pi at home does it</span></>}</div>
            {webBluetoothAvailable() && (
              <p className="small muted" style={{ margin: 0 }}>
                Reads the ring over Bluetooth from this browser and uploads the raw data. The ring talks to one device at a time, so close the SmartHealth app first.
              </p>
            )}
            <div className="btn-row">
              {webBluetoothAvailable() && <button className="btn" onClick={sync} disabled={busy}>{busy ? 'Syncing…' : 'Sync now'}</button>}
              <button className={webBluetoothAvailable() ? 'btn secondary' : 'btn'} onClick={() => api.syncPi().then(() => append('asked the Pi to sync on its next sighting of the ring'))} disabled={busy}>Ask Pi to sync</button>
            </div>
            {!webBluetoothAvailable() && <p className="small muted">To sync straight from the phone on a trip, open this page in Bluefy.</p>}
            {log.length > 0 && <div className="log">{log.map((l, i) => <div key={i}>{l}</div>)}</div>}
          </div>
        </div>
        <div className="stack">
          <div className="panel">
            <div className="panel-head"><h2>Ring</h2><span>{s?.firmware ? `firmware ${s.firmware}` : ''}</span></div>
            {!s ? <Loading error={status.error} /> : (
              <div className="rows">
                <div className="row"><span>Battery</span><span>{s.battery_pct != null ? `${s.battery_pct} %` : '–'}{s.battery_at ? <span className="muted small"> · {ago(s.battery_at)}</span> : null}</span></div>
                <div className="row"><span>Last sync</span><span>{s.last_sync ? `${ago(s.last_sync.started_at)} · ${s.last_sync.source}` : 'never'}</span></div>
                <div className="row"><span>Pi last saw the ring</span><span>{s.ring_seen_at ? ago(s.ring_seen_at) : s.ble_enabled ? 'not since restart' : 'Pi Bluetooth off'}</span></div>
                <div className="row"><span>Decoder</span><span>v{s.decoder_version}</span></div>
              </div>
            )}
          </div>
          <div className="panel">
            <div className="panel-head"><h2>Recent syncs</h2><span>raw frames are kept forever</span></div>
            {s?.recent_syncs.length ? (
              <div className="rows">
                {(allSyncs ? s.recent_syncs : s.recent_syncs.slice(0, 5)).map((x) => (
                  <div className={x.ok ? 'row' : 'row failed'} key={x.id}>
                    <span>{ago(x.started_at)} · {x.source}</span>
                    <span className={x.ok ? '' : 'zone-red'}>{x.ok ? `${x.frames} frames` : '✕ failed'}</span>
                    {!x.ok && <small className="row-note">{x.error ? `${x.error}. ` : ''}Nothing was lost: the Pi retries the next time it sees the ring.</small>}
                  </div>
                ))}
                {!allSyncs && s.recent_syncs.length > 5 && <button className="more" onClick={() => setAllSyncs(true)}>Show all {s.recent_syncs.length}</button>}
              </div>
            ) : (
              <div className="empty">No syncs yet.</div>
            )}
          </div>
        </div>
      </div>
    </>
  )
}
