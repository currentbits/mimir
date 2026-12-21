import type { ReactNode } from 'react'
import './foundation.css'

export type Tone = 'running' | 'waiting' | 'blocked' | 'done' | 'neutral'

/** Always include a visible state name, even when colour is unavailable. */
export function StateLabel({ tone, children }: { tone: Tone; children: ReactNode }) {
  return <span className="state-label" data-tone={tone}>{children}</span>
}

export function LoadingRows({ label }: { label: string }) {
  return <div className="loading-rows" role="status" aria-label={label}>
    <span aria-hidden="true" /><span aria-hidden="true" /><span aria-hidden="true" />
  </div>
}
