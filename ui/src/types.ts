export type ChannelStatus = { kind: 'telegram' | 'slack' | 'discord' | 'signal' | 'whatsapp' | 'imessage'; connected: boolean; handle: string | null; error: string | null }

export type Status = { bot_id: number; provider: string; pair_code: string | null; channels: ChannelStatus[]; error: string | null }

export type Bot = {
  id: number; name: string; persona: string; provider: string; model: string; base_url: string; tools: string
  has_telegram_token: boolean; has_slack: boolean; has_discord: boolean; has_signal: boolean; has_whatsapp: boolean; has_imessage: boolean
  /** Its creature, as you chose it (JSON of Look); empty = the one its id gives it. */
  look?: string
  /** The folder you chose as its workspace, on the machine Mimir runs on; empty = Mimir's own workspaces. */
  workdir?: string
  /** How its file_write asks: '' (as Permissions says), ask, allow or off. */
  file_write?: string
}

/** What a rehearsal did. `run`: its own run in Activity; `input`: what a real run would have been handed that it ran on
 * (the meeting, the email, what changed on the watched page); `missing`: why it had none of something. */
/** A routine's likely monthly cost (budget.rs): its runs a month by the schedule (none: events or once), at the average
 *  of its last runs, or with none yet the rehearsal's. Money only when every run it goes by had a price. */
export type Projection = { basis: 'runs' | 'rehearsal' | 'none'; runs: number; per_run: number; per_run_usd: number | null; runs_month: number | null; month_tokens: number | null; month_usd: number | null }

export type Rehearsed = { reply: string; would: string[]; looked: string[]; run?: number | null; input?: string[]; missing?: string[]; cost?: Projection | null }

export type Chat = { chat_id: number; title: string; memories: number; channel: string; guest?: boolean; household?: boolean; family?: boolean; private?: boolean }

/** A bot in a group chat; one that left (taken out or deleted) keeps its name, for what it said there. */
export type Member = { bot_id: number; name: string; gone: boolean }
/** A group chat: the name you gave it ("" for none: it's called after its bots) and who is or was in it. */
export type GroupInfo = { chat_id: number; name: string; members: Member[] }

export type Kind = 'convention' | 'knowledge' | 'task'

export type Delivery = 'now' | 'digest' | 'log' | 'card'

export type Routine = { id: number; revision: string; bot_id: number; quiet: boolean; paused: boolean; chat_id: number; cron: string; prompt: string; next_fire: number; delivery: Delivery; once?: boolean; retries?: number; watch?: string; urgent?: string; ends?: number; followup?: boolean; goal_held?: boolean; for_goal?: boolean; only_when?: string; fails?: number; failing?: boolean; phone?: string }

export type Tab = 'chat' | 'memory' | 'skills' | 'routines' | 'activity'

export type ComputerStatus = { available: boolean; enabled: boolean; running: boolean }

export type Run = {
  id: number; bot_id: number; chat_id: number; reply?: string | null; parent_run?: number | null; trigger: 'message' | 'meeting' | 'project' | 'routine' | 'rehearsal' | 'tidy' | 'delegated' | 'reported' | 'import' | 'know_me' | 'check' | 'catch_up'; routine_id: number | null; provider: string; model: string | null
  status: 'running' | 'ok' | 'error' | 'missed' | 'unchanged'; error: string | null; started_at: number; server_hour?: number | null; ended_at: number | null
  tokens_in: number; tokens_out: number; cost_usd: number | null; tool_calls: number
  delivered?: string | null; last_change?: string; repeats?: number; streak?: number; pauses?: boolean; cache_read?: number; cache_write?: number; estimated?: boolean
  /** What it was asked, as one plain line the server cut (the person's message, the task, the routine's prompt); none for housekeeping. */
  asked?: string | null
  /** A task handed over: the bot whose run asked for it. */
  parent_bot?: number | null
}

export type Approval = { id: number; bot_id: number; chat_id: number; tool: string; summary: string; created_at: number; expires_at: number; guest?: boolean; kind?: 'rule' | 'guarded' | 'guest' | 'login' | 'plan' | 'bot' | 'send' | 'takeover' | 'signin' | 'remind' | 'unasked' | 'loop' | 'sensitive' | 'drift' | 'userfile' | 'target' | 'shell'; site?: string | null; parked?: boolean; allowed_before?: number
  /** A card whose text you can edit before it goes: its fields (subject and body editable; to, cc and account shown). */
  draft?: Record<string, string> | null
  /** shown:<where> once a card or the app showed it; failed:<error> (or shown:app; card failed:…) if its chat-app card couldn't be sent. */
  delivery?: string | null
  /** The chat's goal while it's on (For this task ends with it). */
  goal_id?: number | null
  /** How this may be answered here, least lasting first (the core's list; decide refuses anything else). */
  choices?: Answer[] }

