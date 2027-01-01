# Changelog

What changed for people using Mimir. The newest release is at the top; "Unreleased" is what the next one brings.

## 0.9.1

- When new lines arrive during a meeting, choose **Refresh last 2 minutes** to update the excerpt without
  losing your question or changing bots. The preview stays fixed until you refresh. Review the new lines
  before choosing **Ask about excerpt**.

## 0.9.0

Plan your week in Today, share a task with a team of bots, and track a shortlist as prices change.
Check what a routine can do before it runs, choose the tools each bot can use, and set a monthly budget.

### Working in more than one window
- Mimir checks that a routine is still the one you reviewed before saving, pausing, resuming or deleting it.
  If another window changed or replaced it, review the latest version first. Delete now shows the name and schedule.

### Planning the next seven days
- Open **Today → Upcoming** to see deadlines, reminders and the next run of each routine by day. Filter the list to find just one kind of item.
- Move a reminder or skip a run from the agenda. Dates follow your device’s time zone.

### Skipping a scheduled run
- Choose **Skip** in **Today** or **⋯ → Skip next run…** in **Routines**. Review the date to skip and the date the routine resumes.
- Editing the prompt or pausing and resuming the routine keeps your skip. Choosing a different schedule starts fresh.

### Moving reminders
- Move a one-time reminder from **Today** or **Routines**. Add an hour, a day or a week to its scheduled time, or pick a new time on your device.
- Moving a reminder keeps its bot, message and delivery settings. Paused reminders stay paused.

### Picking days for routines
- Choose several days for a routine or use the Weekends preset. Review the next three runs before saving.
- The editor and routine list now show numeric weekdays as the scheduler runs them. Existing schedules stay in place.
  If you used `1-5` for Monday through Friday, select **Weekdays** to move the routine from Sunday–Thursday.

### Choosing tools for a bot
- Turning off the last tool now leaves every Mimir tool off. Saving, duplicating or importing the bot keeps that choice.
- Search a bot’s tools, review just the selected ones and choose individual actions on a tool server.
  You can opt back into all current and future tools explicitly.
- A bot created with an empty tool list now gets no tools, including when its parent has none to pass on.

### Reviewing permission changes
- **Settings → Permissions** shows which tools would gain or lose access before you choose **Allow all**
  or **Back to defaults**. You can review the full list even when Settings is filtered.
- Mimir saves the changes together. If the proposed changes no longer match, it asks you to review again.

### Finding saved comparisons
- Press **Ctrl+K** (**⌘K** on Mac) or tap the magnifier and type a tracker’s title to open it in Library.
  Search results show pending and starred counts. Tracker rows and private notes stay out of these results.
- Choose **Review tracker changes** to see every tracker awaiting review, including ones hidden from Today.

### Reviewing tracker updates
- **Today → Tracker updates** opens the changes since your last review. Choose all changes, starred rows only
  or off for each tracker. Refresh schedules and notifications stay the same.
- **Library → Trackers** can show only trackers with changes. Starred rows come first in the change list.

### Meeting bookmarks and questions
- **Mark this moment** saves a private timestamp during a call. Reopen it later to review the preceding two minutes.
- On desktop, select transcript lines and check the receiving AI account before asking a question. Answers quote a
  timestamped line or say when the excerpt lacks evidence. Asking never starts a follow-up.

### Saved comparisons
- Choose **Track this in Library** under a comparison table in the built-in chat. Keep your shortlist,
  filter, sort and private notes. See what changed across all rows since your last review.
- Update the tracker from a new reply or schedule a refresh after checking access and expected AI usage.
  A failed check leaves the last good snapshot visible.

### Checking routine access
- **Check access** in the editor or a saved routine’s **⋯** menu shows what the bot can read, what
  would need approval and what is blocked. Try an example website or recipient without contacting it.
- **Rehearse with real inputs** is a separate step that reads real sources and can use AI tokens.

### Choosing what to share
- **Attach source** adds one reviewed passage to a project request. Start in Team, on an assigned task or
  with **Use in project** in the Library. A changed source needs another review before sending.
- On phones, editing a pinned card keeps your message draft out of the way. **Show original** reveals
  the exact text. Cancel returns you to your draft.
- Today shows what accepting a suggestion would do. Open **Why?** for the reason and supporting details.

### Following up
- **Prepare request** on a saved project task lets you review what the assignee will see, then ask for an answer.
  The answer stays with the task and in Team. You decide when the task is done.
- **See result** in Today and Inbox opens saved work when delivery fails. Failed runs can show a confirmed change
  so you can check the steps before repeating anything.
- **Send after reply** queues one editable text message in a private app chat. Enter still changes the current
  reply. Stopping the reply pauses the queued message.

### A calmer app
- **Today is one list.** What needs you, what's on today and what finished, each thing once. Switch to **This week** for
  the recap. Each section's ⋯ menu says whether you want more or less of it, and **Customize** brings hidden sections back.
- **Approvals show in the chat that asked,** under the messages instead of over them. Anything waiting elsewhere is one
  line at the top; press **Review** to see it.
- **Email requests read like emails:** From, To, Cc, Subject and the text with its line breaks.
- **Inbox, Tasks and Settings are full pages,** not pop-ups. A chat's memory, skills, routines and activity open beside
  the chat, so you can keep writing.
- **Following moved to Tasks,** with goals, quiet checks and watches, and what finished lately. Inbox only holds what
  needs you.
- **A goal is pinned only in its own bot's chat.**
- **Activity says what was asked and what came of it.** Mimir's own housekeeping stays hidden until you ask for it.
- **Easier on a phone.** Buttons are big enough to tap, a long press on a message opens its menu, typing no longer zooms
  the page on an iPhone, and Settings fits the screen.

### Find anything
- **One box finds everything.** Ctrl+K (⌘K on a Mac), or the magnifier on a phone, now searches your messages, tasks,
  memories, files, cards, meetings, routines and projects, and opens each one right where it is. Guests' chats, family
  groups and incognito chats stay out of it.
- **The same box does things.** Try "new task call the bank", "pause Scout", "run the morning brief" or "ask Scout …". It
  shows what will happen first, and a message to a bot waits for you to send it.
- **The Library** has every bot's files, pinned cards and sent files in one place. Files and cards keep their last 20
  versions: see what changed, and bring one back. Memory's files are there now.
- **Keep in Library** under a bot's reply saves it as a file.
- **Ask for a change to just one part.** Select some text in a file or a card, say what should change, and the bot
  rewrites only that part. **Undo** puts it back.
- **Searching your memories no longer counts as a bot using them.**

### Away from your desk
- **Choose what your phone tells you.** On each device, pick approvals, failures and finished work. Any routine can always
  tell you, or never. Notifications only say that something happened until you turn on **Show details**, and they are
  encrypted for that device.
- **Allow or Deny from the notification,** on phones and browsers that show buttons. Allow appears only when details are
  on and the whole request fits, which today means adding an event to your own calendar. Anything else opens in Mimir.
- **Fewer buzzes.** While you're using Mimir, your phone waits up to a minute. More than three things at once arrive as
  one summary, and so does what finished or failed in your quiet hours, afterwards. A request you answer elsewhere
  leaves the phone the next time Mimir notifies it or you open Mimir there.
- **Dictate in the browser and on your phone.** Tap the microphone and speak; the words go in the box, ready to edit.
  Mimir asks first if your voice would leave your server, and never keeps the recording. The Docker image can now
  transcribe on its own, without a key.
- **Read aloud** on a bot's reply uses your device's own voices.
- **Long replies say they're still going,** in the app and in chat apps: "Still working, 6 min", with **Stop** and
  **Wait**. Each Wait gives 10 more minutes, up to an hour. In a chat app, `/wait` does the same.
- **A reply that gets stuck stops by itself** when nothing has happened for 5 minutes, or the time you choose in
  Settings → Limits. It never does while waiting for your answer, while the AI is still thinking or while a tool is
  running. A reply Mimir stops says why, and keeps what it wrote.
- **Bots can add events to Google Calendar,** if you allow it when you sign in. Each event asks you first and invites no
  one. Settings shows which calendar new events go to.
- **A quick "Yes" is heard.** One spoken word is no longer taken for silence, in dictation and in voice notes.

### More control
- **Never rules, in your own words.** Settings → Permissions → **Never or ask first**: type "never email anyone outside
  acme.com" and Mimir shows the exact check it will run, and what it can't see, before you keep it. Rules can be about who
  gets an email or message, websites, folders and files, words or an account number that must not leave, and amounts in a
  connected tool. They hold over Always, plans, "Don't ask me first" and a request that was already waiting.
- **What a rule changes elsewhere.** With a rule about websites, ChatGPT's and Grok's own web search is off; with one about
  words, Claude's and Codex's too. A saved "never" rule for a folder now stops anything being written there, not only copies.
- **Monthly budgets** for all bots, one bot or one routine: in dollars where the account reports prices, in tokens
  otherwise. You hear at 50, 75 and 90%. At the budget, background work waits until the 1st, and Needs you asks whether to
  go on, raise it or wait. Your own messages are still answered; people you share a bot with, and programs using the chat
  API, wait.
