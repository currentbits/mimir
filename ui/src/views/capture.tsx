// "Save as task": one explicit button that turns something you're looking at (a reply, a promise from a meeting, an
// email handed to you, a goal waiting on you, a task memory, a reminder) into a task of your own. The task keeps where it
// came from (source kind + key), so saving the same thing twice finds the task already made.
import { useContext, useState } from 'react'
import { tell, Icon } from '../ui'
import { HOUSEHOLD, INCOGNITO, LOCAL } from '../shared'
import { TaskChats, saveTask, type Task, type TaskSource } from '../work'
import type { Chat, Goal } from '../types'

export type TaskDraft = Partial<Task> & { title: string; source: TaskSource }

/** Ask the app to show a task (it listens for this). */
export const openTask = (id: number) => window.dispatchEvent(new CustomEvent('mimir-open-task', { detail: id }))

/** A chat whose content is yours to make tasks from: not incognito, not a guest's, not one shared with others. */
export const ownChat = (c: Chat | undefined) => !!c && c.chat_id !== INCOGNITO && c.chat_id !== HOUSEHOLD && !c.guest && !c.family && (c.chat_id === LOCAL || !!c.private)

function useOwnChat(chatId?: number) {
  const chats = useContext(TaskChats)
  return chatId === undefined || ownChat(chats.find(c => c.chat_id === chatId))
}

/** A task title from free text: its first real line, without markdown marks, cut to a readable length. */
export function titleOf(text: string, n = 120): string {
  const line = text.split('\n').map(l => l.replace(/^\s*(#+|[-*+>]|\d+[.)])\s*/, '').replace(/[*_`~]/g, '').trim()).find(Boolean) ?? ''
  return line.length > n ? `${line.slice(0, n).trimEnd()}…` : line
}

/** A due date (YYYY-MM-DD, local) from Unix seconds. */
export function dueOf(at: number): string {
  const d = new Date(at * 1000)
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`
}

/** A goal that waits on you (stuck, or ready for your review), as a task. The same goal is the same task wherever it's saved from. */
export function goalTask(g: Goal): TaskDraft {
  const notes = [g.why && `${g.status === 'review' ? 'Not yet done because' : 'Waiting on you'}: ${g.why}`, g.done_when && `Done when: ${g.done_when}`].filter(Boolean).join('\n')
  return {
    title: titleOf(g.status === 'review' ? `Review: ${g.text}` : g.text),
    notes,
    source: { kind: 'goal', key: String(g.id), label: titleOf(g.text, 80), chat_id: g.chat_id, bot_id: g.bot_id },
  }
}

/** Save a draft as a task, cut to what a task holds. */
export const saveDraft = (task: TaskDraft) => saveTask({ ...task, title: titleOf(task.title, 180), notes: Array.from(task.notes ?? '').slice(0, 10000).join(''), source: { ...task.source, label: titleOf(task.source.label, 150) } })

/** The button. `chatId`: the chat the content is from; nothing shows for a chat that isn't yours.
 *  compact: an icon (beside a reply's copy button); `className` restyles it to sit with other icons. */
export function SaveTask({ task, chatId, compact = false, className, disabled = false }: {
  task: TaskDraft; chatId?: number; compact?: boolean; className?: string; disabled?: boolean
}) {
  const own = useOwnChat(chatId)
  const [busy, setBusy] = useState(false)
  const [saved, setSaved] = useState<Task | null>(null)
  if (!own || !task.title.trim()) return null
  const cls = className ?? (compact ? 'msg-copy' : 'btn btn-sm btn-ghost')
  if (saved) return (
    <button type="button" className={cls + (compact ? ' done' : '')} onClick={() => openTask(saved.id)}
      aria-label="Open task" title={`Saved as a task: ${saved.title}. Open it`}>
      <Icon name="check" size={13} />{!compact && 'Open task'}
    </button>
  )
  const save = () => {
    setBusy(true)
    saveDraft(task).then(setSaved, e => tell(`Couldn't save it as a task: ${e}`)).finally(() => setBusy(false))
  }
  return (
    <button type="button" className={cls} disabled={busy || disabled} onClick={save} aria-label="Save as task"
      title={`Save as task: ${task.title}`}>
      <Icon name="plus" size={13} />{!compact && (busy ? 'Saving…' : 'Save as task')}
    </button>
  )
}
