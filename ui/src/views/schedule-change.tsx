import { useEffect, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { SkipRun } from './skip-run'
import { MoveReminder } from './move-reminder-dialog'
import { fullTime, IDLE } from '../format'
import { focusBack } from '../ui'
import type { Routine } from '../types'

export function scheduleAction(r: Routine) {
  if (r.retries || r.next_fire >= IDLE || r.next_fire * 1000 <= Date.now()) return null
  if (r.once) return r.cron ? null : 'Move reminder'
  if (r.paused || r.goal_held || !r.cron || r.cron === 'webhook' || r.cron.includes(':')) return null
  return 'Skip next run'
}

// Keep the original time even if a background refresh changes the row while the dialog is open.
export function useScheduleChange(reload: () => Promise<void>) {
  const [row, setRow] = useState<Routine | null>(null)
  const [notice, setNotice] = useState('')
  const opener = useRef<Element | null>(null)
  useEffect(() => {
    if (!notice) return
    const timer = setTimeout(() => setNotice(''), 5000)
    return () => clearTimeout(timer)
  }, [notice])
  const open = (r: Routine, from: Element | null) => {
    opener.current = from
    setNotice('')
    setRow(r)
  }
  const close = (at?: number) => {
    setRow(null)
    if (at) setNotice(row?.once ? `Reminder moved to ${fullTime(at)}.` : `Run skipped. Next scheduled for ${fullTime(at)}.`)
    focusBack(opener.current, '.today .today-hello')
  }
  const dialog = (row || notice) && createPortal(row
    ? row.once ? <MoveReminder r={row} reload={reload} close={close} /> : <SkipRun r={row} reload={reload} close={close} />
    : <div className="move-notice" role="status">{notice}</div>, document.body)
  return { open, dialog }
}
