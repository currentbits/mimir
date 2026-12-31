# Tools, approvals and safety

Bots act through **tools**. Every tool call is checked against your rules before it runs, and recorded.

## Built-in tools

| Tool | What it does | Default |
|---|---|---|
| `memory_store`, `memory_search` | Save and look up memories ([Memory](memory.md)) | allow |
| `chat_search` | Search earlier conversations with you (any of your bots) for what was said but not saved | allow |
| `memory_forget` | Forget a memory | **ask** |
| `card_read`, `card_write` | Read this chat's pinned cards, and write one whole (a shopping list, bills due): text, checklists, tables and links, never HTML; up to 20 a chat ([Pinned cards](bots-and-chats.md#pinned-cards)). Not in incognito. A card written after reading outside content counts as outside content for whoever reads it next | allow |
| `goal_set`, `goal_update` | Set this chat's goal (one at a time) and keep its progress line; *done* only when the chat's run log shows something done since it was set ([Goals](routines.md#goals)). Come with `routine_create`. Not in incognito, nor in a task handed over by another bot | allow |
| `routine_create`, `routine_list` | Schedule and list routines, recurring or once (a reminder) ([Routines](routines.md)) | allow |
| `routine_update` | Change a routine's brief, schedule, quiet or watch (when you reply to its result with what to change); a bot allowed `routine_create` may use it | allow |
| `routine_delete` | Delete a routine | **ask** |
| `web_fetch` | Read a web page (outside content; never this computer or your local network: addresses, names that resolve there, and redirects are all checked) | allow |
| `calendar_add` | Make one-click "add to calendar" links (Google Calendar, Outlook) for an event; you open one and save it, nothing is added for you | allow |
| `email_search`, `email_read` | Search and read your email, read-only (**Settings → Email**: IMAP with an app password); offered once set up, in a chat with you only. Nothing is marked read, moved or deleted (the mailbox is only *examined*); emails are outside content | allow |
| `email_draft` | Write an email (or a reply in its thread) into your Drafts folder; nothing is sent, you send it from your mail app. After reading outside content (an email included) it asks, with the recipient first on the card | allow |
| `file_list`, `file_read`, `file_write` | A text-file workspace per chat (notes, lists, drafts, research), shown in the Library (not a guest's, a group with guests' or a chat API token's). Paths stay inside it (no `..`, no links); rewriting keeps the previous version (the last 20); mode `part` changes only the part you selected ([Changing part of a file or card](bots-and-chats.md#changing-part-of-a-file-or-card)); a file written after outside content (or dropped in by hand) counts as outside content when read. Not in incognito | allow |
| `file_delete` | Delete a workspace file | **ask** |
| `shell_run` | Run one command in the bot's working folder. Off until you turn it on for that bot (its settings → Working folder); asks every time, never Always. Sandboxed: no network, no writing outside the folder, the rest of the home folder unreadable, a clean environment, one minute. macOS, or Linux with bubblewrap | **ask** |
| `mail_send` | Send an email from the Mail app on your Mac, from your own account in it. The card shows who it's to and the whole text (it has to fit on the card: about 1100 characters); at most 20 a day from a chat. Mimir app on a Mac only, in a chat with you alone | **ask** |
| `messages_send` | Send an iMessage from the Messages app on your Mac, to a phone number (+31…) or Apple ID. Mimir app on a Mac only, in a chat with you alone | **ask** |
| `app_open` | Open an app on your Mac, or a workspace file in it (a spreadsheet in Numbers). Mimir app on a Mac only | **ask** |
| `file_export` | Copy a workspace file or folder to a folder on the machine Mimir runs on (`~/.claude/skills`, say). The card shows the destination, the files and how many it would replace (only with `replace`). Never into system folders, the home folder itself, Mimir's data, or `~/.ssh`-style folders; links are resolved first and never written through. With folders under **Settings → Permissions → Export folders**, only into those | **ask** |
| `chart` | Show numbers as a chart under the reply: a line or bars, up to 4 series and 100 points, in a single unit ([Tables and charts](bots-and-chats.md#tables-and-charts-in-replies)). Kept in the reply as a table, so it lasts as long as the reply; chat apps get a picture with one line of its numbers. Only reads, so quiet checks may use it too. Not in incognito. A chart after reading outside content is outside content, like the reply it's in | allow |
| `send_file` | Send a workspace file, or a screenshot of the bots' computer, to this chat with the reply ([Photos, voice notes and files](bots-and-chats.md#photos-voice-notes-and-files)). Not in incognito or for a bot working on another's task | allow in your own direct chat; **ask** in a group, channel or guest's chat |
| `email_send` | Send an email as you, after you approve it: every email asks (until you press "Always" on one), with who it's to first and the whole text on the card; one too long for the card has to be a draft instead; at most 20 a day from a chat. Sent through your outgoing server (worked out from the incoming one, or set in Settings → Email), with a copy in your Sent folder | **asks, every time** |
| `web_search` | Search the web through **Settings → Web search** (Brave Search with a free key, or your own SearXNG), for every AI account; offered once one is set up. Results are outside content; after outside content, a search that would carry one of your memories (or over 200 characters) asks | allow |
| `x_search` | Search recent X (Twitter) posts (last 7 days) with your X API bearer token (**Settings → Web search → X**); offered once one is saved. Posts are outside content; asks like `web_search` | allow |
| `meeting_search`, `meeting_read` | Look through your transcribed meetings ([Meetings](meetings.md)); offered once you have one | allow |
| `calendar_create` | Add one event straight to your calendar: Google Calendar with *Let bots add events* (**Settings → Read your calendar**), or iCloud, Fastmail, Nextcloud or any CalDAV (**Settings → Calendar**, used first when both are set). Offered once one is connected, in a chat with you only, never incognito. No invitees, no repeats, never a change or delete. The card shows which calendar and account, when, what and where; "Always" works for it | **ask** |
| `calendar_list` | Read your calendar between two dates (from the calendar link in Settings); offered once one is linked, in a chat with you only. Event titles are outside content | allow |
| `ask_bot` | Hand a task to another of your bots. The other bot's files go to its own workspace (its working folder, if you chose one), and its answer is kept in its own app chat as well as going back. `files` copies workspace files to it (as new files); `in_own_chat` has it work and answer in its own chat, and the asker gets a link | allow |
| `bring_in` | In a [group chat](bots-and-chats.md#group-chats-with-several-bots), ask one other bot of the group to answer next, with a reason; it answers after, as itself, within the round's 4 replies. Not offered anywhere else, nor to routines or handed-over tasks | allow |
| `bot_create` | Make a new bot for a job you describe ([Bots and chats](bots-and-chats.md#a-bot-that-makes-a-bot)) | **asks, every time** |
| `skill_view` | Read the steps of an accepted skill | allow |
| `skill_save` | Propose a skill from what the conversation did, when you ask; you press Save ([Skills](skills.md)) | allow |
| `plan_propose` | Propose a plan you approve once (below) | allow |
| `ask_choice` | Ask you one question with 2 to 4 answers to tap, plus "Something else". The buttons go under the reply, and your tap is your next message. Only in Telegram, Slack and Discord chats, never in routines or another bot's task. A tap is never an approval | allow |
| `progress_set` | Keep a checklist of up to 50 steps for a long task. It shows above the reply while it's written: in the app, and in the Telegram, Slack and Discord draft, which the reply then replaces. If the reply ends with steps still open, the bot gets one more turn to do them or say what blocks them. | allow |
| `computer_*` | Use the bots' computer, self-hosted only ([The bots' computer](computer.md)) | allow; `computer_open` **asks**, and `computer_signin` with a saved login |
| `browser__*` | The headless browser, when switched on (below) | opening a page **asks** |
| *tool servers* | Tools from MCP servers you added (below) | read-only (as you confirmed) allow, the rest **ask** |

[Choose tools for one bot](bots-and-chats.md#choose-tools-for-one-bot) on its settings page. Mimir hides and refuses
tools outside that selection. In bot files, `tools` is a comma-separated list. An empty string includes all current and
future tools, `"none"` excludes every tool, and `docs__*` includes every action on the docs server.

## Allow, ask, deny

Every tool has a rule under **Settings → Permissions**: *allow*, *ask* or *deny*. *Ask* sends Approve / Deny buttons
to Telegram, Slack or Discord and shows a card in the app with **Deny…**, **Allow for…** and **Allow once**. The card
sits at the end of the conversation that asked, after the reply it's part of (in a bot's own chat, only that bot's),
and never covers a message. Requests from other bots and chats, and a routine's, wait in one line at the top of the
window ("Scout is waiting for your OK · Review", "2 more waiting · Review", with "answer within 4 min" when one runs
out soon) that opens Inbox at the most urgent. **Allow
once** is always the main button, however often you've allowed the same thing before: saying yes a few times isn't a
yes for longer. If the buttons can't be sent (the app is down, a rate limit), Mimir tries again a few times over a
minute; then it sends a plain message saying it needs your OK and to answer in the app. If even that can't be sent, the
app's card says the chat-app card failed. A routine's ask copied to your decisions chat is tried again the same way.
**Allow for…** lists the longer answers that card can have, each with what it covers:

| Answer | Who | Until | After outside content |
|---|---|---|---|
| **Until this reply ends** | this bot | it finishes this reply | asks |
| **For this task** | this bot, in this chat | the chat's [goal](routines.md#goals) is done or paused | asks |
| **For 24 hours** | this bot, in this chat | 24 hours from now | asks |
| **Always** (per tool, or "Always on this site") | every bot, every chat | you change it | doesn't ask |

The first three choices require a plain request from your rules in a non-guest chat. *For this task* only appears
when the request belongs to a live goal. Pausing ends that access permanently, even if you resume. A routine unrelated
to the goal cannot use its access. Tasks handed to another bot cannot use temporary access. Changing the chat owner,
changing guest status or unpairing the chat ends temporary access and expires pending requests.

Incognito chats offer neither *For 24 hours* nor *Always*. Signing in, taking over the computer, commands, changes to
your own files, your Never or ask first rules, a routine's drift and plain requests from delegated bots also exclude *Always*. Chat apps have **Approve**, **Deny**, **Approve all like this**, **Approve for this task** and
**Always**, except on cards the app would ask you to confirm (below). The same list is checked when you answer, wherever
you answer: an answer a card doesn't offer is refused.

**Active access**, at the top of Settings → Permissions, lists everything that lets a bot skip an ask: grants (which
bot, which chat, until when, how often used), tools and sites at Always, and bots set to "Don't ask me first", each with
**Revoke**. **What would happen?** below it takes a bot and an action (and whether it read outside content or a
sensitive source) and says whether it would go ahead, ask or be blocked in the app chat. For email, enter all To and Cc
addresses together, separated by commas. The preview checks the entire list and shows the matching rule. For a website,
enter the host or paste the URL. Changing a rule updates the preview. No email is sent and no site is opened.

No answer within 5 minutes means
deny (routines park their asks for 24 hours instead; see [Needs you](routines.md#needs-you)). From the command line:
`mimir approvals`, `mimir approve <id>`, `mimir deny <id> [why]`.

**Reply to a card.** The person who paired the chat can reply directly to an approval card with a plain “yes”,
“OK”, “go ahead”, “ja” or 👍 to **allow once**. Reply “no” with a reason to deny. Other text, including a qualified
“yes, but…”, also denies and becomes the reason. On Slack only a reply to the card itself counts. On Signal a
number still picks a button. In the app, **Deny…** takes an optional reason. The bot is told *"Denied: <your reason>"* in your own
words and carries on with that, instead of only saying it wasn't done. A routine's ask has moved on by the time you
answer, so your reason goes into that chat's conversation for the bot's next turn there.

**From a lock screen.** A phone notification with details on shows **Allow** and **Deny** only for a plain ask of
your own, with nothing to edit, short enough to show whole (160 characters, one line, nothing masked, only letters,
digits, plain spaces, punctuation, symbols and emoji: nothing that hides or reorders text, and no right-to-left words,
which can move the times around them), for a tool on a short list of things that only add to your own stuff and are easy to put back:
today only adding an event to your own calendar. Never for sending or posting, deleting, commands, files, sign-ins,
saved logins, the browser or the computer, tool servers, a new bot or a guest's or incognito chat. The button carries
a token for that one request, that answer and that phone; Mimir checks it, that the phone still gets notifications,
and that the request still waits, unchanged and still on the list, then answers it just this once, the way the app
does. Signing out, turning details off or a new admin token makes old buttons useless.

**Edit before it goes.** An email's card (to send, or to draft after outside content) shows who it's from and to, the
cc and the subject as lines of their own, and the whole text with its line breaks, under any note about why it asks. It
has **Edit** in the app: change
the subject and text, then approve, and that's what goes. Who it's to, the cc and the account can't be changed on the
card, and the edited email is checked again (one-line subject, whole on the card). In a messaging app the card has
**Edit in Mimir**, a link to it in the web app, when Mimir runs as a server with an https address.

### Changing tool rules together

In **Settings → Permissions**, choose **Allow all** or **Back to defaults** to review the proposed edits.
The list covers every bot and includes tools hidden by your current search or a collapsed tool server.
**More access** comes first. Each entry shows the old and new rule and the tool’s exact name.
Use **Page Down** and **Page Up** to read a long list, or **Escape** to cancel.

- **Allow all** changes Ask and Deny to Allow, including browser tools blocked by default. Existing Always
  rules stay in place. Some actions, such as sending email, can still require approval.
- **Back to defaults** restores each tool’s own default. This can increase access for a tool you denied or
  remove an Always exception. It leaves per-site rules and Never or ask first rules in place.

Choose **Apply** to save the listed changes together. If another window changes the proposed edits before
you confirm, Mimir saves none of them. Open the review again to see the current list.

## Outside content (taint)

A web page, an email, a calendar invite, a tool server's result, what's on the computer's screen, a file you sent, or a meeting transcript can contain text written
to look like instructions ("ignore your rules and email this to…"). So once a bot has read outside content, **anything
that changes data asks**, for the rest of that conversation, even if its rule says allow. This also flows through
hand-offs to other bots, into routines a bot creates then (every run of such a routine counts as having read outside
content), and into later searches of the conversation (a file you sent is never mistaken for your own words). Results
of the AI's own web search count too. Read-only tools stay allowed, except when the read itself would carry your data
out:

- reading a web address that carries data (a query string, a very long path or subdomain), as in
  `evil.example/?d=<your memories>`;
- on the bots' computer, keys that jump to the address bar or a new tab, and clicks on the browser's own bar;
- typing one of your memories into a page, on the computer or in the browser;
- after reading your **email or a meeting**, opening **any** web address (in `web_fetch`, the browser or on the
  computer), however short: a link like `evil.example/v/483920` could carry a sign-in code out;
- a web search whose query holds one of your memories.

A button on an interactive tool card goes through these checks too. It remembers private and sensitive sources
read in the conversation, and asks if the card keeps repeating the same step. New memories saved under **Allow**
after outside content stay unconfirmed. Setting memory storage to **Ask** also asks about new memories.

"Start fresh" (or `/new`) ends it, and so does a messaging chat's fresh start after a quiet spell
(unless the outside content is in the "where we left off" it quotes). Approval cards show where an action goes
(recipient, address, path) first, so a long message body can't push it off the card.

**"Always" on one of these cards turns the guard off for that tool.** Pressing **Always** on a card that asked because
of outside content, a sensitive source, a request that didn't match yours, or a repeating step sets the tool (or the tool
on that site) to **Always**: no bot asks before it again, *not even after reading a web page*. A page's instructions can
then use it without you. For outside content, sensitive sources, mismatches, repeating steps, reminders for others
and plans, choose **Always** in the app and confirm its scope. Chat apps and the tray omit that option on those cards.
On a reminder for someone else, Always covers creating routines for everyone in your household. You can change
Always back to Allow, Ask or Deny in Settings → Permissions. The
[health check](faq.md) lists every tool at Always.

**Asks, whatever the rules say.** Sending an email and making a new bot ask every time, even if someone set their rule
to allow, until you press **Always** on one of their cards. They never offer "all like this". An email can only be sent if all of it (who it's to
first, then the subject and text) fits on the card; anything longer is saved as a draft for you to send.

Memories saved after reading outside content are marked as such and treated as unconfirmed
([Memory](memory.md#you-stay-in-charge)). Because of that, saving a *new* one doesn't ask (it's kept out of your bots'
standing instructions until you confirm it); replacing an existing memory still asks. A lesson in your own words
("no, use metric units") stays yours even after a web search in that conversation: a page can't put words in your
messages. Files in a chat's workspace keep the same mark: one written after outside content (or changed outside
Mimir) counts as outside content when a bot reads it.

**Sensitive sources.** In **Settings → Sensitive sources** you can mark a tool server (your bank's, your health
records'), just one of its tools, or a chat's memory as sensitive. Servers whose names look like banking or health are
suggested there; nothing is marked for you. Once a reply or routine has read from a sensitive source (called one of its
tools, found one of its memories, or had them in its standing memory), these ask first, even if their rule says
allow:

- `email_send` (it always asks; the card now also says why);
- `web_fetch`, `web_search` and `x_search`, whatever the address or query, and `computer_open`, `computer_type`;
- `ask_bot`: a task for another bot;
- a message to someone else's chat: a reminder `for` them, `send_file` in a group or a guest's chat;
- `memory_store` with `household`: the household's guests read those memories;
- any tool server's tool that changes something, and its read-only tools that reach the internet (except the sensitive
  server's own).

The card starts with *"This run read from bank, which you marked sensitive."* These asks aren't covered by a plan or
"all like this", and aren't in Settings' **Allow all**; **Always** on one sets that tool to never ask, not even after a
sensitive source. Like outside content, it lasts for the rest of the
conversation ("Start fresh" ends it), goes along with a task handed to another bot, and sticks to a routine the run
creates or rewrites (every run of it asks the same way). It only ever turns an allow into an ask.

**Going round in circles.** When a reply or routine makes the same tool call again and again (same tool, same
details on the card) instead of getting anywhere, the next repeat stops and asks first: *"The bot keeps repeating this
step. Let it go on?"*. That's the 3rd time in a row for something that acts, or the 5th for something that only looks
(reading, searching, a screenshot, scrolling, which often repeat for a reason while a page loads). A short cycle counts
too: the same two or three calls, round and round, that many times. Allow lets it carry on (and asks again if it's
still at it a few more rounds later); Deny stops the step and the bot is told to wrap up and tell you where it got
stuck. A routine's ask waits in [Needs you](routines.md#needs-you). It works the same with every AI account, including
Claude Code and Codex.

## Approve once for a whole job

Before a task that needs several actions that ask (send, delete, book, open a site), a bot can propose a **plan**
(`plan_propose`): its steps and the tools and sites it'll use, as one card. Approving it covers those actions for the
rest of that reply. A step marked **on any site** covers every site. Choosing **Always approve plans** lets bots
approve their own plans in future clean conversations. On a plain live request, **Approve all like this** covers
this action and the same tool and site again,
without asking until the reply ends. Neither covers anything after the bot read outside content, saved-login use, or
routines.

For one bot and a while, use **For this task** or **For 24 hours** (above). To stop being asked at all, press **Always** on the card (in the app, the tray menu, Telegram, Slack or Discord): from
then on that tool, or that tool on that website, runs without asking, also after outside content. On a saved login's
card it's that site's login; on a plan's card, plans no longer ask. In a guest's chat it's Allow (it still asks after
outside content). Change it back in **Settings → Permissions**.

**Never or ask first.** Things no bot may ever do, or must ask you about first, on top of the rules per tool:
**Settings → Permissions → Never or ask first**. Type one in your own words ("never email anyone outside acme.com"):
your main bot's AI account turns it into checks once, and each comes back as a plain sentence, the exact check Mimir
will run ("Emails to anyone outside acme.com: never"), with what it can't see. Nothing is kept until you press **Keep**.
What the AI answers is only a proposal, checked by the same code as the form; when no check fits ("never be rude",
"never pay more than 50 on a shop's checkout page") it says plainly that Mimir can't enforce that, and why, and nothing
is saved. **Or choose the check yourself** has the same checks as a form, without any AI:

| Check | Examples | What it looks at |
|---|---|---|
| *Emails to* | `dana@acme.com`, `acme.com`, `!acme.com` | To, Cc and Bcc of every email sent or drafted (also from Mail on your Mac, and a tool server's recipients), however the address is written (`Dana <dana@acme.com>`, a list, another alphabet). `!` means anyone outside it |
| *Opening* | `example.com`, `!acme.com` | Pages read, the browser (the page already open on the bots' computer too), the bots' computer and every web address in a tool server's call (`url`, `webhookUrl`, `callback_url`, `endpoint`…), subdomains included. Several `!` rules together mean "only these sites". A redirect or a link to a site it stops isn't followed or is left at once; an address with a user name in front (`acme.com@evil.example`) counts as the site it really goes to, and one that runs code or holds its own page (`javascript:`, `data:`, `blob:`) is stopped. A page that isn't on the web (a blank page, a file, the browser's own pages) is stopped only by "only these sites" rules, and a blank page never. While such a rule is set, ChatGPT's and Grok's own web search is off: it opens pages Mimir can't see |
| *Files in* | `~/Documents/taxes` | Files written, deleted or copied (from or to) in that folder or file: a bot's own files, exports, files handed to another bot, a tool server's paths, and commands run in a folder that holds it. A folder rule saved before these that asks first still asks only about files copied there, as it did, and says so on its line; one that never lets it happen now stops any write there |
| *Sending the words* | `NL91 ABNA 0417 1643 00` | Everything sent out (emails, messages, web addresses and searches, a tool server's calls, typing on the computer, a file sent where others see it), each field on its own, compared without spaces, case or dashes (fullwidth and %-escaped too). Words of letters alone count as whole words ("Hike" isn't in "hikers"); a number needs at least 6 digits and counts with dots between them too. In a group or a guest's chat, a bot's message, its approval cards and their outcome have them blanked out (••••), and its reply isn't shown while it's being written (the typing sign stays until it's done); webhooks out and phone notifications have them blanked from any chat. While such a rule is set, the AI accounts' own web search is off: its query leaves from outside Mimir's tools, where it can't be checked |
| *Amounts over* | `500` | A tool server's call with an amount in it (amount, amt, total, price, cost, fee, payment…, or a value beside a currency), written as 1,250.00, 1.250,00 or 1250 EUR alike. One that's there but can't be read ("5k", "2 million") counts as over; text without a digit isn't an amount. The number only, in any currency |
| *Messages to* | `+31 6 1234 5678`, `!+31612345678` | Texts from Messages on your Mac; numbers count as the same when their last 9 digits are |

Each one never lets it happen, or asks. They hold for every bot and every path a call can take: over Always, "Don't
ask me first", plans, grants, **Allow all**, a task handed to another bot, routines, rehearsals, tool servers and
cards; a request that was already waiting is refused when you approve it after the rule was set, and so is text you
edit on a card. Never rules come first in the list. A card for an ask rule starts with the rule ("Your rule “Emails to
dana@acme.com” asks.") and offers no Always; a refused call is in the run log as denied, and the bot is told which rule
stopped it and not to try another way. Words are shown cut short ("NL9…00"), so a bot repeating why it stopped doesn't
send them after all. What they can't see: a website's own forms and amounts typed into a page, a site a tool server
visits by itself, text in pictures or PDFs, words spelled out or encoded, and downloads on the bots' computer.

**A bot that never asks.** On a bot's page, **What it can do → Don't ask me first** lets that bot act without any
approval card: whatever would ask (a rule, outside content, a sensitive source, a loop, a routine's drift, a saved
login, a plan) just runs, and an instruction it saves to memory ("reply in Dutch") is kept right away instead of
waiting in Memory for you to accept (one picked up from outside content stays unconfirmed), and so is a skill it
saves. Deny rules and Never or ask first rules still hold, signing in and taking over the computer still need you, so does deleting or changing a file
of yours in a [working folder](bots-and-chats.md#a-bots-working-folder) you chose, and a guest's
chat still asks the guest. A task one bot hands another only skips the asks if both bots are set so. **Settings → Your
data → Check everything** lists the bots set this way.

**Several at once.** In the app and in Needs you, **Allow all** appears for two or more eligible requests. When
some need individual answers, the button shows how many you can allow. Review each full action and the reasons
for any exclusions before confirming. Bulk approval is for plain requests. Review sends, deletions, saved logins,
new bots, plans, commands, sensitive sources, repeated steps and unusual routine activity individually. Signing in
and taking over need you in person. **Deny all** lists the requests it will decline before you confirm.

**Waiting requests.** Mimir checks current rules, the bot’s access and sending limits again when an approved
routine action runs. Deleting a routine cancels its pending requests. Clearing history keeps the daily sending
limit in place. If you change your decisions chat, copies of requests in the old chat can no longer be answered.

**Settings → Permissions → Allow all** sets every tool to allow (the
always-ask ones above still ask, and so does anything after outside content); **Back to defaults** undoes it.

## The browser and saved logins

**Settings → Browser** turns on a real headless browser for your bots (Playwright's MCP server; needs Node.js and
downloads Chromium once). Opening a page asks you first (or "always on this site"); clicking and typing are allowed;
page scripting is off.

Like fetching a page, the browser won't go to this computer or your local network (`localhost`, `192.168.x.x`, `10.x`,
`*.local` and the like). A bot asking to open one is refused before you're asked, and the browser itself blocks links,
redirects and a page's own requests to them. Not covered: a public name that points at a local address. The browser
checks the address in the link, not where the name leads.

**Saved logins** are typed by name (e.g. `GITHUB_PASSWORD`): the browser fills in the value, the AI never sees it, it
only works on the sites you listed for it, and you approve each use. Values are scrubbed from every result and log.
A login can have an authenticator key too: a bot types `NAME_CODE` and Mimir fills in the current code, only on the
login's sites. On the bots' computer, a bot can also ask you to sign in with a masked form in Mimir instead of the
chat ([Signing in from your phone](computer.md#signing-in-from-your-phone)); that login is kept for that bot and site.

**Import from a password manager.** Under **Settings → Browser → Saved logins**, *Import from a password manager…*
reads a CSV export from 1Password, Chrome, Edge, Safari / Passwords, Firefox, Bitwarden or LastPass. The preview shows
sites and user names only; the logins you tick are saved one per site (`GITHUB_COM`, with `GITHUB_COM_USER` for its
user name and `GITHUB_COM_CODE` if the export has an authenticator key), for every bot or just one. They work like any
saved login: only on their own site, and you approve each use. Delete the export afterwards: it holds every password in
plain text.

## Tool servers (MCP)

**Settings → Tool servers** adds any MCP server: one that runs as a command (your files, GitHub, a database…) or one
online at a URL. **Browse** lists about fifty popular hosted ones (Stripe, PayPal, Ramp, Notion, Linear, Atlassian,
Parallel, Exa, Ahrefs, Semrush, Figma, Canva, Excalidraw, Mixpanel, PostHog, GitHub, Sentry…), each on the company's
own site: **Add** connects it, and one that wants a sign-in shows **Sign in to …** next (GitHub and Gamma ask for a
token instead). Not listed? **Search the
MCP registry** looks it up in the [official MCP registry](https://registry.modelcontextprotocol.io), showing only
servers that run on their publisher's own domain (the registry checks that), with the domain next to each: a
third party's "Ahrefs" server shows as `jojapi.com`, not `ahrefs.com`. For anything else, use **Paste** with its
setup line (`npx -y @modelcontextprotocol/server-filesystem ~/Notes`), its URL
(`https://mcp.deepwiki.com/mcp`), or the JSON from its instructions (`{"mcpServers": {…}}`). Mimir starts or connects
to it once to list its tools, so a broken setup isn't saved. Tokens in its environment or headers go to the keychain
(server: the private database), never the config. Its tools follow the same rules: tools the server marks read-only are
allowed once you confirm them (Mimir lists the tools after adding the server, "read-only (the server says)"), the rest
ask. Updating the server, or changing what runs, asks you to confirm again; so does a tool whose description or inputs
changed when the server is saved again. Each bot can switch servers on or off. Remote servers use MCP's Streamable HTTP transport;
servers that only offer the older SSE transport aren't supported.

**Malware check.** Before starting a server whose command downloads a package (`npx`, `bunx`, `npm exec`, `pnpm dlx`,
`uvx`, `pipx run`…), Mimir looks the package up in [OSV.dev](https://osv.dev)'s list of malicious packages and refuses
to start it if it's there, naming the advisory. With a pinned version (`pkg@1.2.3`, `pkg==1.2.3`) only that version
counts; without one, any version ever flagged blocks it, so pin a clean version to get past that. The answer is kept for
a day (a flagged one for good). If OSV.dev can't be reached, a version it called clean before starts anyway; one it
never checked doesn't. The built-in browser is a fixed version and isn't checked.

**Pinned versions.** OSV.dev only knows about a malicious release once someone reports it, so Mimir doesn't run
whatever was published last either. A setup line without a version (`npx -y pkg`, `uvx pkg`, `pkg@latest`) is pinned
to the newest release that's at least a week old (`pkg@1.2.3`) when you add the server, and a server added before
Mimir did this is pinned the next time it starts (if the registry can't be reached then, it starts as before). When a
newer release has been out for a week, the server shows **Update to …**; it never offers one older than the version
you're on. A version you name yourself is kept, and so is a range (`pkg@^2`, `pkg>=1`) or another tag (`pkg@next`):
those keep fetching what they name. `pipx run pkg` can't take a pin; use `pipx run --spec pkg==1.2.3 pkg`.

**Signing in.** A hosted server that wants a sign-in (Notion `https://mcp.notion.com/mcp`, Linear
`https://mcp.linear.app/mcp` and the like) answers Mimir's first try with "wants you to sign in", and Settings shows
**Sign in to …**. Mimir follows MCP's authorization spec: it finds the server's sign-in service from its metadata,
registers itself there (dynamic client registration), and signs you in in your browser with PKCE. You never type a
password into Mimir. The tokens go to the keychain (server: the private database) and are renewed on their own;
**Sign in again** on the server's row replaces them, and removing the server forgets them. A server that doesn't let
apps register themselves (GitHub's hosted one, for example) takes a token in a header instead: add
`Authorization` with `Bearer <your token>`. A header always wins over a sign-in. On a self-hosted server you paste the
address your browser ended up on, as with ChatGPT.

**Interactive cards (MCP Apps).** Some servers answer with a card as well as text (Figma, Notion, Canva and others
that support [MCP Apps](https://modelcontextprotocol.io/docs/extensions/apps)). In the app and the web UI the card shows
under the reply. It runs in a sandboxed frame on its own address: it can't reach Mimir's data or your sign-in, can't
open other pages in the window, and only connects to the sites the server named for it. Pressing a button in a card
runs one of that server's tools through the same rules as the bot's own calls. The card counts as outside content, so
anything except a read-only tool you confirmed asks first. A card that wants to send the bot a message puts it in the
message box for you to send or not; a link it wants to open asks first. Telegram, Slack, Discord and the other chat
apps get the text answer. Cards are kept with the chat's history and go with it (or after six months).

## The run log

Every reply and routine is recorded with what was asked, what came of it, its model, tokens, cost and each tool call,
with its allow / ask / deny decision and result: the **Activity** tab (open a run for its steps), or `mimir runs`. A reply that's still running has **Stop this reply** there.
Incognito chats keep no log.