- **Settings → Usage shows this month** by bot, routine, account and app. Deleting a bot or clearing history doesn't lower
  it. Routines and rehearsals say about how much they use in a month.
- **Routines nobody reads.** After 30 days without a sign that you read any of a routine's results, Needs you asks once:
  Keep, Pause or Move to digest. Nothing changes by itself. Each routine shows how many of its last results you read. This
  stays on your computer. Slack can count replies, taps and reactions too if you add `reactions:read` and subscribe to
  `reaction_added` in your Slack app.
- **ChatGPT plans** now save your choice of a lighter model for routines, rehearsals, chat titles and the “So far”
  line. Your replies still use the bot's own model.

### Richer answers
- **See numbers as a chart.** A table with amounts in a reply has a **Table / Chart** switch. When it isn't clear whether
  1.250 means a thousand or one and a quarter, Mimir offers no chart rather than a wrong one, and sorting reads such
  columns better too.
- **Bots can draw charts,** say of spending by month or a price a check watched. In the app the numbers are one tap away;
  Telegram, Slack, Discord, Signal and WhatsApp get a picture with a line of the main numbers.
- **Group chats with your bots.** Press **+ Group** next to Chats and pick two to five. Start with a bot's name, or type @ and
  pick one, to choose who answers; otherwise the one that spoke last does. A bot can ask another to join. Each message gets
  at most four replies, one at a time, and Stop ends the round. Each bot keeps its own role, tools and approvals.

### Reliability and safety
- **A reply cut off by a restart says so.** If Mimir stops in the middle of a reply (a crash, a quit, an update), your
  message stays in the chat with a note naming anything it had already done. It isn't run again on its own. In the app,
  **Try again** sends it again. On Telegram, a message still waiting its turn is answered after the restart, once.
- **Approvals reach you.** When a card's buttons can't be sent, Mimir tries a few times, then sends a plain message
  asking you to answer in the app. The copy in your decisions chat is tried again too.
- **Routines that keep failing speak up.** They show as one item in Needs you, with a suggested fix after three
  failures in a row, and pause after ten until you press **Resume**. Waiting for a usage limit no longer uses up the
  retries, and a reminder due during a pause runs afterwards without showing as missed.
- **Webhooks out are honest.** A redirect no longer counts as delivered, and nothing goes out unsigned when the signing
  secret can't be read.
- **Skills remember where they came from.** One taught, imported or saved after reading a web page says "Made from
  outside content", as does every later version of it, and a bot that reads it is as careful as after a web page.
  Adding a library skill for all bots keeps a bot's own skill of the same name.
- **One busy chat doesn't hold up the others.** On Slack and Discord, a long voice note or scanned PDF only delays its
  own chat, and `/stop` gets through meanwhile. Slack reconnects by itself after two silent minutes, and a stranger's
  @-mention no longer changes whom a reply is addressed to.
- **WhatsApp says what didn't arrive.** A message it reports as undelivered shows as not sent in Runs. The 24-hour
  window is remembered over a restart, messages sent while the bot connects arrive when Meta retries, and files over
  20 MB are refused.
- **Bots don't repeat your secrets.** API keys, tokens, app passwords, private keys and your saved logins show as
  "•••• (a secret, not shown)" in replies, everywhere they go, and the run log says something was hidden.
- **Errors and logs keep addresses to themselves.** Your private calendar link, a tool server's or webhook's key and
  chat apps' file links no longer appear in them. The pairing code isn't logged either: only `mimir serve` prints one,
  at startup, so restart it for another.
- **A photo stays with its message.** A bot on Claude Code can open the photos you just sent, not other chats' photos.
- **Corrections and `/skill` commands work as replies.** Quoting a message no longer hides what you wrote.
- **Quiet checks notice a score.** `1:0` becoming `2:0` no longer reads as a time of day, and one very long line no longer
  hides the rest of a page. (A score written like a time, such as `3:16`, still does.)
- **Email-started routines don't watch a page too.** Doing both made them miss mail. An older one that does runs on its
  email.
- **Long replies stay readable in chat apps.** Slack, Discord and WhatsApp split them between paragraphs; a code block,
  table or link is no longer cut in the middle.
- **Grok's limits are understood.** A Grok bot at its weekly limit or out of credits waits or uses its fallback account,
  and an ended sign-in says to sign in again in Mimir.
- **A bot file can't speak for you.** You see the bot's whole role before adding it. One that tells the bot to save
  memories, set up routines, contact people or keep things from you is flagged, and what that bot changes asks you first
  until you press **Keep this role** or change it. Imports from other agents skip linked files and hide keys from the AI.
- **Bring back works, and lasts.** A retired or removed skill can come back for 180 days from when it left, and isn't
  offered for retiring again for 60 days. A fix for a skill you've retired no longer brings it back unasked.
- **Skills learn from the right runs.** A run that followed a skill isn't learned as a new one, rehearsals don't count,
  and a skill keeps its use count when it gets a new version. A fix held up by a waiting card comes once you've decided it.
- **Showing a bot a task leaves no pictures behind.** Screenshots go even when something fails, and **Try again** keeps
  your steps for an hour, so you don't have to show it twice.

### Personalization and integrations
- **About you** groups preferences, people, facts and commitments. Search by date and inspect why a memory matched.
- **Compare results** by sorting a table, filtering rows and starring a shortlist. Copy or save visible rows as CSV.
- **Connect accounts** with Google sign-in for Gmail and separate Google Calendar and Outlook sign-ins.
- **Install Mimir on your phone** and turn on notifications from your server.
- **Preview your first task** and rehearse it with sample data before choosing whether to start it.

### Tasks and projects
- **Keep commitments in Tasks.** Save a reply, meeting promise or email as a task. Add steps and dependencies,
  reschedule work and see approaching deadlines on Today. Use `/tasks` in a paired private chat.
- **Bring bots into a project.** Choose who can answer, keep notes private or share them explicitly, and hand a
  saved answer to another member. Each project keeps its own history and request budget.

### Today and navigation
- **Start on Today.** Open a request, a scheduled routine or the details of a recent reply from one page.
  Running now shows work in progress, including tasks handed to other bots. Stop a supported reply from its row.
- **Find what needs you.** Inbox separates decisions, problems and suggestions. On a phone, use More for
  settings and the chat’s other sections.
- **Make room for your work.** Pin a chat or bot, resize the sidebar or fold it to icons. Use the arrow keys
  to move between tabs.
- **Check a routine before saving.** The editor summarizes what will run, when and how you’ll hear about it.
  Advanced options and less-used settings fold away. Search still finds them.

### Permissions
- **Waiting approvals get checked again.** Changes to access, blocked tools and daily email limits still apply
  when a routine’s request runs later. Clearing history keeps the limit in place.
- **Review a batch before allowing it.** See the full actions and which requests need an individual answer,
  including saved logins, email and unusual routine activity. Always explains its scope for plans, repeated steps
  and reminders to other people.
- **Conversation privacy follows tool cards.** Interactive cards respect private and sensitive sources and check
  repeated actions. Asking before saving memories works after reading a web page too.
- **Check recipients before sending.** In Settings → Permissions → What would happen?, enter the To and Cc addresses
  together. Mimir shows which rule applies and updates the answer as you change rules.
- **Task access ends on pause.** Resuming requires fresh permission. Independent routines in the same chat cannot
  borrow a goal’s access or supply evidence that it’s done. Changing the chat owner or guest status clears temporary
  access and expires open requests.
- **Allow once stays the main button:** a card no longer moves Always up front after you've allowed the same thing a
  couple of times. *Allow for…* lists the longer answers that card can have, each saying who it covers and until when.
- **For this task, for 24 hours:** let one bot do one kind of thing in one chat without asking, until the chat's goal is
  done or paused, or for a day. Outside content still asks, other bots and chats still ask, and a task another bot
  handed over never uses it. Telegram, Slack and Discord cards get *Approve for this task* when the chat has a goal.
- **Active access:** Settings → Permissions starts with everything that lets a bot skip an ask (grants, tools and sites
  at Always, bots set to "Don't ask me first"), who it covers, how often it was used, and Revoke.
- **What would happen?** Pick a bot and an action, after outside content or not, and see whether it would go ahead, ask
  or be blocked, and why. Same checks as a real step; nothing runs.
- **No Always from a chat app on a guarded card:** a card that asked because the bot read outside content, a sensitive
  source or a request that didn't match yours no longer has an Always button in Telegram, Slack, Discord or the tray;
  the app, which asks you to confirm, still does. Every answer, wherever it comes from, is checked against what that
  card offers.
- **Ask less, not never:** the Needs you suggestion for something you allow often now offers a plain Allow (which still
  asks after outside content) and says that it's for every bot, instead of Always.

### Needs you
- **Following and Finished:** two tabs beside Needs you show every goal and watch your bots are on (who it's waiting on,
  the last thing done, what happens next, Pause for a watch) and what they finished in the last two weeks. The sidebar
  still counts only what needs you.
