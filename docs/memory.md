# Memory

**About you** groups current preferences, facts and commitments for the selected chat. Under **People**,
choose a name or role to see related facts. The grouping uses titles such as “Sam’s birthday” or “Dentist”.
Open a row to check its source, correct it or forget it. These groups are built on screen from existing
memories. They add no new records.

Try searching for “dentist last month” or “today”. Results explain the matching words and when each memory was
saved. You can also filter by kind and status, or search for the date words literally.

Your bots remember things about you so you don't repeat yourself: facts ("my dentist is Dr. Lee"), preferences ("when
giving news, use 3 bullets with links") and open tasks ("send Sam the deck by Friday"). Memory belongs to **you** and
is shared by all your bots. You can see, correct and remove every bit of it in the **Memory** tab.

- **Only one bot.** A memory can be kept by one bot alone: ask it ("just for you: …") and it saves it with `only_me`, or
  switch a bot-learned memory between *all bots* and *only <bot>* on its card. Your other bots don't see it in their
  standing memory or searches; a new version stays with that bot.
- **The household.** Lists and plans you share with people you choose (a shopping list) live in the **Household**:
  see [Bots and chats](bots-and-chats.md#the-household-and-family-groups). Bots in household chats get it as its own
  block next to standing memory, and `memory_search` searches it too (marked *household*). What a guest adds arrives
  as a suggestion in your Needs you.

## How bots use it

- **Standing memory**: your preferences and the most recent facts and tasks go into every reply's instructions, within
  a size budget (about 2,000 tokens). **Pin** a memory to keep it there however much else there is. The Memory tab shows
  how full it is ("Standing memory 67% full · 12 memories in every reply"). A Claude or Grok conversation keeps the
  instructions it started with, so when standing memory (or the bot's role, skills or team) changes, the next message
  in it carries the new instructions once. A memory you forget is gone from those too.
- **Search**: everything else is found with `memory_search` when a question needs it ("who's my dentist?").
- **Recall**: up to six memories that match your message come along with it. A CLI conversation (Claude, Codex,
  Grok) keeps what it was sent, so a memory recalled earlier in it isn't sent again.
- **Saving**: a bot saves with `memory_store` when you tell it something worth keeping. To correct a memory it saves a
  new version; the old one stays under *earlier version*.
- **End dates**: something true only for a while ("I'm in Lisbon until Friday") is saved with an end date. Through that
  day it's in standing memory; after it, it drops out, and a search still finds it marked *ended*. A new version keeps
  the end date. Change or remove it on the memory (*until …* · *no end*); the tidy-up may suggest forgetting ended ones.

- **Earlier conversations**: what you said but nobody saved ("which hotel did I book in Lisbon?") is found with
  `chat_search`, over all your past conversations with your bots, optionally between two dates ("what did I say about
  the hotel last week?"). Your own words count as yours; a bot reply that was
  written after reading a web page is marked as such, and finding one counts as reading outside content again.
  Incognito chats are never stored, so never found.

Three kinds: **preference** ("convention": a standing instruction), **fact** ("knowledge") and **task** (an open
commitment).

## You stay in charge

- **Preferences need your own words.** A bot saves a "When …, …" preference directly only when *your* message in that
  reply states the rule ("from now on…", "always…", "I prefer…") and it matches what's saved. A habit a bot works out
  on its own becomes a *suggestion* you accept or dismiss. **Settings → Memory → Always accept instructions** saves
  them right away instead, for every bot (one picked up from a web page or email still stays unconfirmed until you
  check it); so does a bot set to *Don't ask me first*.
- **No secrets.** Memory refuses passwords and API keys; use saved logins for those
  ([Tools and safety](tools-and-safety.md#the-browser-and-saved-logins)).
- **Sensitive topics stay out.** The tidy-up, imports and *Get to know me* don't suggest memories about your health,
  religion or beliefs, politics, sexuality or finances (account numbers, balances, debts, income), unless you said
  "remember that…" yourself. **Settings → Memory → Remember sensitive topics** lets them in. A bot still saves what
  you ask it to.
- **Where it came from.** Mimir records who wrote each memory (you; which bot, in which run; a tidy-up; an import)
  and never trusts the model's own claim. A memory a bot saved after reading web pages or tool results is marked
  *after reading outside content*, and your bots treat it as unconfirmed, so a planted instruction doesn't read like
  something you said: it stays out of their standing memory (a search can still find it, labelled, and then that
  reply counts as having read outside content). The mark sticks: a new version of an unconfirmed memory, a bot's
  proposal made after reading a page, or a tidy-up suggestion drawn from such a conversation is flagged on its card,
  stays unconfirmed when you accept it (also through "Accept all"). *Looks right* clears the mark. The exception
  is a suggestion that says what you wrote yourself ("No, use metric units only" becoming a metric-units preference):
  a page can't put words in your messages, so it stays yours even if a bot searched the web in that conversation. Memories
  waiting for *Looks right* are listed under **Needs you**, so they don't sit unseen (and unused).
- **All at once.** With two or more suggestions, **Accept all** and **Dismiss all** answer them together; with two or
  more memories waiting for *Looks right*, **All look right** confirms them after you've read them.

## Files

Next to memories, each chat has a small **workspace** of text files your bots keep there with `file_write`: a packing
list, running notes, a draft, research too long for a memory. They're in the [Library](#the-library) with everything
else your bots made (**Memory → Files** links there, filtered to that chat); the folder is `files/chat-<id>/` in
Mimir's data folder. Rewriting a file keeps the previous version, deleting one asks, and a file written after reading a
web page stays marked as outside content when a bot reads it again. Like memory, it belongs to the chat, so a group
chat can't read your private chat's files. (A guest's chat, or a chat API token's, keeps its files under its own
**Memory → Files**, not in your Library.)

To change part of an open file, select it and **Ask for a change**: only that part changes
([Changing part of a file or card](bots-and-chats.md#changing-part-of-a-file-or-card)).

**Where the files are.** They're plain files on disk, not in the database (SQLite keeps only which ones count as
outside content):

| Where Mimir runs | Folder |
| --- | --- |
| Desktop app (macOS, Linux) | `~/.mimir/files/chat-<id>/` (hidden in Finder: **Library → Open folder**, or Go → Go to Folder) |
| Desktop app (Windows) | `%USERPROFILE%\.mimir\files\chat-<id>\` |
| `mimir server` | `files/chat-<id>/` in its data folder (`$MIMIR_HOME`, default `~/.mimir`) on the server |
| Docker | the same inside the container; on the host, in the volume mounted for Mimir's data |

**Memory → Files** and each file in the Library show the exact path and which machine it's on, and a bot's
`file_list` says the same, so you can ask a bot where it put something. (An AI tool may also show a "working
directory" of its own, like `~/.mimir/workspace`: that's only where it starts, and nothing is kept there.)

## The Library

**Library** (in the sidebar, on a phone under **More**, or Ctrl+K / ⌘K) holds what all your bots made for you, newest
first: the files in your chats' workspaces and in each bot's own folder, the cards pinned in your chats, files bots
sent you, replies you kept and saved comparisons. Filter by kind (All, Trackers, Files, Cards, Kept, Sent) or by bot, or type part of a name. Open
one to read it (Markdown as it's meant to look, a card's checklist you can tick, a photo as a photo, anything else to
download), copy it, open its chat, open its folder (desktop app) or delete it. Nothing from a guest's chat, a family
group, incognito or a chat API token is in it.

- **In a folder you chose for a bot** ([working folder](bots-and-chats.md#a-bots-working-folder)), only the files
  Mimir wrote there show, not the rest of your folder; **Open folder** shows you all of it.
- **Earlier versions.** A file or card a bot rewrote lists its earlier versions with their dates. Pick one to see what
  changed since (lines added and removed), and **Bring this version back**: what it replaces becomes an earlier version
  itself, so **Undo** (or bringing that one back) puts it as it was. A version written after reading outside content
  stays marked when it comes back; one whose origin Mimir didn't note (kept before the Library came) counts as outside
  content. A card brought back keeps the items you ticked.
- **Keep a reply.** Under a bot's reply in the app's chat, **Keep in Library** (on a phone, press and hold the reply)
  saves it as a Markdown file under `Kept/` in the workspace that bot uses in that chat, named after its first heading
  or line. It's the text you saw, without the files it sent. A reply from a run that read outside content is kept as
  outside content. Keeping it again opens the one you kept. Not in incognito chats.

**How long things are kept.**

| What | Kept |
| --- | --- |
| Files bots wrote, kept replies, cards | Until you (or a bot) delete them |
| Earlier versions of a file | The last 20 per file; they count towards the chat's 50 MB, and go when the file is deleted |
| Earlier versions of a card | The last 20 per card (only a bot's rewrite makes one, not your ticks); they go when the card is removed |
| Trackers and their private notes | Until you delete the tracker or its bot |
| Files bots sent | 60 days, then deleted with the photos (the Library says when each one goes) |

## Saved trackers

In the built-in chat, ask for a Markdown comparison table with at least three data rows and two columns.
Choose **Track this in Library**, name it and pick a column with a stable, unique value for each row.
For example, match by product ID if two shops can use the same name. The tracker saves the full table
along with the current filter, sort and stars. A chart made by the chart tool needs a separate Markdown
table to track its values.

Open **Library → Trackers** to see saved values. Filtering, sorting, charting and reopening the tracker
use no AI tokens. **Save view** keeps changes to your filter, sort and shortlist. **Private notes** stay
in the tracker, outside the bot’s instructions and spreadsheet exports. If an identifier changes, the old
note stays under the missing row until you choose where to move it.

The change list compares every row with the **Reviewed snapshot**, even when a filter hides it. Three
updates while you’re away still give you one comparison. Missing rows are listed separately from changed
values. Starred changes appear first. **Mark all reviewed** replaces that snapshot with the latest
successful one, including rows hidden by your current filter.

### Reviewing updates on Today

**Today → Tracker updates** lists trackers with changes since you last marked them reviewed. Open one
to see the differences in Library. Visiting Today or opening a tracker leaves the comparison intact.
A row counts once even if several cells changed. Reordering rows or returning to the reviewed values
doesn’t count as a change. A failed refresh leaves the last successful comparison in place.

Choose **Show on Today** in each tracker. **All changes** is the default. **Starred rows only** uses
your saved shortlist, including starred rows missing from the latest check. After changing stars,
choose **Save view**. **Off** hides the tracker from this list. These choices leave refresh schedules,
routine delivery and notifications alone. The tracker entry on Today shows counts and check status
without copying row values or private notes.

In **Library → Trackers**, select **Only trackers with changes** to see all unreviewed trackers,
including any you hid from Today. You can also press **Ctrl+K** (**⌘K** on Mac) and choose
**Review tracker changes**. To open a specific tracker, type its title. Finding or opening it leaves
your reviewed snapshot in place.

### Refreshing trackers

- **Manual update.** On a new table from the same bot, choose **Track this in Library** and select the
  existing tracker under **Save to**. Keep the column headings and their order the same.
- **Automatic refresh.** Link an existing recurring routine from that bot, or create a daily or Monday
  Quiet routine. For a new routine, write the instructions yourself, including where to look and which
  columns to return. Review the schedule, permissions and potential AI usage before enabling it.
  The new routine logs results in Activity. An existing routine keeps its delivery settings.
- **Failed check.** If the routine fails, needs approval, returns duplicate identifiers or omits the
  matching table, you’ll still see the last good values with their timestamp. Rehearsals never update a tracker.
- **Stop refreshing.** Disconnecting or deleting the tracker pauses a routine created for it. A routine
  you linked separately keeps running. Manage or delete the routine itself in **Routines**.

## Changing and removing

- **Edit** a memory in place; the previous wording is kept under *earlier version*.
- **Under a reply**: a quiet line says what it used ("2 memories · 1 skill · read 3 pages"). Open it for the memories
  recalled for that reply, each with **Edit** and **Forget**, plus the skills it read and the pages it opened. In the
  messaging apps, `/why` lists the same for the bot's last reply. Standing memory is in every reply, so it isn't listed.
- **Move to background** takes it out of standing memory without deleting it (search still finds it).
- **Forget** hides it but keeps it under *History*; **Erase** (in History) deletes it and its earlier versions for good.
- **Import** takes text pasted from another assistant ("List everything you remember about me") and turns it into
  suggestions, skipping what you already have and anything that looks like a key or password. When Claude Code, Codex,
  Hermes or OpenClaw is set up where Mimir runs, **Import** also offers **From Claude Code** (etc.): one click reads its
  memory files (`~/.claude/CLAUDE.md` and Claude Code's per-project memory; Codex's `~/.codex/AGENTS.md`; Hermes'
  `USER.md` and `MEMORY.md`; OpenClaw's workspace `USER.md`, `MEMORY.md` and `memory/`) into suggestions. That agent wrote them, often after
  reading repos, pages or mail, so they count as outside content: new memories only (never a change to one you have),
  *unconfirmed* even after you accept them, until you mark one **Looks right**. Its own `SKILL.md` files go
  into skill proposals (Codex's and Hermes' bundled skills are left out), and its cron jobs into routines that start **paused**:
  resume one to accept it. Imported routines get no extra tools and count as outside content, like a routine a bot made
  after reading a web page. Only cron schedules come over (not one-offs or intervals), on Mimir's clock; one set for
  another time zone says so. OpenClaw's and Hermes' profiles come in with the same click, and a `SOUL.md` is offered
  as the bot's role instead of becoming memories. Nothing is read through a link (a linked file or folder in those
  folders is skipped), and what looks like a key or password in a memory file is hidden before the text goes to the AI.

## Suggestions from your email and calendar

**Settings → Get to know me** shows up once your email or calendar link is connected, and runs once. Your first bot's
account gets the senders, subjects and dates of the last 30 days of your inbox and your calendar from a month back to
two weeks ahead (titles and who's invited), with no tools: it can't read an email's text, write, send or mark anything.
It proposes up to 15 new memories (people you work with, recurring meetings, upcoming deadlines). They arrive as
suggestions in the Memory tab, never as memories. Because they come from other people's words, they only add (never
change or retire a memory you have) and stay *unconfirmed* even after you accept them, out of the bots' standing
instructions until you mark one **Looks right**.

## The daily tidy-up

Once a day, after a quiet half hour, your main bot (Settings → Main bot; the first bot unless you pick another) reviews memory against recent conversations
and **suggests** changes: remember a new fact or habit, update an outdated one, forget a finished task or a duplicate,
move something rarely relevant to the background. Suggestions appear at the top of the Memory tab with a reason;
nothing changes until you accept. *Tidy up now* runs it on demand; a dismissed suggestion isn't proposed again for 90
days, and neither are lookalikes: one like a suggestion you dismissed says so on its card ("You dismissed a similar
one on 3 Oct"), and after two similar dismissals that kind isn't shown at all (imports excepted). It runs on your first bot's AI account; **Settings → General → Model for the memory tidy-up** can point it at a
cheaper model (e.g. `haiku`, `gpt-5-nano`), which matters on pay-per-token keys. The setting belongs to the kind of
account the memory bot uses (a Claude model name means nothing to a local model); a failing tidy-up retries after an hour.

**It learns from corrections.** When you push back on a reply ("no, I said one sentence"), stop a reply, or deny an
action, that's noted. So is asking nearly the same thing again within ten minutes (in any language), a hint the reply
missed, though weaker: it never counts against a memory, and the tidy-up uses it only next to a correction or your own
words. Correcting a routine's result ("skip the crypto stuff") is noted with the routine it's about, so the suggestion is
a preference for that routine ("When doing the tech news briefing, …"), not for everything. Two of those bring the tidy-up forward (after 10 quiet minutes, at most hourly). It proposes a
"When …, …" preference from them only when the same correction happened twice or you stated the rule yourself, and it
quotes the evidence. Each reply remembers which memories it looked up; when you correct it, those memories count a
*corrected after use*, and so do standing preferences your correction is about (they shape every reply, so they're
never "looked up"). A memory that keeps steering replies wrong shows up with a proposed fix. Memories reach your bots
with the date they were saved, so an old fact can be weighed against a newer one.

**A correction carries over to similar requests.** When you ask something like a request you corrected before (most
of the same words), the bot sees what you asked then and what you said ("Too long. Three short bullet points, no
intro."), so it doesn't make the same mistake again, even before any preference is saved.

**New facts update old ones.** The tidy-up checks each memory saved since its last run against the rest. When a new
one makes an older one outdated, directly ("moved to Utrecht" vs "lives in Amsterdam") or as a knock-on ("broke my leg"
vs "cycles to work"), it suggests updating the older one or moving it to the background, naming the new memory. It
never suggests forgetting one for this, so the history stays.

**Check before accepting.** On a suggestion, *Check* replays your past corrections that look related, each once with
the change and once without, and a judge that isn't told which is which says whether each reply still has the problem
you corrected. It says, for example, "Fixes 2 of 3 past corrections about this; 1 was already fine without it", so a
change your AI no longer needs shows as such. It uses your AI account for a few short replies (sent all at once, then
judged), so it runs only when you press it.

Accepted preferences have **Check** too (on the memory). It replays on your memory bot's own model, not the cheaper
tidy-up model, so after switching models you can see whether a preference is still needed: one that fixes nothing the
new model doesn't already get right offers *Move to background*.

## Learned this week

The Memory tab lists what was saved without you typing it (by a bot, an accepted tidy-up, an import) since you last
looked, each with **Undo** (which also brings back the version it replaced), plus a trend line: corrections per 10
messages against the weeks before, corrections that **repeated** an earlier one (the same kind of request corrected
again: what learning should bring down), **"I told you"** corrections (something a bot should have remembered), denied
and stopped actions, failed actions, suggestions accepted, and how many learned memories you **took back** with Undo
(how often learning gets it wrong). Once a week at
your digest time, each Telegram, Slack or Discord chat gets the same list (a new chat's first one comes a week
after it starts); reply `/undo 2` to take one back.

A memory a bot saved shows the message of yours it came from ("You said: 'I might start going to the gym on
Mondays'"), so a passing remark saved as a firm fact ("goes to the gym every Monday") is easy to spot.

## Skills

Procedures your bots follow step by step (the ones they learn from tasks that went well, the ones you teach, and the
ones from Mimir's library) have their own page: [Skills](skills.md).
