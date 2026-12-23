// The Library: files, pinned cards and kept replies from every bot and chat of yours, with their earlier versions.
import type { ItemRef } from '../items'

export function LibraryView({ initial }: { initial?: ItemRef | null; openChat: (id: number, tab: 'chat') => void; chatName: (id: number) => string }) {
  return (
    <div className="library" data-testid="library" data-item={initial ? JSON.stringify(initial) : undefined}>
      <div className="page-head"><h1 className="display">Library</h1><p>Files, cards and replies you kept, from all your bots.</p></div>
    </div>
  )
}