- **A goal's timeline:** what was done for it, in order: follow-ups, handed-over tasks, emails sent and files saved
  (from the run log), your answers to its asks, and what's booked next. From Following, or the clock on its card.

### Goals
- **Closed on what's about it:** a bot can only mark a goal done on an email or calendar entry that's about the goal
  (who it went to, what it said). An unrelated email or appointment in the same chat no longer counts.
- **Ready for your review:** when the done condition is something only others can make true (the refund is credited,
  they replied) or the result is a file or card for you to check, the goal waits for you, in the chat and in Needs you,
  with what the bot did. Its follow-ups keep checking until you say *It's done* or *Not yet*.
- **What stops, before it stops:** marking a goal done lists the follow-ups and routines that go with it first.

### Computer
- **In the chat:** while a bot uses the computer, its chat says so and where ("on playtomic.io"), with **Watch** and
  **Take over**; a bot waiting for another one says *Waiting for the computer*. Nothing to watch while it's signing in.

### Getting started
- **Start with a result:** the last onboarding step can show a sample of each job you picked (a briefing, an email
  triage, meeting prep), written by your AI account from a made-up day, before you connect your email or calendar.

### Routines
- **Rehearse with the trigger in context.** Check a meeting brief, queued event or quiet watch without consuming
  the event or changing what the watch has seen. Inbox watches require your own private chat.
- **Keep the right event on retry.** Meeting briefs remember the scheduled meeting. Pausing a routine keeps its
  queue, and a failed one-time event stays available to retry. Clock schedules handle daylight saving changes.
- **Plan a run without asking a bot.** Choose **Once** for a reminder or **Calendar event** to run before a meeting.
  Clock schedules show the next three times that fit before the end date.
- **Set alerts in the editor.** Add **Only tell me when** from the start or check a condition against past results
  when editing. Numeric previews include the boundary for “at most” and “at least”.
- **Save everything together.** An invalid watch or end date leaves the original routine untouched. New routines
  only start once the whole form is valid.
- **Why now?:** under each message a routine sent in the app: what started it, why it came right away, and how often it
  has written lately, with **Only when…**, **Move to digest** and **Pause** beside it.
- **Only when…:** one line of your own ("the price is below $80"); the routine stays silent when it doesn't hold. A rule
  with a number is tried against the routine's last 20 results first, so you see what would have come through.

### Skills
- **Try a fix before you accept it:** a fix card rehearses a past request (or one you type) with the skill as it is and
  with the fix, side by side. Nothing is sent or changed, and an unaccepted fix never drives a real run.
- **More leeway is flagged:** a fix or merge that adds "without asking"-style words or a new website says so, and that
  a skill can't change what the bot may do.

### Trackers
- **Your ticks stay:** an item you ticked on a pinned card stays ticked when the bot or a routine writes the card
  again, until you untick it or ask the bot to clear them.
- **What changed:** a card the bot rewrote lists what's different from its last version (a price in a table row, a
  status line, a row that's new or gone), and a routine's card says *as of* when.

### Meetings
- **What was promised, tracked:** under a meeting's notes, each action item and promise gets **Track mine** (a
  reminder for you), **Wait for them** (the bot checks in three days whether it was done and offers a nudge, without
  sending it) or **Ignore**. Kept with the meeting, so opening or summarising it again never makes a second reminder.

### Chat apps
- Approval cards now explain how to reply “yes” to allow once or “no” with a reason to deny.
- **"Yes" answers a card:** replying "yes", "ok", "go ahead", "ja" or "doe maar" (or just 👍) to an approval card allows
  it once, as its button does. Any other reply still says no, with your words as the reason.
- **Slack threads stay a conversation:** when a card is posted in a thread, only a reply to the card itself answers it.
  Other messages in that thread are ordinary chat.
- **No waiting behind a slow message:** photos, voice notes and files are downloaded and read without holding up other
  chats or a button tap (Telegram, Slack, Discord, Signal). In Telegram, a message sent right after a photo still comes
  after it. Slack and Discord answer taps within their 3-second limit
  even while an earlier message is still being handled, and Discord keeps its connection alive meanwhile.
- **Discord reconnects from a dead connection:** when Discord stops acknowledging the connection, Mimir reconnects
  instead of waiting on a socket that only looks open.
- **Rate limits are respected:** when Telegram or Discord says to slow down, Mimir waits as long as they ask (up to 30
  seconds) and tries once more, instead of sending the reply again in another format. Live replies in Telegram groups
  update every 3 seconds, within Telegram's limit for groups.
- **A long reply that fails part-way isn't repeated:** when part 3 of a reply fails, the next try sends part 3 onwards,
  not the whole reply again. A reply that may have gone (a timeout, a server error) is no longer sent again at once as
  plain text.
- **No double answers after a restart, and nothing dropped:** Telegram resends the last messages after Mimir restarts;
  ones already taken are skipped. A message Mimir had taken but not handled yet (a photo still downloading, or a text
  waiting behind it) is kept and handled after the restart.

## 0.8.0

### The app
- **The chat in the middle:** a new layout. The sidebar lists your bots, then your chats, with search (⌘K jumps to a
  bot, a chat or a place) and new bot at the top, and Needs you, Meetings, Computer and Settings at the bottom.
- **Replies as bubbles:** one face and name per run of replies, your own messages tinted in the bot's colour, and a
  time on a new day or after an hour's gap. The composer has attach and hold-to-talk beside it.
- **Everything else opens over the chat:** Memory, Skills, Routines and Activity are icons in the chat's corner and
  share one sheet with tabs; Settings, Needs you, Meetings, Computer and a bot's page open the same way. Esc, × or a
  click beside the sheet closes it, and the sidebar stays live meanwhile. On a phone, sheets fill the screen.
- **Settings by category:** a list of sections that follows your scroll.

### Skills
- **A fix that drops a rule says so:** when a proposed fix or merge of a skill leaves out a line with "never",
  "only", "always", "unless", "don't" or "must", its card warns you and quotes the rule. It also says when the
  skill is one you saved or added from the library yourself.

### AI accounts
- **What tools and memory cost:** `mimir doctor` and a bot's page (under *What it can do*) show about how many tokens
  the offered tools and the standing memory take in every request, and warn when tool servers take a lot.
- **Ollama's window too small:** a bot on Ollama warns when the model's context window is smaller than Mimir's tools
  and memory need, with the `OLLAMA_CONTEXT_LENGTH` to start Ollama with.

### Routines
- **What I noticed:** a new library skill for a daily quiet check: mail older than two days that asks you something,
  follow-ups due, tomorrow's calendar clashes and tasks past their date. *Schedule it* adds it as a quiet check, so
  you only hear from it when something's there.
- **Quiet checks can draft a reply:** with email set up, a quiet check may save a short reply as a draft. Each one
  waits for your OK in **Needs you** first; nothing is sent.

## 0.7.0

### The app
- **Easier on the eyes:** a calmer look throughout, in light and dark: one accent color, clearer headings, roomier
  cards and rows, readable approval cards, and settings that fit a phone screen.

### Files and folders
- **A bot's working folder:** pick a folder of yours in a bot's settings (`~/Projects/security`, `~/.claude/skills`)
  and its files go there, in every chat with you, so you see and edit them in Finder. Paths can't leave it; deleting
  or changing a file of yours there always asks; **Writing files** sets whether new files ask. If the folder goes
  missing the bot says so, and never writes somewhere else.
- **Copy files out:** a bot can copy a workspace file or folder to a folder on your computer with `file_export`, after
  a card that shows where and which files. **Settings → Permissions → Export folders** limits where.
- **Where files are:** bots, and **Memory → Files**, now give the workspace's real path and machine;
  **Open workspace folder** opens it.
- **Folders as a zip:** `send_file` sends a whole folder as one zip.

### Saved logins
- **Import from a password manager:** Settings → Browser → Saved logins reads a CSV export from 1Password, Chrome,
  Edge, Safari / Passwords, Firefox, Bitwarden or LastPass. You see sites and user names (never the passwords) and pick
  which to save; each works only on its own site and asks before every use. User names are typed for `NAME_USER`, so
  the AI never sees those either.

### Working folders
- **Commands:** a bot with a working folder can run a command there once you turn it on in its settings (build, test,
  convert). Every command asks you, showing exactly what runs, and runs sandboxed: no network, nothing written outside
  the folder, the rest of your home folder unreadable, a minute at most. macOS, or Linux with bubblewrap.

### Your Mac
- **Mail, Messages and apps:** in the Mimir app on a Mac, bots can send an email from Mail, an iMessage from Messages,
  or open an app (with a workspace file in it). Each asks first, showing who it's to and the whole text. macOS asks
  once to let Mimir control Mail or Messages.

### Routines
- **A short rate limit isn't a used-up plan:** a bare "429 Too Many Requests", a rate limit or an overloaded AI is now
  tried again in 5, 15 and 30 minutes, instead of holding every bot on that login for an hour. The plan's own limit
  ("usage limit", out of quota, or a 429 that says when it resets) still waits for the reset. A reply hit by one says
  the AI is busy, not that the plan is used up.
