import type { ItemRef } from './items'
import { createContext } from 'react'
import type { Chat } from './types'
import { invoke } from './api'

export const TaskChats = createContext<Chat[]>([])

export type TaskSource = {
  kind: 'project' | 'message' | 'meeting' | 'email' | 'memory' | 'routine' | 'goal'
  key: string
  label: string
  chat_id?: number
  bot_id?: number
  run_id?: number
}
export type Task = {
  id: number
  title: string
  notes: string
  due: string // YYYY-MM-DD or empty
  priority: 'normal' | 'high' | 'low'
  status: 'open' | 'waiting' | 'done'
  repeat: 'none' | 'daily' | 'weekly' | 'monthly'
  steps: { text: string; done: boolean }[]
  depends_on: number[]
  bot_id: number | null
  project_id: number | null
  source: TaskSource | null
  completed: number[] // Unix seconds, including previous occurrences
  updated_at: number
}
export type Project = {
  id: number
  name: string
  objective: string
  memory: string
  members: number[] // bots allowed to answer explicit project requests
  share_memory: boolean
  chats: number[] // references only
  budget: number // max number of bot replies, 0 disables
  used: number
  archived: boolean
  updated_at: number
}
export type ProjectSource = { item: ItemRef | { kind: 'memory'; id: number }; version: string; text: string }
export type SourceLabel = {
  key: string; item: ProjectSource['item']; name: string; section: 'card' | 'kept' | 'file' | 'sent' | 'memory'
  bot_id: number | null; at: number; outside: boolean
}
export type SourcePassage = { label: SourceLabel; version: string; text: string }
export type SourceChoice = null | 'choose' | { preview: ProjectSource['item'] } | SourcePassage
export const choosingSource = (s: SourceChoice) => s === 'choose' || !!s && 'preview' in s
export const attachedSource = (s: SourceChoice): ProjectSource | undefined =>
  s && s !== 'choose' && 'label' in s ? { item: s.label.item, version: s.version, text: s.text } : undefined

export type ProjectReply = { id: number; project_id: number; bot_id: number; prompt: string; answer: string; created_at: number; parent_id: number | null; task_id: number | null }
export const listTasks = () => invoke<Task[]>('tasks')
export const listProjects = () => invoke<Project[]>('projects')
export const saveTask = (task: Partial<Task>, today?: string) => invoke<Task>('task_save', { task: { ...task, today } })
export const saveProject = (project: Partial<Project>) => invoke<Project>('project_save', { project })
export const projectHistory = (id: number) => invoke<ProjectReply[]>('project_history', { id })
export const askProject = ({ id, updated_at }: Project, bot_id: number, prompt: string, parent_id: number | null, task?: { id: number; updated_at: number; previous: number | null }, source?: ProjectSource) =>
  invoke<ProjectReply>('project_ask', { id, updated_at, bot_id, prompt, parent_id, task, source })
