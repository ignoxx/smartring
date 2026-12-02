// Browser sync over Web Bluetooth (Chrome/Edge on the Mac, Bluefy on iPhone). Deliberately dumb:
// the server hands out the frames to write (GET /api/sync/plan), we record every frame both ways
// and upload them raw (POST /api/ingest). All decoding happens in Rust.
import { api } from './api/client'
import type { IngestFrame } from './api/types/IngestFrame'

const SERVICE = 'be940000-7333-be46-b7ae-689e71722bd5'
const WRITE = 'be940001-7333-be46-b7ae-689e71722bd5'
const EXTRA = 'be940003-7333-be46-b7ae-689e71722bd5'

// Minimal Web Bluetooth typings (not in TypeScript's DOM lib).
type Characteristic = EventTarget & {
  value?: DataView
  startNotifications(): Promise<Characteristic>
  writeValueWithResponse?(data: BufferSource): Promise<void>
  /** Older API (Bluefy): with-response when the characteristic supports it. */
  writeValue(data: BufferSource): Promise<void>
}
type Service = { getCharacteristic(uuid: string): Promise<Characteristic> }
type Server = { connected: boolean; getPrimaryService(uuid: string): Promise<Service>; disconnect(): void }
type Device = { name?: string; gatt?: { connect(): Promise<Server> } }
type Bluetooth = { requestDevice(o: { filters: { namePrefix: string }[]; optionalServices: string[] }): Promise<Device> }

export const webBluetoothAvailable = () => 'bluetooth' in navigator

const toHex = (b: Uint8Array) => Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('')
const fromHex = (h: string) => new Uint8Array(h.match(/../g)!.map((x) => parseInt(x, 16)))
const dataType = (f: Uint8Array) => (f[0] << 8) | f[1]
/** History header with nothing to send: `fc`/`fe` or a zero record count. */
const emptyHeader = (f: Uint8Array) => {
  const p = f.subarray(4, f.length - 2)
  return p.length < 2 || (p[0] === 0 && p[1] === 0) || (p.length === 1 && (p[0] === 0xfc || p[0] === 0xfe))
}

export async function browserSync(log: (line: string) => void): Promise<{ syncId: number; frames: number }> {
  const bluetooth = (navigator as Navigator & { bluetooth?: Bluetooth }).bluetooth
  if (!bluetooth) throw new Error('This browser has no Web Bluetooth. Use Chrome/Edge on the Mac or Bluefy on iPhone.')
  const tz = Intl.DateTimeFormat().resolvedOptions().timeZone
  const plan = await api.plan(tz)
  const device = await bluetooth.requestDevice({ filters: [{ namePrefix: 'Smart Ring' }], optionalServices: [SERVICE] })
  log(`connecting to ${device.name ?? 'ring'}…`)
  const startedAt = Math.floor(Date.now() / 1000)
  const frames: IngestFrame[] = []
  const rx: Uint8Array[] = []
  let cursor = 0
  let wake: (() => void) | null = null
  let error: string | null = null
  let server: Server | null = null

  /** Next received frame matching `pred` within `ms`, or null. Skips non-matching frames. */
  const waitFor = async (pred: (f: Uint8Array) => boolean, ms: number): Promise<Uint8Array | null> => {
    const deadline = Date.now() + ms
    for (;;) {
      while (cursor < rx.length) {
        const f = rx[cursor++]
        if (pred(f)) return f
      }
      const left = deadline - Date.now()
      if (left <= 0) return null
      await new Promise<void>((resolve) => {
        wake = resolve
        setTimeout(resolve, left)
      })
    }
  }

  try {
    server = await device.gatt!.connect()
    const service = await server.getPrimaryService(SERVICE)
    const write = await service.getCharacteristic(WRITE)
    const extra = await service.getCharacteristic(EXTRA)
    for (const c of [write, extra]) {
      c.addEventListener('characteristicvaluechanged', () => {
        const v = new Uint8Array(c.value!.buffer.slice(c.value!.byteOffset, c.value!.byteOffset + c.value!.byteLength))
        frames.push({ t: Date.now(), dir: 'rx', hex: toHex(v) })
        if (v.length >= 6) rx.push(v)
        wake?.()
      })
      await c.startNotifications()
    }
    const send = async (hex: string) => {
      await (write.writeValueWithResponse ? write.writeValueWithResponse(fromHex(hex)) : write.writeValue(fromHex(hex)))
      frames.push({ t: Date.now(), dir: 'tx', hex })
    }
    for (const step of plan.steps) {
      await send(step.hex)
      if (step.kind === 'request') {
        await waitFor((f) => dataType(f) === step.data_type, 3000)
        continue
      }
      const header = await waitFor((f) => dataType(f) === step.data_type, 4000)
      if (!header || emptyHeader(header)) continue
      const before = rx.length
      const trailer = await waitFor((f) => dataType(f) === plan.block, 30000)
      if (!trailer) throw new Error(`no block trailer for ${step.data_type.toString(16)}`)
      log(`history ${step.data_type.toString(16)}: ${rx.length - before - 1} data frames`)
      await send(plan.ack)
    }
  } catch (e) {
    error = e instanceof Error ? e.message : String(e)
    log(`error: ${error}`)
  } finally {
    if (server?.connected) server.disconnect()
  }
  if (!frames.length) throw new Error(error ?? 'nothing received')
  log(`uploading ${frames.length} frames…`)
  const res = await api.ingest({ source: 'browser', started_at: startedAt, tz, frames, error })
  return { syncId: res.sync_id, frames: res.frames }
}