- **Paused while you're away:** after a week without a message from you (change it under Settings → Daily digest),
  routines stop so they don't use up your AI plan on results nobody reads. Bots still answer; your next message, or
  **Resume** in Needs you, starts them again without a burst of catch-up runs.

### Approvals
- **Ask first rules:** rules about who or where, in Settings → Permissions: emails to an address, anyone at a domain
  or anyone outside it (`!acme.com`), and files copied into a folder. Each asks or never lets it happen, for every bot,
  also with Always or "Don't ask me first"; the card says which rule asked.
- **Cards that didn't arrive:** a chat-app card that fails to send is tried again, and a timed-out ask tells the bot
  whether you saw it or it never reached you. The app shows when a card couldn't be sent.
- **Clearer denials:** a blocked tool says which rule blocked it (yours, a site's, or Mimir's default) and where to
  change it. A bot's page shows what Permissions decides for each of its tools; unsafe browser tools say they're off
  by default.
- **Plans after outside content:** a plan proposed after a web page no longer fails; each step asks instead.

### Bots working together
- **Main bot:** with several bots, one is your first point of contact (Settings → Main bot). It hands work to the bot
  that fits, knows when another bot's runs failed or it's waiting for you, and the others point you to it.
- A task handed to another bot keeps its files in that bot's own workspace, its answer is kept in its own chat too,
  and `ask_bot` can share files with it. A save that's denied or times out no longer loses its text.
- Tool names work as the bot sees them (`WebSearch`, `mcp__mimir__web_fetch`), a new bot is only offered tools that
  work, and bots with their own web search aren't told it isn't connected. Size limits are in the tools' descriptions.

## 0.6.1

### Approvals
- **Bots that don't ask:** turn on **Don't ask me first** on a bot's page (under What it can do) and its tools run
  without approval cards, also after it reads a web page or email, and instructions it saves to memory apply right
  away, as do skills it saves, instead of waiting for you to accept them. Deny rules still hold, and signing in or
  taking over the computer still need you. **Check everything** lists bots set this way.
