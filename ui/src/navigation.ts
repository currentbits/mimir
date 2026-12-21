import { useEffect, useLayoutEffect, useRef, useState } from 'react'

/** A preference kept on this device (the sidebar's width, pins): never fails, falls back to the default. */
export function useStored<T>(key: string, init: T): [T, (v: T | ((p: T) => T)) => void] {
  const [v, setV] = useState<T>(() => {
    try { const s = localStorage.getItem(key); return s === null ? init : JSON.parse(s) as T } catch { return init }
  })
  const set = (x: T | ((p: T) => T)) => setV(p => {
    const n = typeof x === 'function' ? (x as (p: T) => T)(p) : x
    try { localStorage.setItem(key, JSON.stringify(n)) } catch { /* private mode: this session only */ }
    return n
  })
  return [v, set]
}

/**
 * Back and Forward through where you've been (the browser's, a phone's back gesture, a mouse's back button, ⌘[):
 * each place you go is a history entry, and going back puts the app as it was there. The URL doesn't change.
 * `replaceIf` says when a move only refines the current place (a new bot's page becoming that bot's) instead of
 * being a new one.
 */
export function useBackStack<S>(spot: S, keyOf: (s: S) => string, apply: (s: S) => void, replaceIf?: (prev: S, next: S) => boolean) {
  const stack = useRef<S[]>([spot])
  const at = useRef(0)
  const applyRef = useRef(apply)
  useLayoutEffect(() => { applyRef.current = apply })
  const [canBack, setCanBack] = useState(false)
  const k = keyOf(spot)
  useEffect(() => {
    history.replaceState({ ...(history.state ?? {}), mimirNav: at.current }, '')
    const pop = (e: PopStateEvent) => {
      const n = (e.state as { mimirNav?: unknown } | null)?.mimirNav
      if (typeof n !== 'number' || !stack.current[n]) return
      at.current = n
      applyRef.current(stack.current[n])
      setCanBack(n > 0)
    }
    window.addEventListener('popstate', pop)
    return () => window.removeEventListener('popstate', pop)
  }, [])
  useEffect(() => {
    const prev = stack.current[at.current]
    if (keyOf(prev) === k || (replaceIf && replaceIf(prev, spot))) {
      stack.current[at.current] = spot
      return
    }
    stack.current = [...stack.current.slice(0, at.current + 1), spot]
    at.current = stack.current.length - 1
    // A native hash change already pushed a history entry. Reuse it for this destination.
    if (history.state?.mimirNav == null) history.replaceState({ mimirNav: at.current }, '')
    else history.pushState({ mimirNav: at.current }, '')
    setCanBack(true)
  }, [k]) // eslint-disable-line react-hooks/exhaustive-deps
  return {
    canBack,
    back: () => { if (at.current > 0) history.back() },
    /** Where Back would go. */
    previous: (): S | undefined => stack.current[at.current - 1],
    /** Keep the current entry (after a link's #hash is cleared from the URL). */
    mark: (url: string) => history.replaceState(history.state, '', url),
  }
}