/** once and deny always; run: anything like it until this reply ends; task: this bot, this chat, until its goal ends;
 *  day: this bot, this chat, for 24 hours; always: every bot, every chat, no end. */
export type Answer = 'once' | 'deny' | 'run' | 'task' | 'day' | 'always'

/** Access you gave one bot for a while (Settings → Permissions → Active access). */
export type Grant = { id: number; bot_id: number; chat_id: number; tool: string; site: string | null; goal_id: number | null; goal: string | null; expires_at: number; uses: number; last_used: number | null; created_at: number; live: boolean }

/** What a bot would do with a tool, from the gate's own evaluator (nothing runs). */
export type Preview = { decision: 'allow' | 'ask' | 'deny'; why: string[]; bot: string; tool: string; site: string | null }

export type Busy = { bot_id: number; chat_id: number; trigger: string; step: string | null }

export type Account = { installed: boolean; signed_in?: boolean; version?: string; plan?: string | null; account?: string | null; key?: boolean; error?: string | null; server?: string; base?: string; models?: Model[] }

export type Model = { id: string; tools: boolean | null; name?: string }

/** A monthly budget against this month's spending (budget.rs): money where the account reports prices, else tokens. */
export type BudgetUse = { scope: string; unit: 'usd' | 'tokens'; amount: number; spent: number; unpriced: number; pct: number; waived: boolean; held: boolean
  /** In money, but its bots now use accounts without prices: it counts nothing. */
  stale: boolean
  /** In money, and a bot in it uses Claude: list prices, not a bill on a Claude plan. */
  list_price: boolean }

/** `budget`: a monthly budget's hold (key hold:budget:…), with where that budget stands. */
export type Hold = { key: string; bot_id: number; routine_id: number | null; routine?: string | null; person?: string | null; until: number; why: string; cap: boolean; budget?: BudgetUse | null }

/** A chat's goal: one lasting objective its bot works on until it's done. */
/** review: the bot says it's done, but the log can only show part of it (it asked, or saved something): you close it. */
export type Goal = { id: number; bot_id: number; chat_id: number; text: string; done_when: string; status: 'active' | 'paused' | 'blocked' | 'review' | 'done'; progress: string; why: string; budget: number; spent: number; tainted: boolean; created_at: number; updated_at: number
  /** What it was closed on, or put up for review with: one receipt or result per line. */
  evidence?: string; done_at?: number | null }

/** A plain ask you keep allowing (5 times in 30 days, never denied): Needs you offers to stop asking. */
export type RuleHint = { tool: string; site: string | null; times: number; bot_id: number }
export type Inbox = { approvals: Approval[]; missed: Approval[]; failed: Run[]; holds?: Hold[]; goals?: Goal[]; suggestions: { chat_id: number; count: number }[]; unconfirmed?: { chat_id: number; count: number }[]; rule_hints?: RuleHint[]; mail?: HandedOver[]; server_update?: { current: string; latest: string; how: string } | null; damage?: string | null
  /** Routines paused since then because you were away; your next message (or Resume) starts them again. */
  away?: number | null
  /** Monthly budgets past 50, 75 or 90% this month, until dismissed; and money budgets that no longer count anything. */
  budgets?: { budget: BudgetUse; routine: string | null }[]
  /** Routines whose results nobody opens: keep, pause or move to the digest? */
  unread?: UnreadRoutine[] }

/** A routine nobody reads: its last `unread` results weren't opened. `digest`: Move to digest is offered. */
export type UnreadRoutine = { routine_id: number; bot_id: number; chat_id: number; prompt: string; unread: number; digest: boolean; seen: 'app' | 'chat' | 'mixed' }

/** A reply to a bot's email it handed to you instead of answering: who, what, and the bot's one line. */
export type HandedOver = { id: number; bot_id: number; chat_id: number; account: string; from: string; subject: string; summary: string; at: number }

/** A pause: the bot, or null for all of them; until when (0: until you resume). */
export type Pause = { bot_id: number | null; until: number }

export type Skill = {
  id: number; bot_id: number; name: string; description: string; body: string; run_id: number | null; status: 'proposed' | 'active'; created_at: number
  kind: 'learned' | 'patch' | 'merge' | 'retire' | 'taught' | 'saved' | 'library'; reason: string; replaces: number[]; uses: number; last_used: number | null
  /** Its words came from outside (taught, imported, saved after a page), in this version or one it was made from. */
  outside: boolean
}

export type LibrarySkill = { slug: string; category: string; name: string; description: string; body: string; needs: string[]; added: number[]; missing: Record<string, string[]>; schedule: { cron: string; label: string; prompt: string; quiet: boolean } | null }

export type ToolServer = { name: string; preset: string | null; command: string; args: string[]; url: string; env: string[]; headers: string[]; tools: number; signed_in?: boolean; sensitive?: boolean; suggest_sensitive?: boolean; update?: string | null; unconfirmed?: number }