- **Always means always:** pressing Always on a card now stops that ask for good, also after a bot reads outside
  content (before, a plain card's Always still asked again after the next web page). The tray menu offers Always
  too, and accepting *Stop asking?* in Needs you does the same.
- **Always accept instructions:** a new switch in **Settings → Memory** saves the instructions any bot learns ("reply
  in Dutch") right away, instead of suggesting them for you to accept. One picked up from a web page or email still
  stays unconfirmed until you check it.

## 0.6.0

### Email
- **Bots say they're an assistant:** an email a bot sends to someone you haven't written to yourself ends with "Sent
  by my assistant" (change the line, or turn it off, in **Settings → Email**). On for new installs. A reply to a
  bot's email that's personal, off-topic, or asks you to commit to something (a meeting, money, a contract) isn't
  answered: it comes to you in **Needs you** with a one-line summary.

### Memory
- **Better recall:** an old memory that matches your message exactly is no longer pushed out by a newer one that
  only shares a word, preferences don't fade with age, a match in a memory's title counts for more than one in its
  text, and long messages are searched on their key words rather than their first sixteen. Unconfirmed memories no
  longer take recall's six places, and ended or background memories rank lower in it.
- **Sensitive topics stay out of memory:** the tidy-up, imports and *Get to know me* no longer suggest memories about
  your health, religion or beliefs, politics, sexuality or finances (account numbers too), unless you say "remember
  that…" yourself. Turn on **Settings → Memory → Remember sensitive topics** to let them in. See
  [Memory](docs/memory.md#you-stay-in-charge).
- **Import from Codex:** **Memory → Import → From Codex** brings in `~/.codex/AGENTS.md` as memory suggestions and
  your own Codex skills as proposals, under the same rules as Claude Code, Hermes and OpenClaw: outside content,
  nothing active until you accept it.
- **Memory as files:** **Settings → Memory** can keep your memories as Markdown files too, in a folder you pick: one
  file per memory, a folder per chat, with frontmatter (type, chat, bot, dates). Open it in Obsidian, grep it, keep it
  in git. What you edit, add or delete there waits in Needs you as a suggestion; nothing changes until you accept it.
  Guests' and incognito chats stay out, and files already in the folder are left alone.

### Talking to your bots
- **Word, PDF and Excel files from bots:** ask for "the expense report as a spreadsheet" or "this as a PDF" and the bot
  sends a real file, on every channel. Headings, lists and tables come through; a spreadsheet gets a bold, frozen
  header row. Files hold text only (no links, macros or formulas), and PDFs print only Latin script for now.
- **An allowance per person:** Settings → Limits → *Each person* caps what replies to one guest or family member may
  use in a day, in their own chat and a family group together. Over it, they get a short note instead of an answer,
  and Needs you offers **Allow more today**. Your own chats are never capped.
- **iMessage, in the Mac app:** a bot can answer in one Messages conversation you choose, a note to yourself or a
  chat with a second Apple ID, and never reads any other. Text, photos and voice messages in; replies as plain text,
  with approval cards and questions as numbered lists, as on Signal. Needs Full Disk Access and permission to control
  Messages, and works only while the Mac is awake. Setup is under [Connect](docs/connect.md#imessage).
- **Mimir on your phone's home screen:** the server's web app can be added to a phone's home screen and opens full
  screen with its own icon. See [Self-hosting](docs/self-hosting.md#3-open-it-in-your-browser).
- **Telegram groups:** a bot in a group (not a family group) answers only when you @-mention it, reply to one of its
  messages or send a `/command`. Before, with privacy mode off, it answered every message.
- **Six more skills in the skill library:** *Deep research* (a thorough report from many sources, with a plan you
  watch and every claim labelled), *Chart check* (trend, levels and indicators for a stock, currency or coin; a read,
  never a trade), *Make it sound human*, *SEO check* (keywords, titles, tags, and claims ads law bans, also in
  Chinese), *Prompt polish* (a rough idea into a clear prompt for a routine, a bot or another AI tool) and *Landing
  page* (a modern one-page site from a business's current website). See [docs/skills.md](docs/skills.md).

### Moving in
- **Moving from OpenClaw or Hermes:** **Memory → Import → From OpenClaw** now finds a workspace set in
  `openclaw.json` or `OPENCLAW_WORKSPACE_DIR`, and brings in every profile (`~/.openclaw-<name>`,
  `~/.hermes/profiles/<name>`) too. Its `SOUL.md` is offered as the bot's role (one click) instead of becoming
  memories, imported memories say which agent they came from, and a cron job set for another time zone says so on
  its paused routine. See [Getting started](docs/getting-started.md#moving-from-openclaw-or-hermes).

### Routines
- **A second look:** a ready-made quiet check in the Routines tab, off until you add it. On each email that looks like
  a confirmation, quote, invoice or booking, it compares the dates, amounts, names and quantities with the earlier
  emails, your calendar and memory, and speaks up only when they differ ("Hotel confirmation says 12–14 Nov; your
  calendar says 13–15"). It only reads; it never replies. Mail rules take `a|b` for either word. See
  [Quiet checks](docs/routines.md#quiet-checks).
- **Claude on your monthly API credits:** Max and Team plans include monthly API credits. Save an Anthropic API key
  from your linked Console organisation (Settings → AI keys), and a Claude bot can go on with it when the plan says
  no, in the same conversation, or run its routines on it from the start. The credits stop when they run out: nothing
  is billed. See [docs/ai-accounts.md](docs/ai-accounts.md#claude-your-plans-monthly-api-credits).
- **Started by a Slack message:** `slack:#deploys from:@sam failed` starts a routine when a message in a channel the
  bot is in matches, from a person or another app (a CI bot). Mimir does the matching, so other messages cost nothing.
  "Tell me when someone says it's deployed in #releases" works in chat. See
  [docs/routines.md](docs/routines.md#started-by-something-happening).
- **Started by GitHub:** *On GitHub* in the Routines tab (on a server) gives a routine a webhook for GitHub with an
  event filter, like `issues.opened repo:acme/app`. Other events get no run, and the run gets a short summary of the
  event instead of GitHub's raw payload.

### Tools
- **More tool servers to browse:** Excalidraw (diagrams drawn as a card in the chat), Gamma (presentations, with an
  API key) and a new Analytics group with Mixpanel, PostHog and Amplitude, under Settings → Tool servers → **Browse**.
- **Box, HubSpot, Calendly and Cal.com:** in **Browse** too, with a sign-in that works. Calendly and Cal.com are one
  click; Box and HubSpot don't let apps register themselves, so their entries say how to make one and ask once for its
  client id and secret.

### Safety
- **Chat API tokens can't read your email:** an app using a [chat API](docs/self-hosting.md) token now talks to the bot
  in a chat of the token's own ("Chat API: Home Assistant"), not your built-in chat. It isn't private, so no email,
  calendar, meetings or computer there, and a rule said through it is a suggestion for you to accept. Whoever holds the
  token, or talks to the speaker that uses it, isn't necessarily you.
- **Quiet checks stay off your network:** a watched page that redirects to a name pointing at this computer or the
  local network (a home router, a cloud server's metadata) is no longer fetched; before, only addresses written as
  numbers were refused. Quiet checks and `web_fetch` also read at most 2 MB of a page.
- **Signal:** photos, voice notes and files people send the bot are deleted from signal-cli once Mimir has them, and
  ones it ignores (a stranger's, a group's, one too big) are deleted too; before, they stayed in signal-cli's storage
  for good. A download stops at 20 MB whatever size the sender claims, and a `user:password@` in signal-cli-rest-api's
  address no longer shows in errors or the bot's status. [Connect](docs/connect.md#signal) now warns that web pages
  on the same computer may reach signal-cli-rest-api.

### Fixes
- **Signal and WhatsApp:** replying to an approval card with a number now works after Mimir restarts. Before, the
  number was taken as a "no" with the number as the reason.
- **Skill imports:** a skill imported from another agent or a bot file with the name of one you already have (perhaps
  one all bots share) comes in as "‹name› (imported)" instead of replacing it when you accept. A taught skill that
  would replace one says so on its card.
- **Grok and Claude bots:** on Grok Build 1.0.62 and later, a reply no longer waits on grok's background work for
  longer than a turn may take. Claude Code's fork subagents, on by default since 2.1.302, stay off for bots, so a
  reply is one process and its usage is that turn's.
- **Telegram files:** a photo, voice note or file over 20 MB gets a reply saying so, instead of nothing. Your own
  photos and files in a group are taken when they're addressed to the bot, like text. Buttons older than 7 days say
  they've expired. Two files saved in the same second no longer overwrite each other, and a guest-mode reply that's
  cut short says so.
- **Signal:** the bot's "I heard" echo or a file upload no longer closes an open question's numbers.
- **"Just for you" on a shared memory:** saving a memory every bot already has as "just for you" no longer hides it
  from the other bots.

## 0.5.0

### Talking to your bots
- **WhatsApp:** a bot on a [server](docs/self-hosting.md) can be on WhatsApp, with a business number of its own,
  through Meta's official Cloud API. Text, photos, voice notes and files both ways, typing, pairing, and approval cards
  and questions as buttons. It can only write within 24 hours of your last message there: a routine's result after
  that isn't delivered, and shows as not sent in its run. Setup is under [Connect](docs/connect.md#whatsapp).
- **Grok without Grok Build:** *Sign in with your Grok plan* (Settings → AI keys) runs bots on the xAI API account
  on your X Subscription, SuperGrok or X Premium+ plan, with no CLI and no API key. Confirm a code at x.ai from any
  browser, so it works on a server too. Bots use Mimir's tools directly and get photos at full size. If xAI doesn't
  offer its API to your plan, the bot says so; the Grok (Grok Build) account still works. See
  [docs/ai-accounts.md](docs/ai-accounts.md#signing-in).
- **X search:** bots can search recent X (Twitter) posts (`x_search`) with your own X API bearer token
  (**Settings → Web search → X**). Good for a morning routine of fresh posts. See
  [docs/connect.md](docs/connect.md#x-search) for getting a token.
- **Telegram guest mode:** type `@yourbot` in any chat, even one it isn't in, and it replies there. Only to you, and
  as in a group: none of your email, calendar, meetings, computer or saved logins, and the message you replied to is
  outside content. A reminder it sets comes to your private chat.
- **Branch from here:** a new conversation that picks up from a message, with a short "where we left off", to try
  another direction without re-explaining. The branch icon on a reply in the app, or `/branch` as a reply in your
  messaging app; with Telegram topics on it opens a new topic. See [Bots and chats](docs/bots-and-chats.md).
- **Chat titles and a catch-up line:** after a chat's first exchange, and again every ten messages, the model in
  **Model for routines** names it in 3–6 words and writes a line on where it's got to. The title shows under the bot
  in the sidebar; the line shows at the top of the chat when you come back to it. Not for incognito chats; **Start
  fresh** and deleting a chat's history remove them.
- **A checklist for long runs:** on a task with several steps (research, a booking, a form) a bot keeps a checklist
  (`progress_set`) that it ticks as it goes. It shows above the reply being written, in the app and in the Telegram,
  Slack and Discord draft, and goes when the reply arrives. A reply that ends with steps still open gets one more turn
  to finish them or say what blocks them, so it doesn't stop at "I'll now do X".
- **Tool servers' interactive cards:** when a tool server answers with a card (MCP Apps: Figma, Notion, Canva…), the app
  and the web UI show it under the reply, in a sandboxed frame. A button in it that changes something asks first, like
  any other write. Chat apps keep the text answer. See [Tool servers](docs/tools-and-safety.md#tool-servers-mcp).
- **Webhooks out:** **Settings → Webhooks out** posts a small signed JSON to an address of yours when a routine
  finishes or fails, an approval is waiting, or a reply was sent. You can use it with Home Assistant, ntfy or n8n.
  Message text is only included if you ask for it. A failed send is tried again. See
  [docs/routines.md](docs/routines.md#webhooks-out).
- **Scanned PDFs read on your computer:** set a local document model in **Settings → Scanned PDFs** (an
  [Ollama](https://ollama.com) model such as dots.ocr, or any vision model) and a scan's pages reach the bot as text,
  tables included, instead of photos: less of your plan per page, and the scan stays here. Off until you set one.
- **PowerPoint files:** a `.pptx` someone sends, or you drop into the app's chat, is read like a Word or Excel file:
  each slide's text and speaker notes, hidden slides marked.
- **At the usage limit, answer later:** when a reply hits your AI plan's limit, the message says when the plan resets
  and offers **Answer at 15:00**, which reruns your message then. With a fallback account there's also **Answer now
  with** that account.
- **Hand a task to a bot's own chat:** "Hatoba Marketer, write and show your marketing plan" now has that bot do it in
  its own chat: the task and its whole answer stay in its history, files it writes go to its own folder, and the bot you
  asked replies with a one-line confirmation and a link. Works from the app and your own private messaging chats.
- **Approval cards say which bot acts:** a card from a bot working on another bot's task reads "Scout, on a task from
  Researcher: …".
- **Asks from routines show at the top** of the app, with a link to Needs you.
- **Allow all covers every waiting card** (not signing in or taking over), with a confirmation listing each one.
- **Always on every card:** sending an email, making a bot, a saved login, a plan, a repeating step, and asks after a web
  page or a sensitive source now offer it too. On those it means *never ask*, not even after outside content: the app
  confirms first for those guards, Settings → Permissions shows such tools as *Always*, and the health check lists them.

### Routines
- **Quiet checks can watch a page's data:** pages that build themselves in the browser (booking calendars, prices, stock)
  gave a quiet check nothing to compare. While you take over the bots' computer or show it something, Mimir notes the
  JSON the page loads, and the routine form offers **Watch this instead**: no browser, and no AI until a value
  changes. The check uses the bot's own cookies for that site, kept in the secret store and never shown to the AI.

### Memory
- **Suggests only what keeps coming up:** the tidy-up no longer proposes a memory after one conversation unless you said
  it yourself; it waits until a later conversation brings it up too. It also flags two memories that contradict each
  other and lets you pick which to keep, and a memory unused for 90 days offers **Forget / Keep / Background**.
- **Timeline:** a new tab on Memory lists, by day, what your bots learned and the skills you accepted, with Correct,
  Forget and Remove.
- **Ongoing Claude and Grok chats see memory changes:** a resumed conversation kept the instructions from its first
  message, so a memory you added or forgot, a new role or skill, and the time of day never reached it (the built-in
  chat never starts over, so it stayed that way). Now the next message carries the changed instructions once, and
  every message starts with the date and time.
- **Fewer tokens per turn:** a Claude, Codex or Grok chat isn't sent a recalled memory it already has, Claude models
  on OpenRouter use the prompt cache, and the run log shows cache writes next to cache reads.

### Tools
- **Browse tool servers:** Settings → Tool servers → **Browse** lists about forty popular hosted MCP servers by
  category (finance, research, work, files and design, developer), each on the company's own site. **Add** connects
  one and takes you to its sign-in; no setup line to find and paste. For one that isn't listed, **Search the MCP
  registry** finds it in the official registry, showing the domain each one runs on.

### Safety
- **A routine that acts unlike before asks once:** a routine allowed to order or send (even under Always) stops and asks
  when this run looks different from its earlier ones: a new recipient, a new unit or currency, or a size more than three
  times the largest before. The card says why ("items: usually 1–3, this time 14"). Approve it and it becomes usual.
- **Quotes checked against the pages read:** when a reply quotes eight or more words and its run read web pages, a quote
  that isn't on any of them gets a note under the reply: *Not found on the pages read*. The reply itself isn't changed.
- **Stop asking?** If you've allowed the same tool (on the same site) five times in 30 days with no denials, Needs you
  offers to always allow it. Asks after outside content, emails, new bots and saved logins are never suggested.
- **A one-off cut off mid-run waits for you:** if Mimir stops in the middle of a one-off, it no longer runs it again by
  itself an hour later (repeating what it already did, an email say). It waits in Needs you as interrupted, with
  **Run again**. A one-off that fails for any other reason waits there too, instead of being deleted.
- **Tool server pinning, tightened:** servers added before 0.4.0 are pinned the next time they start. A version range
  (`pkg@^2`, `pkg@1`) is left as you wrote it instead of jumping to the newest release, and **Update** never offers an
  older release than the one you're on. A package OSV.dev has never checked doesn't start while OSV.dev can't be reached.
- **Sensitive sources, follow-ups:** a routine made or changed after reading a sensitive source asks the same way
  every time it runs, and deleting a tool server clears its marks.
- **A changed tool asks again:** a tool you confirmed as read-only goes back to asking once its server describes it
  differently (another description or other inputs), until you confirm it again.
- **Bot files, follow-ups:** routines keep their watched page, delivery, "right away when" rule and end date, **Show**
  on a skill opens its full instructions before you add it, and addresses in the file never carry a password or a
  `?key=`.
- **Approval cards:** a tool server's list of recipients (`to: [a, b, …]`) comes first on the card and is shown in
  full, not cut off.
- **Look-alike email recipients:** an address with a letter from another alphabet before the @ (`bоss@` with a
  Cyrillic "о") is now flagged too, and the card says so plainly while you edit an email as well.
- **The bots' computer outside Docker:** `mimir doctor`'s warning now also says that other accounts on the machine
  can type and click on its screen, not only use its browser's DevTools.
- **Usage stats on a server** now also count how many pages the bots' browser opened and how many of those a site
  blocked (a "verify you are human" page, say). Two numbers, never the pages; **See what's sent** shows them.

### Fixes
- **Retired Codex models:** a bot saved with a model Codex no longer offers (gpt-5.5 left ChatGPT sign-in on October 14)
  answers on the default model, with a note asking you to pick another.
- **Claude sign-out:** a revoked Claude login now says "sign in again" instead of an unknown error.
- **Discord:** a file over 20 MB gets a clear message instead of failing to upload.

## 0.4.0

0.3.0 was never published on its own, so updating from 0.2.0 also brings
[everything in 0.3.0](https://github.com/currentbits/mimir/blob/master/CHANGELOG.md#030) (Signal, replies that survive
a restart and more).

### Talking to your bots
- **Telegram rich messages:** replies show real tables, headings and task lists, and a long one fits in one message
  (up to 32,768 characters). An older Bot API server gets the formatting it had before.
- **Slack streams natively:** in a thread you mentioned the bot in, a reply streams in with Slack's own streaming
  (no edit rate limits) under an "is thinking…" status.
- **Skills for your bots:** four more in the skill library. *Hire a bot* makes a bot with one job, what it never does,
  a voice and when it works, and has it say its job back; *Bot role check* checks a role and rewrites it; *Team check*
  finds where your bots overlap or stray and proposes fixes you pick; *Memory check* proposes fixes for wrong, stale or
  secret memories.

### Routines
- **Goals:** ask a bot to see something through ("find a plumber who can come this week") and it keeps at it until
  it's done, with a progress line pinned in the chat and in its header. The follow-ups it books and the tasks it hands to
  other bots belong to the goal: pause it and they all stop at once, even mid-task; remove it and
  they're gone. A bot can only call a goal done when the run log shows it, and a goal can have a token budget of its own.
  When the budget runs out, Needs you asks whether to go on. [More](docs/routines.md#goals)
- **Routines remember their last results:** each run sees what the routine said its last three times, so a daily
  briefing says what's new instead of repeating yesterday's news.

### Safety
- **Sensitive sources:** mark a tool server (your bank's, your health records'), a single tool or a chat's memory as
  sensitive in **Settings → Sensitive sources**. Once a reply or routine has read from one, everything that goes out
  asks first, and the card says why ("This run read from bank"): an email, a web page or search, a task for another
  bot, a message to someone else's chat, and any tool server's change. Servers whose names look like banking or
  health are suggested, never marked for you.
- **Security:** the TLS library (rustls 0.23.46) is updated for four advisories published on October 14
  (RUSTSEC-2026-0346 to 0349).
- **Edit an email before it goes, and say why when you deny:** on an email's approval card in the app, **Edit** lets
  you change the subject and text before you send it. What you approve is what goes; who it's to stays as shown. In
  Telegram, Slack, Discord and Signal, **Edit in Mimir** opens the card in the web app (on a server with an https
  address). **Deny…** takes an optional "Why?", and in a messaging app a reply to the card does the same: the bot
  reads your reason and changes course instead of just stopping.
- **Export, import and duplicate a bot:** right-click a bot to save it as one file (its role, look, skills, routines,
  tool rules and the tool servers it uses), without tokens, keys, saved logins, memories or chats. **From a file…** on
  the new-bot page shows everything in it first, and flags skill steps that pipe a download into a shell, hold a base64
  blob or download a program. Skills come in as proposals and routines come in paused; only its tool rules that are at
  least as strict as yours can be used, and its AI account uses your own settings.
  **Duplicate…** does both in one go. See [Bots and chats](docs/bots-and-chats.md#export-import-and-duplicate).
- **Grok bots are more private:** Grok's own memory and `/goal` are always off for bots, and your Claude and Cursor
  settings no longer load into them, so bots can't read each other's notes and incognito chats leave nothing behind
  in Grok. A message that starts with `/` now reaches the bot instead of running as a Grok command. If a Grok update
  ever offers a bot more tools than web search and Mimir's own, the message stops with an error instead of running.
  The docs cover The X Subscription's plans and its shared weekly allowance.
- **Security fixes from the fourth review:**
  - A routine can no longer change its own times or end date while it runs, or book itself again a minute later;
    from a routine, a one-off is at least 15 minutes away.
  - A follow-up stays in the chat it was booked in, and a reminder for someone else counts toward their chat's limit.
  - With docker compose, Codex bots now use the separate computer service; before, they started a browser inside
    Mimir's own container.
  - After reading a sensitive source, saving a memory for the household asks too.
  - A bot file can't pass an option to the AI's command line as its model.
  - `mimir doctor` no longer creates a database, or upgrades an older one, while it checks.
- **Anonymous usage stats:** once a day Mimir sends a count (a random id for this install, the version, the OS and each
  bot's AI provider and model; never names, messages or keys) so we know how many people use it and on what.
  Settings → Your data shows exactly what's sent and switches it off (`MIMIR_USAGE_STATS=off` on a server).
- **Security checks in `mimir doctor`:** it warns when the web app is reached over plain HTTP from the internet,
  Permissions are at "Allow all", a tool server's package has no fixed version, a newer Mimir is out, or the bots'
  computer runs in Mimir's own process on a Linux host without Docker (its DevTools have no token there).
- **Tool servers stay on one version:** adding one that downloads its package (`npx -y pkg`, `uvx pkg`) pins it to
  the newest release that's at least a week old, so a bad release published tomorrow doesn't reach you on the next
  start. When a newer one has been out a week, the server shows **Update to x.y.z**.
- **Hidden text doesn't reach your bots:** invisible characters that spell out words only a model reads (Unicode tag
  characters, stray variation selectors) are taken out of pages, mail, files and tool results. A Word file's text
  formatted to be invisible (white, 1 pt, hidden) is marked as hidden for the bot.
- **A tool server's "read-only" needs your OK:** a server saying a tool only reads is no longer enough to skip asking;
  after you add a server, Settings → Tool servers asks you to confirm which of its tools really only read.
- **More security fixes:**
  - Signing in to a tool server checks the answer comes from the server you started with (RFC 9207).
  - Codex's own web search answers from OpenAI's cache only, and is off after a bot has read outside content, so it
    can't open an address that carries your data out.
  - Email approval cards flag addresses with look-alike letters from another alphabet and show their real domain.
  - Only the chat's owner can answer a bot's buttons, and screenshots are kept in Mimir's own folder instead of `/tmp`.

### The bots' computer
- **Sign in from your phone:** at a sign-in page, a bot sends you a card with a link to a small masked form in Mimir,
  instead of asking you to take over the screen. Type your login there, never in the chat; Mimir types it into the
  page and keeps it for that bot on that site only. The bot never sees it, only whether it worked. If the bot got to
  that site after reading a web page or a message, the site looks like one you've signed in to before, or its
  address uses letters from another alphabet, the form warns you and shows the full address. Taking over stays for
  captchas and payments. [Details](docs/computer.md#signing-in-from-your-phone)
- **Authenticator codes on saved logins:** paste a site's setup key or `otpauth://` link once, and Mimir types the
  6-digit codes itself, only on that login's site.

## 0.3.0

### Talking to your bots
- **Signal:** a bot can be on Signal too, with a number of its own, through signal-cli-rest-api. Text, photos, voice
  notes and files work both ways; approval cards and a bot's questions come as a numbered list you answer with the
  number. Direct chats only. Setup is under [Connect](docs/connect.md#signal).
- **Replies survive a crash, an update or a restart:** a reply, a routine's result or a note for your decisions chat
  is kept until Telegram, Slack or Discord has it. If Mimir stops before then, it sends it when it starts again. One
  that didn't go through is tried again for a while. A routine's run shows *waiting to send* until it's sent.
- **Hand over a long task and keep talking:** a bot can pass a task to another of your bots to report back later. You
  get an answer straight away, and when the other bot is done its result comes back in the same chat.
- **Loop breaker:** a bot that keeps making the same call (the 3rd time in a row, the 5th for just looking) stops and
  asks you whether to go on, instead of burning time and money. Routines ask in Needs you.
- **Bring your memories over from another agent:** if Claude Code, Hermes or OpenClaw runs on the same computer,
  **Memory → Import** reads its memories, skills and scheduled jobs in one click. Nothing comes in active: memories
  are suggestions, skills are proposals and jobs become paused routines, and anything that looks like a secret is left out.

### Routines
- **Follow-ups the bot books itself:** "I'll check back Friday whether they replied" becomes a one-off follow-up, said
  in the reply and shown in the Routines tab, where you delete it to cancel. It counts like any routine.
- **Routines that end:** "every morning until the 30th" or "for two weeks": an optional end, shown on the routine, after
  which it's gone.

### Safety and upkeep
- **Security fixes** from a review of the whole app:
  - A bot can't open a page in a new browser tab past the "open a site" ask and its checks.
  - After reading outside content, no approval card offers **Always**, not even for actions that already ask. A
    guest's OK is always for that once, so it can't change your rules.
  - After reading your email or a meeting, every web address asks for the rest of the conversation, and in tasks
    handed to other bots (before: that turn only).
  - An audio file sent to a bot (not a voice note you recorded) counts as outside content, like a document.
  - A reply that quotes the bot's message no longer counts the quote as your words when the tidy-up learns from it.
  - The bots' computer is offered only in chats with you alone, never a group.
  - Slack approval cards can't ping `@channel`.
  - The computer service's DevTools port needs its token, like its control channel.
  - A signed webhook call can't be replayed.
  - Tool-server sign-in checks addresses properly (`http://localhost.evil.com` isn't this computer) and follows
    redirects only to public addresses.
  - The server no longer prints the admin token in its log; `mimir admin-token` shows it.
  - Voice notes are written to owner-only temp files.
- **Malware check for tool servers:** a tool server that downloads its package (`npx`, `uvx`…) is looked up on
  OSV.dev's list of malicious packages first, and Mimir refuses to start it if it's there, saying which advisory.
- **Each bot has its own sign-ins on the computer:** a site you sign in to for one bot (when it asks you to take over)
  is signed in for that bot only. **Sign out everywhere** on a bot's page clears its sign-ins. Sign-ins from before
  go to the first bot that uses the computer after the update.
- **Check everything:** `mimir doctor` (and Settings → Your data → *Check everything*) checks each bot's AI sign-in,
  its Telegram, Slack and Discord connection, your mailboxes, the bots' computer, free disk space, the database and its
  backups, one line each with what to do. Nothing is spent or sent.

## 0.2.0

### Talking to your bots
- **Change course mid-reply:** send "actually, only this week" while a bot is still answering and the reply in progress
  takes it in, instead of waiting until it's done. The chat shows *Changing course…* until the new answer starts.
- **Tap instead of type:** in Telegram, Slack and Discord a bot can ask with 2 to 4 buttons (plus **Something else**),
  and routine and reminder results have one-tap feedback buttons.
- **Bots send files and screenshots back:** a file from the chat's workspace, or a screenshot of its computer's screen
  after a booking or a filled-in form, comes with the reply.
- **Receipts under replies:** in a messaging chat, each thing that really happened gets a line ("Sent an email to …",
  "Reminder set for …") and the pages and searches it used. A reply that says it sent or booked something it didn't
  gets a note: *Not done in this reply*.
- **What a reply used:** under each reply in the app, "2 memories · 1 skill · read 3 pages". Open it to edit or forget
  a memory that steered it wrong. In a messaging app, `/why` lists the same.
- **A busy bot doesn't leave other chats in silence:** it shows it's typing everywhere at once and works on each chat
  in turn.
- **A fresh start after a quiet spell:** a Telegram, Slack or Discord chat that's been quiet for 12 hours starts a new
  session, opening with where you left off.
- **Telegram topics:** turn on *Each topic is its own conversation* on a bot's page, and every topic in your private
  chat with it gets its own conversation.
- **Slack threads say which message:** a reply in a thread reaches the bot with the message that started it.
- **Mimir in Dutch:** Settings → Language. Pairing, approval cards, errors, the digest and the Telegram menu follow it.
  Bots already answered in your language.
- **Chats show earlier messages, and you can search them.**
- **On a phone:** a tab bar at the bottom (Chats, Needs you, Memory, Routines) with the sidebar as the Chats screen.
  Before, the web UI on a phone had no way to get to your bots.
- **Push-to-talk:** in the chat or quick ask, hold ⌥ (Ctrl on Windows and Linux) and speak; let go and the words are
  in the box, not sent. Transcribed on your computer by the same whisper.cpp as meetings.
- **Voice notes without an API key:** with no OpenAI key, Telegram and Discord voice notes are transcribed by
  whisper.cpp on your computer.
- **Word and Excel files and scanned PDFs:** send a `.docx` or `.xlsx` and the bot reads it (Excel sheet by sheet).
  A scanned PDF's pages go to the bot as photos, so a scanned contract or letter no longer needs photographing.

### Memory
- **Memories for one bot only:** "just for you: …", or switch a memory between *all bots* and *only <bot>* on its card.
- **The Household:** shared memories and lists (shopping, plans, who does what) your bots read and add to, and family
  group chats that use them.
- **Pinned cards:** a bot keeps a card at the top of a chat up to date, like a shopping list or bills due. "Add oat milk
  to my shopping list" rewrites the card instead of sending a message.

### Routines
- **Started by email or a webhook:** a routine's schedule can be `mail:from:acme.com subject:invoice`, so it runs when
  matching mail arrives (mail that doesn't match costs no AI), or `webhook` on your server (GitHub-compatible
  signatures). "Tell me when the invoice from Acme comes in" sets one up.
- **Timed off your calendar:** `calendar:60` runs an hour before each event; `calendar:60:meetings` only when someone
  else is invited, `calendar:60:outside` only when someone from outside is. "Brief me on who they are before each
  outside meeting" now works.
- **Urgent results come through right away, on your rule:** a routine that waits for the digest or quiet hours can carry
  one line, "Come through right away if my flight is delayed". At most 3 a day.
- **Approvals on your phone:** Settings → Decisions sends every routine approval to one private chat as well, so one
  from the app chat doesn't wait until you open the app.
- **A fallback account at the usage limit:** on a bot's page, under *When it hits a usage limit*, routines move to
  another account while the bot's own is at its limit, and come back when it resets.
- **Pause:** all bots (next to **Bots** in the sidebar) or one (its right-click menu), until you resume, for an hour,
  until tomorrow or until Monday. Nothing runs on its own meanwhile; you can still ask them directly.

### Email, tools and your server
- **Tasks by email:** forward or CC mail to `you+mimir@…`, or file it in a **Mimir** folder, and your note on top is
  the task.
- **More than one mailbox, and Outlook** (with your own Microsoft sign-in).
- **Tool servers that need a sign-in:** hosted MCP servers such as Notion and Linear sign in from Settings.
- **A chat API:** `mimir server` answers OpenAI-style `/v1/chat/completions` for Shortcuts, Home Assistant and the like,
  with a token per client that reaches one bot (Settings → Chat API).
- **Backups you can restore:** Mimir checks its database every day and keeps 7 daily and 4 weekly copies. Settings →
  Your data → **Restore a backup…**; damage shows in Needs you.

### First run
- **A starter team in the first minutes:** in the first minutes:** the first run asks what you want off your plate (tap up to three), and your
  first bot suggests bots, routines and library skills for them on one card. Untick what you don't want, and the rest
  is set up when you start.
- **Get to know me** (Settings, once email or the calendar link is connected): one read-only look at who wrote to you
  this month and what's on your calendar. What it finds waits in Memory as suggestions, and nothing is kept until you
  accept it.
- **Bots know what isn't connected yet:** ask for your email before it's set up and the bot says where to connect it.
  The chat shows a button to that setting and a **Try again** for afterwards.
- **Email providers that send on port 587 work:** Settings → Email has an *Outgoing port* next to the outgoing server.
  Empty is 465 as before; 587 (or any other port) uses STARTTLS. Saving used to set it back to 465 every time.

### Faster and steadier
- **Faster replies:** the tools process starts in about 25 ms instead of 1.3 s, and the app launches faster.
- **The app asks less:** it polls only the view you're looking at, one request at a time, and not at all while hidden.
  The web UI is compressed and cached.
- **A crash in one routine fails that run, not the whole bot,** and a bot that crashes starts again by itself.
- **A chat past 200 messages no longer goes blank.**
- A database from a newer Mimir is refused with a clear message instead of being half-upgraded.
- The quick-ask panel sees bots added, renamed or deleted since it opened, and its bot can't be changed mid-answer.
- Guest/Yours on a chat and "Open in Mimir" say so when they fail; a second "are you sure?" no longer leaves the first
  one hanging.

## 0.1.5

- **Sign in with ChatGPT:** bots run on your ChatGPT Plus or Pro plan without installing anything. *Continue with
  ChatGPT* on the first screen or in Settings → AI keys, sign in, done. You choose how much of your plan Mimir may use
  each week in ChatGPT's settings; when it's used up, bots say so. On a server, you paste the address your browser ends
  up on. The Codex CLI route stays, as **Codex CLI**.
- **A bot no longer forgets the conversation without saying so:** when its AI tool can't reopen the earlier session
  (after an update, moving to a server, or switching the bot to another account), it rereads the last part of your chat
  from Mimir's own log and tells you it did.
- **Replying to a message says which one:** swipe to reply on Telegram (or select part of it first), or Reply on
  Discord, and "move this one to Friday" reaches the bot with the message it's about.
- **Threads without @-mentioning again:** after you mention a bot in a Slack or Discord thread, your next replies there
  reach it for half an hour (Slack needs the `message.channels` and `message.groups` events).
- **Model for routines** (Settings → Limits): every routine on a lighter model of the same account, e.g. haiku, so
  your plan's windows last longer. Replies to you keep the bot's own model.
- **A late routine knows it's late:** a morning briefing that runs at lunchtime is told when it was due.
- **One question, not two:** bots let the approval card ask, instead of asking "shall I?" first.
- **The memory tidy-up doesn't learn that something is broken:** no memories or skill steps from setup problems or
  errors that went away.
- Settings no longer says that urgent things in the digest come right away; they don't (yet).
- **Buttons that did nothing, fixed:**
  - Photo thumbnails in the message box and the bots' computer screen show in the desktop app again.
  - "@Another bot …" from a bot's own chat keeps your message on screen and opens that bot's chat when the answer is in.
  - Leave a chat while a bot is replying and come back: the reply still shows as it's written.
  - Switching bots mid-reply no longer streams (or stops) the wrong one.
  - Long chats keep following new messages after 200.
  - After you connect or disconnect Telegram, Slack or Discord, the bot's page shows it straight away.
  - A slow Save no longer pulls you back to the bot you left.
  - Deleting the bot you were chatting with no longer leaves its chat behind.
  - Delete, Dismiss, Run now and a few switches now say so when they fail.

- **Quiet checks that cost almost nothing:** a quiet check can watch a page, a feed or your inbox. Mimir looks first and
  runs the AI only when something changed, with just what changed. Unchanged checks show as free. Times, counters
  and anything else that changes on every load don't count as a change.
- **Daily caps:** Settings → Limits caps what each routine, each bot and all bots may use in a day. One that would go
  over pauses until midnight, and Needs you asks whether to let it go on today. Tokens from the AI's cache count a
  tenth, as they're billed; an AI that reports nothing gets an estimate. Limits also shows your Claude plan's 5-hour and
  weekly windows.
- **Routines that heal:** when the AI plan hits its usage limit, routines of every bot on that login wait until it
  resets and then run; network
  trouble is retried after 5, 15 and 30 minutes; a signed-out AI account is noticed before anything is spent. A
  routine that keeps failing is one item in Needs you, and it leaves once the routine works again. Activity says
  where each result went, and a result a messaging app wouldn't take shows in Needs you.
- **Tune a new routine by replying:** its first three results ask what you didn't need; reply and the bot rewrites it.
- **Rehearse** a routine or a skill: it runs once, but anything it would send or change is only described.
- **"I need you on the computer":** at a sign-in, a 2FA code, a captcha or a payment, a bot on your server's computer
  asks you to take over, with a link to the live screen, and carries on once you give it back. A routine asks without
  waiting, and runs again once you press Done.

## 0.1.4

- **All at once:** **Accept all** / **Dismiss all** for memory suggestions (from two up, the outside-content ones
  included: they stay unconfirmed), **All look right** for memories waiting to be confirmed, **Allow all** / **Deny all**
  for waiting approvals (an email, a new bot, a saved login and asks after outside content stay one by one), and
  **Allow all** / **Back to defaults** in Settings → Permissions.
- **Your server tells you when to update it:** once per new version, in your own chat with your bots (Telegram, Slack
  or Discord) and at the top of Needs you, with the exact commands for how it's installed. Settings → This server
  switches it off.

## 0.1.3

- **Export everything works in the desktop app:** the file goes straight to your Downloads folder (the app's window
  couldn't download anything, though it said it had).
- **Copying works in the desktop app** (a reply, a transcript, a skill): the app copies itself.
- **Switching chats or bots never shows the one before:** a slow answer for the chat you just left can't land in the
  new one, and nothing of the last bot (its "read outside content" note) stays on screen.
- **From Needs you, Open the chat shows the whole chat,** and after **Summarise with…** on a meeting you land in the chat
  with the bot that's writing the notes.
- **A button that fails says so:** Undo on a learned memory, Copy, Stop and opening a link.
- Windows: files in a chat's workspace are listed as `notes/todo.md`, not `notes\todo.md`.

## 0.1.2

- **Deleting works in the desktop app again:** routines, bots, files, meetings, tool servers, chat history and erased
  memories. Their "are you sure?" now asks inside the app (the desktop app couldn't show the browser's own question).

## 0.1.1

- **The Mac app is notarized by Apple:** it opens with a double-click, no right-click → Open.
- **Each bot has its own conversation:** clicking a bot in the sidebar shows your chat with that bot, not every
  bot's messages. This computer still shows them all together.

- **Search in Settings.** Type in the box at the top of Settings (or press ⌘F / Ctrl+F there) and only the matching
  settings stay: "email", "token", "brave", "quiet hours". A bot's own settings (its role, AI account, Telegram, Slack
  or Discord) are on its page, and the search says so.

## 0.1.0 (the first public release)

The highlights of what went into it, besides what the [docs](docs/README.md) describe.

### New things your bots can do
- **Email.** Search and read your inbox, write drafts (new mail, or a reply in its thread) into your Drafts folder,
  and send an email when you approve it: every one asks, showing who it's to and the whole text, at most 20 a day.
  Nothing is marked read, moved or deleted. What a bot sends is in your Sent folder, as if you'd sent it. Set up in Settings → Email with an app password; only in a chat with you,
  never a group.
- **Your calendar.** Read it between two dates (from the calendar link in Settings), and add events to it: straight
  into an iCloud, Fastmail or Nextcloud calendar once you approve (Settings → Calendar), or with one-click "add to
  calendar" links for Google Calendar and Outlook.
- **Web search for every AI account,** through Brave Search (a free key) or your own SearXNG, in Settings → Web search.
- **Reminders.** "Remind me in 2 hours to call mum" runs once at that time, then it's gone.
- **A file workspace per chat** for notes, lists, drafts and research too long for a memory, under Memory → Files.
  Rewriting a file keeps the previous version; deleting asks.
- **Make another bot** for a job ("make me a bot for SEO on heymimir.app"). You see its whole role and approve it;
  it gets at most the tools of the bot that made it.

### Guests
- **Let a partner or housemate use your bots.** Someone you give a pairing code to gets their own guest chat: their
  own memory, routines and reminders, and none of your email, calendar, meetings, saved logins or tool servers. Mimir
  tells guests apart on its own; a button on the chat changes it.

### Skills
- A **Skills** tab (⌘3), with **Mimir's skill library**: 14 skills written for Mimir's tools (morning briefing,
  inbox triage, meeting prep and follow-up, weekly review, research brief, price watch, topic watch, write like me,
  trip planner and more). Nothing is added on its own: Add gives one to all bots or one bot; habits like the morning
  briefing can be scheduled in one click.
- A suggested skill that does the same job as one you have says so on its card.

### Learning
- A request like one you corrected before comes with what you said then, so the same mistake isn't made twice.
- New facts update the older memories they make outdated, knock-on effects included ("broke my leg" vs "cycles to
  work"); memories can have an end date ("in Lisbon until Friday").
- Skills learned from a task take your earlier corrections on similar requests as "stop and ask if" lines.
- Suggestions like ones you dismissed say so, and after two, that kind isn't shown again.
- What a bot learned shows the message of yours it came from; **Check** works on accepted preferences too (useful
  after switching AI model); the weekly trend counts repeated corrections, "I told you"s and what you took back.
- Learning keeps working in a chat where a bot searched the web (lessons in your own words stay yours).
- **Needs you** lists memories waiting for you to confirm them.

### The app
- **Routines show whether they're working:** their last runs (ran, failed, missed) and what they used in 30 days,
  tokens and cost. A routine that didn't run on time (the app was closed or the computer asleep) says so, in the run log
  and in Needs you.
- **Updates itself:** a new version downloads in the background (checked against Mimir's signing key) and installs
  when you choose Restart to update, in Settings or the tray.
- A bot at work shows it in the sidebar: its face animates and the line under its name says what it's doing.

### Safety
- After a bot reads your email or a meeting, any web address it would open asks you first (a short link can carry a
  code out).
- Only your own words come back as past corrections or skill pitfalls; outside content can't end or rewrite a memory.
- Making a bot always asks, with no "Always".

### Fixes
- Windows: the desktop app no longer stops on a debug-heap error at launch in development builds.
