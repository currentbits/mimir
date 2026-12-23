// Things bots make that you keep: files in a workspace, pinned cards, and files a bot sent to a chat. One way to name
// each, shared by search, the Library and comments.

/** `ws` is a workspace as the core numbers them: a chat's id, or a bot's own folder (files.rs `bot_ws`). */
export type ItemRef =
  | { kind: 'file'; ws: number; path: string }
  | { kind: 'card'; chat: number; id: number }
  | { kind: 'sent'; chat: number; name: string }

/** An item as text, for a link or the page's focus: file:0:Notes/trip.md, card:0:12, sent:0:sent-0-ab12-plan.pdf. */
export const itemKey = (i: ItemRef): string =>
  i.kind === 'file' ? `file:${i.ws}:${i.path}` : i.kind === 'card' ? `card:${i.chat}:${i.id}` : `sent:${i.chat}:${i.name}`

export function itemOf(key?: string): ItemRef | null {
  const m = /^(file|card|sent):(-?\d+):([\s\S]+)$/.exec(key ?? '')
  if (!m) return null
  const at = Number(m[2])
  return m[1] === 'file' ? { kind: 'file', ws: at, path: m[3] } : m[1] === 'card' ? { kind: 'card', chat: at, id: Number(m[3]) } : { kind: 'sent', chat: at, name: m[3] }
}
