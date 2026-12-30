# Bots and chats

## Today

After setup, Mimir opens on **Today**: one list, with each thing on it once. The line under the greeting counts
what’s below. Opening it doesn’t send anything to an AI. Choose a bot near the top to start a chat.

- **Needs you** takes you to the request, failed run or chat that needs a decision, the most pressing first.
- **Today** shows what’s working now, overdue and due tasks, then each routine or reminder still to come before
  midnight on your device. Use **Stop** on a reply that Mimir can interrupt; stopping leaves completed actions in
  place. Select a routine to find it in Routines. A watch waiting for an event has no fixed start time.
- **Finished** shows results and tasks done since you were away, newest first, with several results of one
  routine as one row. Unchanged checks are one line. Select a result for the full reply and tool history in
  Activity. Your first visit covers a day. Later visits look back up to a week, with the same starting point when
  you return within 30 minutes. The schedule and recap omit guest and incognito chats.

Each section shows its first few rows; the rest are a press away. A thing shows only in the first section it
belongs to: a routine that failed stays under Needs you, with when it runs again.
[Briefings and automation](briefings-and-automation.md#personalize-today) covers **This week**, **⋯** and
**Customize**.

On desktop, drag the edge of the sidebar or focus it and use the arrow keys. Enter folds or expands it.
Right-click a bot or chat to pin it. Press **Ctrl+6** for Today, **Ctrl+0** for Inbox or **Ctrl+K** to
[search or do something](#search-or-do-something). On a Mac use Command in place of Ctrl. On a phone, the bottom bar has Today, Chats,
Inbox, Tasks and More. **[Tasks](tasks-and-projects.md)** collects commitments and projects. Select **Following** there to check goals and watches.

Inbox, Tasks, Settings and the rest open as pages in place of the chat or Today, which stay as you left them: Back
(or Escape, or **Ctrl+[**) returns there. On a phone, a page from More or a bot's page has a back arrow at its top left.
The icons at the top right of a chat open its **Memory**, **Skills**, **Routines** and **Activity** beside it, so you
can keep chatting; select the same icon, **×** or Escape to close it. In a narrow window or on a phone they open as a
page instead.

### Search or do something

**Ctrl+K** (**⌘K** on a Mac), or the magnifier at the top of the sidebar, opens one box that finds anything of
yours. On a phone, the magnifier is at the top of Today and of Chats. With the box empty it lists your recent bots
and chats and the app's places. As you type, bots, chats, places and matching settings show at once. After a short
pause the box adds:

- **Messages** in your chats, with who said it, where and when. Opening one shows it in its chat.
- **Tasks**, open and done, by their title, notes and steps.
- **Memories** of your chats and the household that are still current (not replaced or forgotten). Opening one
  shows it marked in Memory. Finding a memory here doesn't count as a bot recalling it.
- **Files** in the [Library](memory.md#the-library) by name and the contents of text files. Files a bot sent
  you appear by name. In a folder you chose for a bot, search covers only what Mimir wrote.
- **Trackers** by title. Results show pending and starred changes, with trackers that need review first.
  Search leaves out tracker rows and private notes. The original conversation still appears under Messages.
  Type **Trackers** for all saved comparisons or **Review tracker changes** for just the ones awaiting review.
- **Cards**, **meetings** (title, notes, summary and what was said; on the desktop app these are always this
  computer's), **routines** and **projects**.

Every word you type must match, the last one by its beginning, and case and accents don't matter: "cafe bud" finds
"Café budget". Each kind shows a few results with **Show more** under them. Use the arrow keys and Enter, and Escape
to close; Back returns to where you were.

The box also does things. Each shows what will happen, and nothing happens until you choose it:

- **new task** *call the bank* adds a task, with a way to open it or undo it. **new routine** and **new bot** open
  where you set one up.
- **pause** *Scout*, **resume** *Scout*, **pause all** and **resume all**. Pausing asks for how long, as the
  sidebar's menu does.
- **run** *the morning brief* finds the routine by its words, says which bot runs it, and runs it as **Run now**
  does. Its result comes to its chat, and anything it needs your OK for still asks.
- **ask** *Scout what's on Friday* puts the words in Scout's message box for you to send. If you already started a
  message to Scout, it stays and the box says so.

Nothing from a guest's chat, a family group, an incognito chat, Telegram guest mode or a chat opened with a chat API
token shows up in search: only your own chats, the household's memories, your tasks, meetings and projects.

## Bots

You can run several bots. Each has its own **name**, **role** (persona and instructions), **AI account and model**,
messaging-app tokens and **tool allowlist**. Create them with **+** in the sidebar; a template by job (Morning briefer,
Follow-up keeper, Researcher, Page watcher, Weekly reviewer) fills in the role and offers the routines that job needs.

Click a bot in the sidebar to chat with it: you see your conversation with that bot only. **This computer** under Chats shows the built-in chat with all your bots together. Its page, with all of the above, is a right-click
away (**Settings**), or the gear next to the bot picker under the chat.

Each bot is a small creature in its own colour, with a shape, eyes and a detail of its own. You choose it: a new bot
starts as a random creature, and clicking its face (on the new-bot page, on its page later, or when naming your first
bot) opens the picker: 12 colours, 4 shapes, 4 kinds of eyes and a detail (rosy cheeks, a sprout, an antenna,
freckles, or nothing), each shown on the creature itself, plus **Surprise me**. Bots you never styled get a look from
their id, so no two neighbouring bots look alike. It breathes, blinks and glances around; the one you're talking to follows your pointer
and listens while you type. While it works its face shows what it's doing: thinking, searching, reading, writing,
saving to memory, waiting for your OK. That shows in the sidebar too, whatever it's working on and wherever: a reply
in Telegram, a routine, a task another bot handed it, a memory tidy-up, with the line under its name saying what
("Running a routine", "Searching memory…"). It's pleased when a reply lands, startled when you stop it, and upset when a
messaging app fails or a run went wrong. On the bots' computer it watches you while you teach it by showing. Faces in
history and lists only blink, so a long chat doesn't fidget; with reduced motion on, they keep still.

What's shared and what isn't:

| Shared by all your bots | Per bot |
|---|---|
| Memory (facts, preferences, tasks about you) | Routines, conversations, AI sessions |
| Meetings | Approvals and the run log |
| Saved logins, tool servers (each bot can switch servers off) | Skills (unless shared with all bots), allowed tools |

### Choose tools for one bot

Right-click the bot, open **Settings** and scroll to **What it can do**. Search by label or tool name
(such as `web_fetch`). **Selected only** shows your current choices. Searching only changes the view.

- To start with no Mimir tools, choose **Clear all**. This clears hidden choices too. Switch on just the
  tools you want and press **Save**. You can also save with everything off. The bot can still chat.
- **Create routines** also controls changing routines and setting and updating goals. **Read your email**
  includes handing replies back to you. Searching for any linked action brings up its switch.
- **Show server actions** lets you choose individual actions. Selecting a whole server includes its future
  actions. Turning one action off keeps the remaining listed actions on that server as a fixed selection.
- **All current and future tools** is the default for new bots. Turning individual switches back on keeps
  your explicit selection. Use the button to include new tools and servers automatically again.

These choices limit which Mimir tools this bot can call. They leave shared [permission rules](tools-and-safety.md#allow-ask-deny),
chat history, shared memory and scheduled routines in place. A selected tool may still need setup or approval.

### Export, import and duplicate

Right-click a bot and choose **Export…** to save it as one file (`<name>.mimir-bot.json`). The file holds its name, look,
role, AI account and model, allowed tools, accepted skills, repeating routines, your tool rules for the tools it may use,
and the tool servers it uses (their config only). It never holds tokens, keys, saved logins, memories, chats or the run
log. A tool server's env and header values are left empty (their names stay, so you know what to fill in), an argument
that looks like a key is blanked, and every address in it (the AI account's, a server's, a page a routine watches) loses
its `user:password@` and `?…` parts. A skill or routine that mentions a saved login or
a key is left out. A password typed into the role or a tool server's settings isn't recognised, so check those before
you share the file.

**From a file…** on the new-bot page (**+** in the sidebar) reads one. Before anything is added you see the bot and
everything in the file:

- **Its role**, in full. A role that tells the bot to save memories, set up routines or checks, contact other people
  or keep things from you is flagged, like the warnings below. Such a bot's runs count as outside content (so what it
  changes asks you first) until you press **Keep this role** on its page or change the role there. An ordinary role
  shows no warning and works as any you type, and so does the role in a duplicate of your own bot.
- **Skills** arrive as proposals in Memory, to read and accept one by one. **Show** opens a skill's full instructions.
- **Routines** arrive paused, and count as outside content when they run. They keep their settings: the page or mailbox
  a quiet check watches, where results go (digest, run log, pinned card), when one comes through right away, and when
  it ends. One whose end has already passed is left out, as is one started by email that also watches something.
- Anything in a skill or routine that pipes a download into a shell (`curl … | sh`), holds a base64 blob or downloads a
  program is flagged on its line, as is text that reads like an instruction to the assistant. Mimir never runs a skill's
  setup steps.
- **Tool rules** that differ from yours are listed. One looser than yours (allowing what you have asking, say) is never
  used: change it under Settings → Permissions if you want it. Stricter ones are used only if you tick **Use its
  stricter rules too**, because tool rules apply to all your bots.
- **Tool servers** are listed with what they run or reach. None is added or started from the file: set one up under
  Settings yourself if you trust it.
- **Its AI account** uses your own settings for that account, never an address from the file (your key would go
  there). If the file asks for one, the card shows it; set it on the bot's page afterwards if the bot needs it.

Nothing is added until you press **Add bot**. The bot gets "(copy)" after its name if you already have one by that name.
If this Mimir can't use its AI account, it uses your first bot's account instead. **Duplicate…** in the right-click menu
does the same with the bot's own file: an export, then an import on this computer that keeps the original's AI address.

## Where you talk to them

- **This computer** (the built-in chat in the app). Replies stream in, with a line showing what the bot is doing
  ("Searching memory…", "Reading a web page…", "Waiting for your OK…") and, after a few seconds, how long it's been
  working. You can keep typing while it works: what you send then ("actually, only this week") reaches the reply in
  progress, which says *Changing course…* and answers with it in mind, instead of finishing the old answer first.
  Press Enter or **Change current reply** to do that. For a separate question, choose **Send after reply**.
  You can queue one text message in your private built-in chat with that bot. Edit or remove it above the composer.
  It starts a fresh turn after a successful reply, even if you leave the chat. Stop, a failed reply, an unresolved
  approval or an uncertain result leaves it paused. Review the chat and choose **Send now** when ready.
  Starting fresh, branching or clearing history discards the queued message.
  **Stop** cuts a reply off; what was written so far stays, marked *Stopped*. A reply that runs long (twice the bot's
  usual time, at least 2 and at most 5 minutes) gets a slim line above the message box: "Still working, 6 min" and what
  it's doing, with **Stop** and **Wait**. A reply has 10 minutes; each **Wait** gives it 10 more from when you press it,
  up to an hour in all, and the line says when it will stop if you don't. If it's waiting for your OK then, it gets
  until that request runs out, and a minute to finish. Time your computer sleeps doesn't count. At its limit it stops and says so, keeping
  what it wrote and listing what it had already done. It's also stopped when nothing at all happens for 5 minutes (no
  text, no step, no tool; change or turn this off under **Settings → Replies**, "Stop a reply when nothing happens
  for"), but never while it waits for your OK, a tool is still within its own time, or the AI may just be thinking (it
  hasn't started its answer, or it's the Codex app, which says nothing until it's done), and a Wait holds that off too.
  Routines and other runs nobody watches keep 10 minutes. If Mimir itself stops mid-reply (a crash, a quit, an update,
  a flat battery), your message stays in the chat with a note that the reply was cut off, about when, and that some
  steps may already have happened, naming any it had done (an email sent, an event added). It isn't run again on its
  own; **Try again** under the note sends your message again. A reply still being written in
  Telegram, Slack or Discord can be stopped from the app too: open it under **Activity**. "Start fresh" (or `/new`)
  begins a new conversation. When a reply saved a memory, its "Saved to memory" chip has **Undo**.
  A chat opens on its newest 200 messages; **Show earlier messages** at the top pages back. **Search this chat**
  (⌘F / Ctrl+F) finds older messages by their words, and a hit jumps to it. Telegram, Slack and Discord chats have the
  same.
- **Quick ask**: ⌥Space (Mac) or Ctrl+Alt+Space (Windows, Linux) opens a Spotlight-style panel from any app. It's the
  same built-in chat, so the exchange is there afterwards.
- **Push-to-talk** (desktop app): in the chat box or quick ask, hold ⌥ (Mac) or Ctrl (Windows, Linux) on its own and
  speak; let go and the words appear in the box, ready to edit and send. whisper.cpp transcribes them on your computer
  (the speech model downloads once, the first time); nothing is sent until you send it. The microphone is the one
  chosen for meetings.
- **Dictate** (web app, on a computer or a phone): the microphone button in the chat box. Tap it to start and again
  to stop, or hold it with the mouse and let go; Enter or Space works from the keyboard. The words go in where the
  cursor was, ready to edit and send; nothing is sent until you send it. A recording stops by itself at 5 minutes,
  with a warning a minute before. The first time, Mimir says where your voice goes: it **stays on your server**
  when the server transcribes it itself, or it **goes to** your OpenAI-compatible key's service, which it asks you
  to agree to (and again if that changes). The browser needs Mimir over `https://` (or `localhost`) to use the
  microphone, and the server needs speech to text: built into the Docker image, else an OpenAI-compatible key
  (Settings → AI keys) or an installed `whisper-cli`. Leaving the chat or the page for long stops a recording.
- **Read aloud**: on a bot's reply, the speaker button (on a phone, in the reply's long-press menu) reads it out with
  a voice on your device, in the reply's language where it can tell (English, Dutch, German, French, Spanish). It
  reads what you see, without formatting marks, and names code blocks and tables instead of reading them out. Tap
  again to stop. It's there only when your device has a voice of its own, since the browser's online voices would
  send the text away.
- **Telegram, Slack, Discord.** One bot can be on all three at once. Each connects *out* (long-polling, Socket Mode,
  the Gateway), so you don't need a public address. A chat that has been quiet for 12 hours starts a new conversation
  with its next message, opening with a short "where we left off" quoted from Mimir's log. Each reply then re-sends
  less, and anything outside the bot read earlier stops counting (unless it's in the quoted part). Set the hours, or 0
  for never, under **Settings → Replies**.
- **Signal**, through signal-cli-rest-api and a number of the bot's own: direct chats, with approval cards and
  questions as numbered lists you answer with a number. Setup: [Connect](connect.md#signal).
- **WhatsApp**, through Meta's Cloud API and a business number of the bot's own, on a server only (Meta calls Mimir's
  webhook): direct chats, with buttons, and it can only write within 24 hours of your last message there. Setup:
  [Connect](connect.md#whatsapp).
- **iMessage**, in the Mac app only: one Messages conversation you choose (a note to yourself, or a chat with a second
  Apple ID), read on this Mac while it's awake, with numbered lists as on Signal. Setup: [Connect](connect.md#imessage).

### What a reply did, from the log

Every reply is checked against its own run log. No model and no network requests are involved, and the reply itself is never changed.

- **Receipts and sources.** In Telegram, Slack and Discord, lines like "✓ Sent an email to ana@…", "✓ Added Tue 14 Oct
  15:00, "Dentist"" or "✓ Reminder set for …" follow the reply. A "Sources:" line lists the pages it read and the
  searches it ran. The app shows the same things as chips under the reply.
- **Claims with nothing behind them.** A reply that says it sent, booked or will remind you, when no matching action
  succeeded in that run, gets a note: *Not done in this reply: …*. An action that is still waiting for your OK doesn't
  count. If it promised a reminder, the app shows a **Set it** button. In a messaging app, reply "set it".
- **Links.** A link that the run never opened or found in a search is listed as unchecked. Links you sent yourself are
  not. Routine results get the same checks.

### Guests

You can let someone else talk to your bots (a partner, a housemate): give them a pairing code and they pair their own
chat with it. The first person to pair on each app is you; anyone else pairing after that is a **guest**, and Mimir
tells them so when they pair. In a guest's chat the bots keep the guest's own memory, routines, reminders and files,
and can read the web, search and make calendar links. They get none of yours: no email, calendar, meetings, saved
logins, browser, tool servers or the bots' computer, and they can't make new bots. Guest chats say *guest* in the
sidebar. The **Guest** / **Yours** button at the top of a chat changes it (say, for your own second account, or a chat
someone else paired before Mimir told guests apart).

### The household and family groups

The **Household** (in the sidebar once it's used) is a set of memories and lists you share with people you choose: a
shopping list, plans, who does what. Bots in your own direct chats and the built-in chat read it and can add to it
(`memory_store` with `household`). A guest reads it once you press **Add to household** at the top of their chat. What a
guest adds doesn't change anything yet: it's a suggestion in your **Needs you** ("Sam wants to add this to the
household"), which you accept or dismiss. Your own additions go straight in. The household has a Memory tab like any
chat (edit, pin, forget, history), but no conversation of its own.

**Family group.** In a group chat you paired (say a Telegram group with your partner and kids), **Make family group**
lets everyone in your household talk to the bots there, not just you. People outside the household are still ignored,
and only you can press Approve / Deny. Each message reaches the bot with who wrote it ("Sam: …"). A family group is a
guest's chat whoever paired it (several people read it), so bots there get none of your email, calendar, meetings or
logins. Your household is you plus each guest whose direct chat you added on the same app. (On Telegram, a bot
in a group only sees every message if its privacy mode is off in @BotFather; otherwise talk to it with an @-mention.)

In any other Telegram group, the bot answers only a message that @-mentions it, replies to one of its messages, or is
a `/command`, even with privacy mode off. A family group's bot answers every message it sees.

### Pairing a messaging app

Only chats you've paired can talk to your bot. Send it `pair <CODE>` (the code is on the bot's page, or printed by
`mimir serve`), or on Telegram tap the `t.me/<bot>?start=CODE` link. A code pairs one chat, then the bot makes a new
one (the page shows it; with `mimir serve`, restart it for a new one: codes aren't written to the log after
startup), so a code someone else saw can't be reused; after 5 wrong codes, a chat's tries are ignored
for an hour. The bot answers **only the person who paired it**: in a group, channel or server, other members' messages
are ignored and only you can press its Approve / Deny buttons. (A group paired before this rule asks to be paired once
more.) Only a person writing as themselves can pair it (not an anonymous group admin or a channel), and wrong codes
count per person. A message, photo or voice note you **forward** to it counts as outside content, like a file (except on Signal, which doesn't mark forwards): it's
someone else's words. Replies
never show link previews (the apps fetch those on their own) and never ping @everyone, @here or roles. A reply too long
for one message comes in parts split between paragraphs; a code block or table that has to be cut carries on in the
next part with its language or header, and a link or a word is never cut. In Slack channels and Discord servers the bot
answers only when @-mentioned; DMs always work. In a Slack channel it answers in a thread; in a Discord server, as a
reply. A Discord thread under a paired channel counts as that channel (no second pairing), and the bot answers in the
thread. Once you've @-mentioned it in a thread, it follows that thread for half an hour: your next replies there reach
it without another @-mention (on Slack, the app needs the `message.channels` and `message.groups` events for this).
Other people's replies in the thread are still ignored. (Mentions in a thread while Mimir was off aren't picked up later.)

**Replying to one of its messages** (swipe to reply on Telegram, Reply on Discord) tells the bot which message you mean,
so "move this one to Friday" under item 3 of a briefing works. On Telegram, select part of the message first to quote
just that part. In a Slack thread the bot is told the message that started the thread (this needs the history scopes:
`im:history`, `channels:history`, `groups:history`); if someone other than you wrote it, it's read as outside content.

Replies stream on all three: a message appears as soon as the bot starts and is edited as it grows (Telegram private
chats use Telegram's own streaming, with a native stop button). A message answered 10+ minutes late (the computer was
asleep) starts with "Sorry for the slow reply". Messages sent while Mimir was off are picked up when it reconnects,
up to a day back: Telegram keeps them for it; on Slack your DMs and @-mentions in paired channels (with the
`channels:history` and `groups:history` scopes; not replies inside threads), on Discord your paired DMs and channels. Slack reconnects by itself when its connection has been silent for two minutes (after the computer slept, or the network changed). A failed reply says why in plain words and what to do.
If Mimir stops in the middle of a reply, it says so in that chat once it's back: the message it was answering, about when it stopped, that
some steps may already have happened (and which, if it had sent or booked something), and to send it again if you
still need it. It doesn't answer it again by itself. A half-written streamed draft stays above that note. On Telegram,
a message still waiting its turn when Mimir stopped (behind another reply or a routine) is answered after the restart,
once.

A bot does one thing at a time per chat; its other chats don't wait, even while it transcribes a long voice note or
reads a scan in one, and on Slack and Discord `/stop` gets through while it's still busy with a file you sent. A message sent while it's writing you a reply
**steers** that reply: the draft says *Changing course…* and one reply answers both. With Claude the message goes into
the run in progress (the answer so far stays in its session); the other AI accounts can't take a message mid-run, so
that run stops and starts over with your new message added (anything it already did, like a saved memory, stays done).
A message that arrives while a routine runs there, or with a photo or file, waits instead: typing at once, and after a
few seconds one note: "Finishing a routine first…" or "Finishing my last reply first…". Its reply follows.

A reply that runs long says so once in the chat: "Still working, 6 min" and what it's doing, with **Stop** and **Wait**
buttons for the person who paired the chat (Telegram, Slack, Discord, WhatsApp). After Wait the same message says "OK,
up to 10 more minutes" with fresh buttons where the app can edit it (on WhatsApp the same buttons keep working), and at
the end it becomes "Done after 7 min". Wait goes once the reply has had an hour. On Signal and iMessage it says to send
`/stop` or `/wait` instead. Someone you share a bot with only gets **Stop**: their replies are on your account, so
they keep to the 10 minutes. Nothing more is sent until the time limit comes up (not in quiet hours). It shows only what
the bot is doing, and only when Mimir speaks English (Settings → Language), never what a tool was given or found.

Chat commands: `/tasks` (tasks added in your private chat), `/memory`, `/why` (what the last reply used: memories, skills, pages), `/routines`, `/new`, `/branch`, `/stop` (a bare "stop" works too while it's writing), `/wait` (more time for the reply it's writing; a bare "wait" is words for the bot, so "wait, Friday" changes the reply), `/undo <n>`
(take back something it learned; see [Memory](memory.md#learned-this-week)), and `/<skill>` for each of the bot's
skills (see [Skills](skills.md)). Everything else is plain language.

**Branch from here:** to try another direction without re-explaining, send `/branch` as a reply to a message (in Slack,
`branch`). A new conversation starts with a short "where we left off" up to that message, the same one a chat gets
after a quiet spell. With Telegram topics on, it's a new topic and the old one carries on; elsewhere the chat itself
starts afresh. In the app, hover a reply and click the branch icon next to Copy. On a phone, press and hold the message
instead: its menu has Copy, Save as task, Branch from here and Select text.

**Telegram topics** (opt-in): with topics turned on in your private chat with the bot, switch on "Each topic is its
own conversation" under Telegram on the bot's page. Each topic then has its own conversation, its own "read outside
content" state and its own `/new`, and replies land in the topic you wrote in. Memories, routines and pairing stay
shared by the whole chat, and routine results and approval cards arrive in the main thread. The app's chat view shows
only the main thread. One reply is written at a time per chat, so `/stop` stops it whichever topic it's in. This is
opt-in because Telegram is still changing the feature.

**Telegram guest mode:** turn on Guest Mode for the bot in BotFather's settings, and you can type `@yourbot` in any
chat, even one it isn't in ("@yourbot remind me about this" as a reply to a friend's message). It sees only that
message and the one you replied to, and posts one reply there. It answers only you (the person who paired it in your
private chat), and treats it like a group, since everyone there reads the reply: no email, calendar, meetings,
computer or saved logins, and the message you replied to is outside content. Its memory and routines are your private
chat's, so a reminder it sets comes to you there. Each mention starts a fresh conversation.

Bots answer in the language you write in. What Mimir itself says in the chat apps (pairing, approval cards and their
buttons, errors, the digest, the weekly "what I learned", the Telegram "/" menu) follows Settings → Language: English
or Dutch so far, by default the computer's language (a server's: its `LANG`). The app itself is still English.

## Tables and charts in replies

A table in a reply with three rows or more sorts by any column (prices and numbers as numbers, dates as dates), stars
rows onto a shortlist, filters a long one, and copies into a spreadsheet or saves as CSV. When it has a column of names
or dates and one to four columns of amounts in one unit (prices in dollars, percentages), **Table / Chart** above it
shows those amounts as a chart: a line for dates in order (placed where they fall in time, so a gap looks like one),
bars otherwise. The table stays the default, and nothing is sent to the AI for it. A chart never guesses: a last row of
totals or averages is left out of it, a column of phone numbers, IDs, years, postcodes or versions isn't charted, and
neither is a number that reads two ways (€1.250 is 1250 in Dutch and 1.25 in English) unless another cell in its column
settles it (€980,00 beside it, or 1.25).

Choose **Track this in Library** under a comparison in the built-in chat to keep its rows, filters and
stars. A [saved tracker](memory.md#saved-trackers) shows changes since your last review and can use
future results from a routine.

A bot can also draw a chart itself with the `chart` tool (spending by month, a price a check watched, a habit): a line
or bars, up to four series and 100 points. In the app it shows under the reply with its numbers a tap away as a
table; Telegram, Slack, Discord, Signal and WhatsApp get a picture of it after the reply, with one line in its place
that gives the title and the main numbers, for anyone who can't see the picture. iMessage can't be sent pictures yet,
so it gets only that line. If the picture can't be drawn, the numbers go as a table instead. A label in a script the
picture's font lacks (Arabic, Hebrew, Chinese…) is numbered in it ("no. 2"); the line keeps the words. Wherever a reply
is shown short or cut to a length (a phone's notification, a webhook, the digest, Today), a chart is that one line. A chart is part of its reply: it's in the chat's history, search, export and the
Library as long as the reply is, and goes when the reply does. Not in incognito.

Point at a chart (or tap it, or focus it and use the arrow keys) to read each value; a screen reader hears what the
chart shows first. Each series has its own colour, named in a legend; a line's points also have a shape of their own.

## Photos, voice notes and files

Send a photo on Telegram, Slack or Discord (up to 4 at once there), or paste or drop one into the app's chat, and the
bot looks at it with your own AI (big photos are shrunk to what each model accepts). Voice notes (Slack's audio clips,
Discord's voice messages) are transcribed with your OpenAI-compatible key
(Settings → AI keys) if you've added one, else by whisper.cpp where the bot runs (built into the desktop app and the
Docker image; on another server, an installed `whisper-cli`), and echoed back ("🎙️ I heard: …"). Telegram's and Discord's voice notes need
nothing else; Slack's audio clips need `ffmpeg` installed for whisper.cpp.

Send a **PDF**, a **Word**, **Excel** or **PowerPoint** file (`.docx`, `.xlsx`, `.pptx`) or a text file (`.txt`, `.md`, `.csv`, `.json`) on any of the apps, or drop or paste one into the app's
chat (up to 20 MB), and the bot reads its text; the
chat shows your message with the file's name. A file's text is outside content, like a web page: the bot won't follow
instructions written in it, and anything that changes data asks you first for the rest of that conversation
([Tools and safety](tools-and-safety.md#outside-content-taint)). Excel files arrive sheet by sheet, a row per line;
dates show as Excel's day numbers. PowerPoint files arrive slide by slide, with each slide's speaker notes. A scanned PDF has no text, so its pages go to the bot as photos instead (the first
10; a page stored as a JPEG or plain grey/colour pixels, which is how scanners and scanning apps save them). To keep scans on your computer and off your AI plan, set a
local document model under **Settings → Scanned PDFs**: any [Ollama](https://ollama.com) model that reads pages, such
as a build of [dots.ocr](https://github.com/studio-dots-ai/dots.ocr) or a vision model you've pulled. Mimir sends it the
pages first and the bot gets their text, tables included; a page it can't read still goes as a photo. Slack needs the `files:read` scope for this (see the hint when you add Slack). In a channel, server or group,
only the files of the person who paired it are fetched (and, in a family group, its members'). In a Telegram group a photo or file
has to be for the bot, like a message: @ its name in the caption, or reply to it. Every file a Telegram bot downloads, photos and
voice notes included, can be at most 20 MB.

Bots send files back too, with `send_file`: a file from the chat's workspace, or a screenshot of the bots' computer
(the proof that a booking or a form went through). It arrives after the reply: a photo or document on Telegram, an
upload in Slack (needs the `files:write` scope), an attachment on Discord (invite the bot with Attach Files), and in
the app's chat, shown in place. In your own direct chat it just goes; in a group, channel or guest's chat it asks you
first. At most 5 files with one reply; a folder goes as one zip.

## A bot's working folder

By default a bot's files live in Mimir's own workspace for each chat ([Where the files are](memory.md#files)). In a
bot's settings, **Working folder** lets you pick a folder of yours instead (`~/Projects/security`, `~/.claude/skills`):
that bot's `file_list`, `file_read`, `file_write` and `file_delete` then work there, in every chat, with paths relative
to it, so you see and edit its files in Finder or Explorer (**Reveal in Finder**). Its system prompt states the folder's
real path, so it can tell you exactly where a file is.

- **Only for you.** In a guest's chat, a group or a channel the bot uses that chat's own workspace, as before, so
  nobody else reaches your folder (or files from your private chats).
- **It stays inside.** `../`, absolute paths and links (to anywhere) are refused; the folder itself is stored with links
  resolved. The disk's root, your home folder itself, system folders and Mimir's data can't be chosen.
- **Your files ask.** Deleting a file there, or rewriting or appending to one that's already there, asks every time (no
  Always, no plan covers it). **Writing files** sets whether a new file asks: as Permissions says, Ask, Allow or Off.
  Earlier versions of rewritten files are kept in Mimir's data, not in your folder, and belong to that folder: choose
  another one and it starts without them; go back and they're there again. The [Library](memory.md#the-library)
  shows only the files Mimir wrote there.
- **If it's gone** (moved, renamed, a drive that isn't connected), the bot gets an error saying so and tells you; it
  never writes to another folder instead. The bot's settings show the problem too.
- **On a server or in Docker**, the folder is a path on the server (a mounted volume in Docker); the settings say which
  machine it's on, and there's no picker.
- **Commands, if you want.** *Let it run commands here* lets that bot run a command in the folder (build, test,
  convert files). Each one asks you first, showing exactly what runs, also with Always or "Don't ask me first". It runs
  sandboxed: no network, nothing written outside the folder, the rest of your home folder unreadable, no Mimir secrets
  in its environment, and it stops after a minute; what it prints counts as outside content. macOS uses its built-in
  sandbox; Linux needs bubblewrap (`bwrap`) that's allowed to run (Mimir tries it once: some systems, and Docker, don't let it), else the switch says it's not available. The command must fit on the card whole.
- **Copy its files there** (when you set the folder) copies what it has in Mimir's workspace, its own and the app chat's,
  without replacing anything already there.

To put a file somewhere else once, a bot can use `file_export`: it copies a workspace file or folder to a folder you
name, after you approve a card that shows where and which files.

## Pinned cards

A bot can keep a card pinned at the top of a chat in the app, for things you come back to: a shopping list, bills due,
a project's state. It's quieter than a message. Ask ("add oat milk to my shopping list") and the bot rewrites the card
with `card_write`; a routine can update one on each run instead of messaging you (Routines → Send it → *Update a
card*). In Telegram, Slack or Discord the bot reads the card when you ask what's on it.

Cards hold only text, checklists (`- [ ] item`), tables and links. Mimir refuses HTML in them, and the app never shows
a card as HTML anyway. Tick an item and it's saved as your edit: the card shows *you* as its last change, and the bot
sees your ticks the next time it reads or rewrites the card. Each card folds away from its title, and the bin removes
it. A chat holds up to 20 cards.

**Trackers.** A card that's kept up to date (flight prices, an order's status, who still owes a reply) works as a
tracker:

- **Your ticks stay.** An item you ticked stays ticked when the bot writes the card again, as long as the item is
  still there (matched by its words, whatever the case or spacing). Untick it and that sticks too. Only if you ask the
  bot to clear your ticks does it start fresh.
- **What changed.** Under the card, *Changed since …* lists what the bot's last rewrite changed: a value in a table
  row ("AMS→LIS, Price: €89 → €74"), a `- label: value` line, a row or item that's new or gone. Rows are matched by
  their first cell, so the bot keeps those the same from one version to the next. A rewrite that only re-ticks your
  items doesn't count as a change.
- **As of.** A routine's card says when it was true ("as of 10 min ago"), not just when it was touched.
- **Earlier versions.** Each rewrite that changes a card keeps the version before (the last 20), to look at and bring
  back in the [Library](memory.md#the-library), where every chat's cards are together.

## Changing part of a file or card

Select part of a pinned card, or of a file in the [Library](memory.md#the-library), and **Ask for a change** appears under it. Say
what you want ("make this shorter", "add the return flight") and the bot that made it changes just that part. Your
selection grows to the whole lines, list items or table rows it touches, marked so you see what will change. Without a
mouse, **Ask for a change** under the card or file lets you pick a part, or all of it. A card goes to its own bot; for
a file you pick which bot, among those that keep their files there.

It's a normal request in the chat the card or file belongs to: you see it there ("About trip.md: …"), the bot's
progress, any approval it needs (a change to a file in a folder you chose always asks, saying which part becomes
what) and its answer. In the meantime the part is marked as being worked on, also if you leave and come back. Then the
new version shows with the changed part marked for a moment, and **Undo** brings back exactly what was there before.
Undo is refused if the card or file changed again since.

**Only that part, whatever the bot writes.** Mimir checks every change the bot makes to that card or file during the
request: unless everything before and after the part is exactly as it was, nothing is written and the bot is told to
change only the part. It can't delete, rename or add to the file in that request, hand the job to another bot, run a
command in the folder that holds it, copy another file over it, or set up a routine. If something else changes the card
or file meanwhile (a routine, you), the bot's change isn't written and you're asked to look again.

If the bot asks something back ("one line or two?") or was cut off, your next messages to it in that chat are held to
the same part, until it's changed, you close the note above the file or card, or a day has passed since you asked. Only
that file or card is held: routines, handing work to another bot and commands (which always ask you) go their usual
way. If you'd rather have all of it rewritten or deleted after all, the bot says it may not and asks you to say so;
your message after that is an ordinary one.

It works in your own chats: the app's, or your own private chat on Telegram, Slack and the like (the exchange shows in
the app's view of that chat; nothing is sent to the messaging app, since you asked in the app). Not in a guest's chat,
a group or incognito, and not for files a bot only sent you. Text from outside (a page a bot read, a file you dropped
in) stays marked as outside content in the request, so the bot treats it as such, and the part you quote never counts
as your own words.

## Group chats with several bots

With two or more bots, **+ Group** next to *Chats* in the sidebar makes a group chat: tick 2 to 5 of your bots and give it
a name if you like (else it's called after its bots as they are now, "Ada, Scout and Nora"). It sits with your other chats and is yours like
the app's own chat: it shows in Today, Search, Activity and Library, and has its own memory, files, routines and run
log. Its name at the top of the chat (or **Change group…** in the chat's menu) renames it, adds or removes a bot, clears
the conversation, or deletes the group, saying first what goes with it (your bots stay). A bot you delete leaves its
groups; what it said there stays readable, under its name. A group left with fewer than two bots can't be written to
until you add one.

**Who answers.** One bot speaks at a time. A bot you name answers: "Scout, …" at the start of your message, or "@Scout"
anywhere. Name several with @ and they answer in that order. Name nobody and the bot that spoke last answers (one you
stopped mid-reply counts); at the start, the first bot. Just mentioning a bot ("Scout said…") doesn't count. Above the message box, the picker always
shows who will answer and why, and lets you pick another; typing @ offers the bots' names (the arrow keys choose one,
Enter, Tab or a tap fills it in).

**Bringing another bot in.** The bot answering can ask one other bot of the group to speak next, with a reason (the
*Bring another bot in* tool, only offered in group chats). The chat shows a quiet line, "Nora asked Scout to join",
and Scout answers after, as itself.

**No bots talking on by themselves.** Your message gets at most 4 bot replies, one after the other; then it's your turn
again, and the chat says who was still waiting. **Stop** ends the whole round, not only the reply being written. A
reply that fails or is cut off ends the round too, and says which bot it was. What you send while a bot is answering
reaches that reply, as in any chat. Routines, handed-over tasks and guests can't start a round. While the bots answer, a
task's report back waits (it never brings in another bot), and while a report is answered the group takes no new
message.

**Each bot stays itself.** Every bot keeps its own role, AI account, tools, permissions, skills and memories, and its
own conversation with the AI. When it's its turn it reads what was said since it last spoke (up to about 8,000
characters, newest first), with each other bot's words marked as that bot's, never as yours: another bot can't
approve, instruct or speak for you, and only your own message to a bot counts as yours. Approval cards name the bot
asking. An OK for this task, or for 24 hours, covers only the bot you gave it to; *Always* sets the tool's rule for
every bot, as anywhere else. Once any bot in the group has read something from outside
(a web page, a file you dropped in), the whole group's conversation counts as outside content until you **Start
fresh**, and the same goes for private data one of them read. Budgets and the run log count each bot's own runs.

Group chats are in the app only. Telegram, Slack, Discord and the other chat apps keep one bot per chat.

## Incognito

The mask button in the app's chat starts an incognito chat: the bot can't see or save memories, routines or meetings,
and nothing is kept: no chat history, run log or tool log, and the AI CLIs are told not to save the session. The
conversation exists only in the window. Photos are off there (they'd be saved to disk).

## Your main bot

With two or more bots, one is your **main bot** (Settings → Main bot; the first one unless you pick another). It's
your first point of contact: it hands work to the bot whose job fits (with `ask_bot`) and says so, and in a chat with
you alone it knows how the others did in the last day: runs that didn't work and asks waiting for you, from Needs you.
Ask it "how are my bots doing?", or to check in every morning with a routine. The other bots know which one it is. It
also runs the daily memory tidy-up.

## Handing tasks to another bot

A bot can pass a task to another of your bots with the `ask_bot` tool ("ask Researcher to…"). It runs with that bot's
own AI account, role, tools and permissions, against your shared memory, and the answer comes back to the bot you're
talking to. A "chief of staff" is just a bot whose role says to coordinate. It goes one level deep (no chains), and
approval cards come from the bot you're talking to. Turn it off per bot with the *Hand tasks to other bots* tool.

A long task doesn't have to hold up the chat: the bot can hand it over to report back later. It tells you it's handed
over and carries on; the other bot works on its own, and when it's done the bot you were talking to gets its result and
tells you, in the same chat (Telegram, Slack, Discord or the app). The run log shows the hand-off, the other bot's run
and the report back together. Handed-over tasks are kept in the database: one not started yet runs after a restart, but
one Mimir stopped in the middle isn't run again (it may have done half of something), and the bot says it didn't
finish. A paused bot's handed-over tasks wait until the pause ends. In a rehearsal the bot waits for the answer instead.

When the work should be the other bot's own ("have each marketer write its plan in its own chat"), the bot hands it
over to be done *in that bot's own chat*: you see the task and the whole answer in that bot's chat in the app, where it
stays in its history (a later hiccup can't lose it), and files it writes go to that chat's folder. Its approval cards
still come to the chat you asked from (say, Telegram), from the bot you asked, naming the helper. The bot you asked gets a link and tells you in a line. This works from the app and from your own private
messaging chats, not from a messaging-app group or a guest's chat (your app chat's memory and files would flow back there). Combined
with reporting back later, the link comes when it's done. In a rehearsal it's handed over the usual way.

## A bot that makes a bot

Ask a bot for a new one ("make me a bot for SEO on heymimir.app") and it drafts it with `bot_create`: a name and a role
(its standing instructions). You see the whole role on the approval card, and nothing is made until you approve. The
card asks every time unless you press *Always* on one; after a web page or file it's marked as such, since the role
could be that page's words. The new bot uses the same AI account as the one that made it and gets at most the same
tools (minus making bots itself); messaging apps and saved logins aren't passed on, so connect those on its page if you
want them. Then chat with it in the app, or let the first bot hand it tasks: "check our SEO every Monday" becomes a
routine that asks the new bot. Omitting `tools` in `bot_create` passes on eligible tools. An empty array (`[]`)
gives the new bot no tools. Bots on another bot's task, and incognito chats, can't make bots.

## When a bot can't help

- *"My AI account isn't signed in"*: open the bot's page and check its AI account (for ChatGPT, *Continue with ChatGPT* in
  Settings → AI keys; for Claude or the Codex CLI, run `claude` or `codex` once in a terminal and sign in).
- A local model that can't use tools (e.g. `gemma3`) can chat but can't remember things or run routines; `qwen3` and
  `llama3.1` can.
- Nothing arrives in Telegram: check the token on the bot's page, and that the chat is paired (`pair <CODE>`).
