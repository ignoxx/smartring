// Shared chart plumbing: measured width, pointer scrubbing (hover, tap, drag, arrow keys),
// and the readout line that names what is being inspected.
import { useEffect, useRef, useState, type ReactNode, type RefObject } from 'react'

/** Tracks an element's width so charts draw at real pixels (crisp text, no stretched strokes). */
export function useWidth<T extends HTMLElement>(): [RefObject<T | null>, number] {
  const ref = useRef<T>(null)
  const [width, setWidth] = useState(0)
  useEffect(() => {
    if (!ref.current) return
    const ro = new ResizeObserver(([e]) => setWidth(Math.round(e.contentRect.width)))
    ro.observe(ref.current)
    return () => ro.disconnect()
  }, [])
  return [ref, width]
}

const LONG_PRESS_MS = 250
const TAP_SLOP = 8

/**
 * Returns the inspected x within the element, or null.
 * Mouse: follows the hover. Touch: a tap pins the crosshair (tap again to move it, tap outside to clear);
 * a long press then drag scrubs. Keyboard: the chart is focusable, arrows move, Escape clears.
 */
export function useScrub<T extends HTMLElement>(ref: RefObject<T | null>): number | null {
  const [x, setX] = useState<number | null>(null)
  useEffect(() => {
    const el = ref.current
    if (!el) return
    el.tabIndex = 0
    let timer: number | undefined
    let touching = false
    let start: { x: number; y: number } | null = null
    let last: number | null = null
    const set = (v: number | null) => { last = v; setX(v) }
    const at = (e: PointerEvent) => e.clientX - el.getBoundingClientRect().left
    const down = (e: PointerEvent) => {
      if (e.pointerType === 'mouse') return
      const px = at(e)
      start = { x: e.clientX, y: e.clientY }
      timer = window.setTimeout(() => {
        touching = true
        set(px)
      }, LONG_PRESS_MS)
    }
    const move = (e: PointerEvent) => {
      if (e.pointerType === 'mouse' || touching) set(at(e))
      else if (start && Math.hypot(e.clientX - start.x, e.clientY - start.y) > TAP_SLOP) window.clearTimeout(timer)
    }
    const up = (e: PointerEvent) => {
      window.clearTimeout(timer)
      if (e.pointerType === 'mouse') return
      // A short tap pins the crosshair where it landed; a finished drag leaves it where it ended.
      if (!touching && start && Math.hypot(e.clientX - start.x, e.clientY - start.y) <= TAP_SLOP) set(at(e))
      touching = false
      start = null
    }
    const leave = (e: PointerEvent) => e.pointerType === 'mouse' && set(null)
    const clear = () => set(null)
    const outside = (e: PointerEvent) => !el.contains(e.target as Node) && set(null)
    const key = (e: KeyboardEvent) => {
      const w = el.getBoundingClientRect().width
      if (e.key === 'ArrowRight' || e.key === 'ArrowLeft') {
        e.preventDefault()
        const step = (e.key === 'ArrowRight' ? 1 : -1) * w / 30
        set(Math.max(0, Math.min(w, (last ?? w / 2) + step)))
      } else if (e.key === 'Escape') set(null)
    }
    // While scrubbing by touch, stop the page from scrolling.
    const touchmove = (e: TouchEvent) => touching && e.preventDefault()
    el.addEventListener('pointerdown', down)
    el.addEventListener('pointermove', move)
    el.addEventListener('pointerup', up)
    el.addEventListener('pointerleave', leave)
    el.addEventListener('pointercancel', up)
    el.addEventListener('keydown', key)
    el.addEventListener('blur', clear)
    el.addEventListener('touchmove', touchmove, { passive: false })
    document.addEventListener('pointerdown', outside)
    return () => {
      el.removeEventListener('pointerdown', down)
      el.removeEventListener('pointermove', move)
      el.removeEventListener('pointerup', up)
      el.removeEventListener('pointerleave', leave)
      el.removeEventListener('pointercancel', up)
      el.removeEventListener('keydown', key)
      el.removeEventListener('blur', clear)
      el.removeEventListener('touchmove', touchmove)
      document.removeEventListener('pointerdown', outside)
    }
  }, [ref])
  return x
}

/**
 * The inspect readout: one fixed line above a chart (never a card over the data), announced politely.
 * Shows `idle` until something is being inspected.
 */
export function Readout({ idle, children }: { idle: string; children?: ReactNode }) {
  return (
    <p className="readout" aria-live="polite">
      {children ?? <span className="muted">{idle}</span>}
    </p>
  )
}

/** "Nice" y ticks covering [min, max], never finer than `minStep` (1 = whole units only). */
export function ticks(min: number, max: number, count = 4, minStep = 0): number[] {
  if (min === max) {
    min -= 1
    max += 1
  }
  const raw = Math.max((max - min) / count, minStep)
  const mag = 10 ** Math.floor(Math.log10(raw))
  const step = [1, 2, 2.5, 5, 10].map((m) => m * mag).find((s) => s >= raw && (minStep < 1 || Number.isInteger(s))) ?? raw
  const out: number[] = []
  for (let v = Math.floor(min / step) * step; v <= max + step * 0.001; v += step) out.push(+v.toFixed(6))
  if (out[out.length - 1] < max) out.push(out[out.length - 1] + step)
  return out
}
