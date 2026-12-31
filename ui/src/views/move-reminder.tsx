import { useEffect, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { MoveReminder } from './move-reminder-dialog'
import { fullTime, IDLE } from '../format'
import { focusBack } from '../ui'
import type { Routine } from '../types'

export const canMove = (r: Routine) => r.once && !r.cron && !r.retries && r.next_fire < IDLE && r.next_fire * 1000 > Date.now()

// Keep the original time even if a background refresh changes the row while the dialog is open.
export function useMoveReminder(reload: () => Promise<void>) {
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
    if (at) setNotice(`Reminder moved to ${fullTime(at)}.`)
    focusBack(opener.current, '.today .today-hello')
  }
  const dialog = (row || notice) && createPortal(row
    ? <MoveReminder r={row} reload={reload} close={close} />
    : <div className="move-notice" role="status">{notice}</div>, document.body)
  return { open, dialog }
}
