// The app's frame: the sidebar's width, whether it's folded to icons, what you pinned, and Back.
import { useEffect, useRef } from 'react'

// A few glyphs only the frame uses (same 24px stroked grid as ui.tsx's icons).
const NAV_PATHS: Record<string, string> = {
  today: 'M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8Zm0-4.5v2m0 13v2M3.5 12h2m13 0h2M6 6l1.4 1.4m9.2 9.2L18 18M6 18l1.4-1.4m9.2-9.2L18 6',
  tasks: 'M10 6.5h10M10 12h10M10 17.5h10M4 6.5l1.2 1.2 2.3-2.4M4 12l1.2 1.2 2.3-2.4M4 17.5l1.2 1.2 2.3-2.4',
  sidebar: 'M4.5 5.5h15v13h-15zM9.5 5.5v13',
  back: 'm15 6-6 6 6 6',
  bots: 'M7.5 9.5h9a2 2 0 0 1 2 2v5a2 2 0 0 1-2 2h-9a2 2 0 0 1-2-2v-5a2 2 0 0 1 2-2Zm4.5 0V6m0 0a1.2 1.2 0 1 0 0-2.4A1.2 1.2 0 0 0 12 6Zm-2.5 7h.01M14.5 13h.01',
}

export function NavIcon({ name, size = 16 }: { name: string; size?: number }) {
  return (
    <svg className="icon" width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor"
      strokeWidth={1.7} strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d={NAV_PATHS[name] ?? ''} />
    </svg>
  )
}

export const RAIL_MIN = 208
export const RAIL_MAX = 380
export const RAIL_DEFAULT = 252
const clamp = (w: number) => Math.round(Math.min(RAIL_MAX, Math.max(RAIL_MIN, w)))

/** The sidebar's edge: drag it (or arrow keys) to resize, drag it far in to fold the sidebar to icons, double-click
 *  for the default width. Enter folds or unfolds it. */
export function RailResizer({ width, setWidth, collapsed, setCollapsed }: {
  width: number; setWidth: (w: number) => void; collapsed: boolean; setCollapsed: (c: boolean) => void
}) {
  const drag = useRef<{ x: number; w: number; folded: boolean } | null>(null)
  const end = () => { drag.current = null; document.documentElement.classList.remove('rail-resizing') }
  useEffect(() => end, [])
  return (
    <div className="rail-resize" role="separator" aria-orientation="vertical" aria-label="Resize sidebar" tabIndex={0}
      aria-valuemin={RAIL_MIN} aria-valuemax={RAIL_MAX} aria-valuenow={collapsed ? RAIL_MIN : width}
      aria-valuetext={collapsed ? 'Folded to icons' : `${width} pixels`}
      title="Drag to resize · double-click for the default width"
      onPointerDown={e => {
        if (e.button !== 0) return
        e.preventDefault()
        e.currentTarget.setPointerCapture(e.pointerId)
        drag.current = { x: e.clientX, w: collapsed ? 72 : width, folded: collapsed }
        document.documentElement.classList.add('rail-resizing')
      }}
      onPointerMove={e => {
        const d = drag.current
        if (!d) return
        const w = d.w + e.clientX - d.x
        // Past half the narrowest width it folds; pulled back out it opens again.
        if (w < RAIL_MIN * 0.62) { if (!collapsed) setCollapsed(true) }
        else { if (collapsed) setCollapsed(false); setWidth(clamp(w)) }
      }}
      onPointerUp={end} onPointerCancel={end} onLostPointerCapture={end}
      onDoubleClick={() => { setCollapsed(false); setWidth(RAIL_DEFAULT) }}
      onKeyDown={e => {
        const step = e.shiftKey ? 48 : 16
        if (e.key === 'ArrowLeft') { if (!collapsed && width <= RAIL_MIN) setCollapsed(true); else setWidth(clamp(width - step)) }
        else if (e.key === 'ArrowRight') { if (collapsed) setCollapsed(false); else setWidth(clamp(width + step)) }
        else if (e.key === 'Home') { setCollapsed(false); setWidth(RAIL_MIN) }
        else if (e.key === 'End') { setCollapsed(false); setWidth(RAIL_MAX) }
        else if (e.key === 'Enter' || e.key === ' ') setCollapsed(!collapsed)
        else return
        e.preventDefault()
      }} />
  )
}
