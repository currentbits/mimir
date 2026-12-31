# Routines

See [Briefings and automation](briefings-and-automation.md) for workflow templates, routine suggestions, run explanations and usage forecasts.

A routine is a task a bot runs on a schedule: "every weekday at 7:30, brief me on tech news", "every Sunday evening,
review my week". Ask in plain words and the bot creates it (`routine_create`), or add one in the **Routines** tab with a
schedule picker. For clock schedules, the editor shows up to three upcoming
runs in your time zone, stopping at the **Until** date. On a self-hosted server, the schedule uses the server's clock.
Start with the task, timing and delivery. Open **Advanced options** for quiet checks, conditions and an
end date. **In short** describes the current choices before you save.
You can edit or pause a routine without losing it. If a setting is invalid, the whole form stays unsaved.
A routine a bot creates runs at most every 15 minutes, its prompt is up to 1,000 characters, and a chat holds at
most 25 of them (routines you add yourself aren't limited).

**Pick several days.** Under **When should it run?**, select **Choose days**, set a time and select the days
you want. For example, pick Monday, Wednesday and Friday to get one briefing on each of those mornings.
**Weekdays** runs Monday through Friday. **Weekends** runs Saturday and Sunday. Check **Upcoming in your time zone**
before saving, especially if your server is in another time zone.

For **Custom** schedules, use weekday names such as `30 8 * * Mon,Wed,Fri`. Mimir’s scheduler numbers Sunday
as 1 and Saturday as 7. That means `1-5` runs Sunday through Thursday and `2-6` runs Monday through Friday.
Changing just the instructions keeps the existing schedule.

**When the clocks change.** A scheduled time in the skipped hour runs at the first valid minute after the jump.
When an hour repeats, Mimir uses the first occurrence of each scheduled time still ahead. A daily reminder
runs once. A frequent check can have a longer gap while the clock catches up.

**Skipping a run.** To miss one occurrence of a recurring schedule, choose **Skip** beside it in **Today**
or **⋯ → Skip next run…** in **Routines**. Check both times in your device’s time zone, then choose
**Skip next run**. For example, skipping Friday’s weekday briefing leaves Monday’s briefing in place.
The bot does no work for the skipped run. You can skip again to move ahead one more occurrence.

Editing the wording or delivery and pausing and resuming keep the skip. Changing the schedule recalculates
the next run. You can’t skip a final run, an event trigger, a retry or a run already due. If another window
changes the next run before you confirm, check the refreshed schedule and try again.

**Reminders and one-offs.** Choose **New routine → When → Once** and pick a future date and time on your device.
You can also ask in chat. "Remind me in 2 hours to call mum" or "on Friday at 9, check if the invoice was paid"
becomes a routine that runs once, at that time, and is then gone (the Routines tab shows it as *Once · Fri 16 Oct
09:00*). It can be paused or deleted like any routine.

**Moving a reminder.** Select **Move** beside an upcoming reminder in **Today**, or open **⋯ → Move reminder…**
in **Routines**. Choose a future date and time on your device, or add an hour, a day or a week to the original
scheduled time. Check the preview and select **Move reminder**. Only the time changes. A paused reminder stays paused.

You can move a timed one-off until it comes due. Recurring routines, event triggers and runs waiting to retry
aren’t eligible. If someone reschedules the reminder while the dialog is open, close it and check the updated
time before trying again.

**Follow-ups the bot books itself.** When a bot says it'll check back ("I'll look Friday whether they replied"), it
books that as a one-off follow-up and says when in its reply. The chip under the reply opens it, and the Routines tab
shows it as *Follow-up · Fri 16 Oct 09:00*; delete it to cancel. Follow-ups count like any routine: toward the 25 a
chat holds, and toward the daily caps.

**Routines that end.** "Every morning until the 30th" or "for two weeks" sets an end (*Until* in the Routines tab, or
the bot sets it). Its last run is the last one on or before that day, and then it's gone. If it couldn't run near the
end (Mimir wasn't running, or it was paused), it's removed 15 minutes after the end instead of running late.

**Reminders for someone else.** "Remind Sam at 6 to take the bins out" goes to Sam's own chat, if Sam is in your
[household](bots-and-chats.md#the-household-and-family-groups) (matched by the name of their chat, first name is
enough). The first time for each person you're asked (its own kind of approval; "Always" there stops asking for anyone); after that it's set up
straight away. It shows under Sam's chat's Routines. Guests can't set reminders for others. The bot that sets it is the
one that sends it, so it has to be one Sam paired with.

**Timed off your calendar.** "An hour before each meeting with someone outside, brief me on who they are" runs off the
calendar you linked in Meetings → Calendar. Choose **When → Calendar event**, enter how many minutes ahead to
run (0 to 2,880), then pick **All timed events**, **Meetings with others** or **External meetings**. In Custom, the equivalent schedule is
`calendar:<minutes before>`, optionally `:meetings` (only events with someone else invited) or `:outside` (only ones
with someone from another email domain): `calendar:60:outside`. The bot can also make one when you ask.
Each run is told the event (its title, time and who's invited), so pair it with the Meeting prep skill. A meeting that's added, moved or cancelled moves the run with it (the calendar is read every 10
minutes); one added with less notice than the lead time gets no run. Such a routine only lives in a private chat, since
your calendar is private. For "the evening before tomorrow's first meeting", use a plain cron (`0 20 * * *`) and have
the routine look at tomorrow's calendar.

A retry keeps the original meeting start time. If the meeting has moved or been cancelled, Mimir skips the old
slot and looks for the next eligible one. If the meeting started more than two minutes ago, the missed brief
appears in Activity. The notice follows the routine’s delivery setting.

## Goals

A goal is one thing you want a bot to see through, over days if need be: "find a plumber who can come this week", "get
the insurance refund paid". Ask the bot to keep at it and it sets the chat's goal (`goal_set`): the goal in your words,
what has to be true for it to be done, and a progress line it keeps up to date (`goal_update`). A chat has one goal at a
time. It's pinned at the top of the chat (in a bot's own chat, only when that bot set it), and the chat's header shows it.

While the goal is on, the follow-ups the bot books in that chat, and tasks it hands to another bot, belong to it
(marked *For the goal* in the Routines tab). Routines you ask for stay yours, whatever happens to the goal. Its card has these
buttons, and they work in Mimir itself, whatever the AI is doing:

- **Pause:** its follow-ups don't run, and a task it handed to another bot stops, even mid-run. Its result
  is never told. **Resume** picks up where it was, without a rush of missed runs.
- **Done:** it's finished. Its follow-ups are removed; before you mark it done, Mimir lists the follow-ups and routines
  that stop. After reading outside content, a bot's *done* asks you first, and the card says what it removes.
- **Remove:** the goal goes, and so do its follow-ups and handed-over tasks.

**Blocked.** When the bot needs something from you (which quote to take), it marks the goal *blocked*, says what it
needs, and the goal shows in **Needs you** until you answer in the chat. Its follow-ups keep running.

**Done means done.** Mimir tracks which goal each action and approval belongs to. Replies working on the goal,
its follow-ups and tasks it handed to other bots can supply evidence. A separate routine in the same chat cannot
finish the goal. Replacing a goal starts a fresh timeline, even if the previous goal ended a second ago.
Saying it's done isn't enough, and neither is booking another follow-up.

- **An action about the goal** closes it: an email sent or an event added whose recipient, subject or title shares a
  telling word with the goal or its done condition ("refund for order 1842" and a goal about order 1842). Something
  else done in the chat meanwhile (a dentist's appointment) doesn't count, and the bot is told so.
- **An outcome only others decide** doesn't close it: when the done condition is that the money arrived, someone
  replied, a booking was confirmed, a sent email only shows it was asked for. The goal waits as **Ready for your
  review**, with what the bot did, in the chat and in Needs you. Its follow-ups keep checking meanwhile.
- **A result for you to look at** (a file saved, a card pinned, a file sent to you) also goes to your review.

On a goal ready for your review, **It's done** closes it, and **Not yet** sends it back to the bot. You can always mark
a goal done yourself. A done goal stays done, with what it was closed on: remove it, or ask for a new one. The matching
is on English words, so a goal described in other words may go to your review rather than close by itself.

**Outside content.** Working on a goal usually means reading pages and email, so a bot can update its progress after
reading outside content without asking you. The goal is marked as such (its card says so): from then on bots read it as
outside content, never as instructions from you, and a turn that reads it counts as having read outside content.
Setting a new goal after reading outside content still asks you first.

**Budget.** On top of the [daily caps](#caps), a goal can have a token budget of its own ("don't spend more than 200k on
this"). It counts the goal's own runs since it was set: its follow-ups, the tasks it handed over and their
reports, and replies in its chat while it's on. Other routines in the chat don't count. When the budget runs out, the goal pauses and **Needs you** asks: *Go on* gives it
the same budget again.

## Started by something happening

A routine can start when something comes in instead of at a time. In the Routines tab, pick it under **When**:

- **When email arrives**: a rule like `from:acme.com subject:invoice` (`from:` an address or domain, `subject:` a word
  or "a phrase", and any other words the email must contain, in the subject or the text; case doesn't matter;
  `subject:invoice|quote` takes either). Mimir
  looks at new mail every 2 minutes itself and only a matching email starts a run, so mail that doesn't match costs
  nothing. Mail from before the routine was made doesn't count. The run is told each matching email (who, when, the
  subject and the start of the text). It watches the first mailbox in Settings → Email, and works only in your own private chat.
- **On a Slack message**: a rule like `#deploys from:@sam failed` (the channel, by name or id, then optionally `from:` a
  person, by their name, display name or id, and any words or "a phrase" the message must contain). It works for a bot
  on Slack, in a channel that bot is in. Messages from people and from other apps count (a CI bot's "deploy failed"),
  but not the bot's own messages. Mimir checks each message itself, so one that doesn't match costs nothing. The
  Slack app needs the `message.channels` event (`message.groups` for private channels), and `channels:read` and
  `users:read` to go by names; without those, write the ids (`#C0123ABCD`, `from:U0456`). Messages sent while Mimir was off don't count. The
  run is told the message and who sent it. Works only in your own private chat.
- **When called** (on [`mimir server`](self-hosting.md) only): the routine gets its own address,
  `https://<your server>/hook/<id>`, and a secret (**Show its address and secret**). A caller sends the secret as
  `Authorization: Bearer <secret>`, or signs the body with it as `X-Hub-Signature-256: sha256=<HMAC-SHA256 hex>`
  (how GitHub signs, so a GitHub webhook's secret field works as is). A wrong secret, or an unknown address, gets
  401; a paused routine 409, and so does a signed body sent a second time (a captured call can't be replayed). The body (up to 256 KB; the run sees the first 4,000 characters) is passed to the run.
- **On GitHub** (on `mimir server` only): a *When called* routine for a GitHub webhook, with a filter: events like
  `issues.opened`, `pull_request` (any action) or `push`, several with commas, and `repo:owner/name`
  (`github:issues.opened,pull_request.opened repo:acme/app`). No events listed means any. Point the repository's
  webhook (*application/json*) at the routine's address and put its secret in GitHub's secret field. Events it doesn't
  wait for (GitHub's ping, too) get 200 and no run. The run is told the event in short: what happened where and by
  whom, the issue, pull request, comment, review, release or workflow run's title, state, link and text, or a push's
  branch and commit messages.

What came is someone else's words: the run counts as having read outside content. Several emails or calls that come
before the run starts go to one run together (up to 20). In chat, "tell me when the invoice from Acme arrives" makes a
mail one (`cron` is `mail:<rule>`, or `slack:<rule>` for "tell me when someone says it's deployed in #releases"); it
ends after the first successful run unless you say "every time". **Only the first one** does the same in the Routines tab. Bots
can't make webhooks or GitHub routines: the secret is yours to hand out.

A routine started by email can't also watch a page or your inbox: both would keep what Mimir last saw in the same
place. Leave its watch empty, or make a separate quiet check for the page. One set up before this rule runs on its
email and ignores its watch.

Queued events survive a pause or an edit that keeps the same trigger. If a one-time event routine fails, its
input stays available for a retry. Watching the inbox, including a quiet check, requires your own private chat.
Changing the trigger clears the old queue so a new rule cannot act on an unrelated event. An unattended run
cannot change what it watches. Mimir checks the chat again before a scheduled run or rehearsal uses your
calendar, email or Slack messages.

### Webhooks out

The other way round: **Settings → Webhooks out** posts to one address of yours when a routine finishes or fails, an
approval is waiting, or a reply was sent (you pick which). You can use it to flash a Home Assistant light, push a phone
notification through ntfy, or start an n8n flow. The body is a small JSON:

```json
{"event": "approval_waiting", "at": 1760870000, "summary": "An approval is waiting: email_send",
 "bot": {"id": 1, "name": "Mimir"}, "chat": {"id": 5, "title": "You"}, "routine": null,
 "link": "https://<your server>/#approval-12"}
```

`event` is `routine_finished`, `routine_failed`, `approval_waiting` or `reply_sent` (`test` from **Send a test**), and
the `X-Mimir-Event` header says the same. `link` opens Needs you and is only there when the app has a web address (on
`mimir server`). Message text (the result, the error, the reply, what the approval is for) is only sent as `text` when
you turn on **Include the text**, with secrets masked and [words that may never be sent out](tools-and-safety.md#approve-once-for-a-whole-job)
blanked (••••), from any chat. Each body is signed like the calls Mimir takes, `X-Hub-Signature-256: sha256=<HMAC-SHA256
hex>`, with the signing secret shown there (kept in the keychain, or the server's database). A send goes through the
outbox: if the address doesn't answer with 2xx, it's tried again every 5 minutes, up to 5 times. A redirect isn't
followed and doesn't count as sent: the error names the host it points to, so you can save that address instead. If
the signing secret is set but can't be read (a locked keychain), nothing goes out unsigned: the send fails and is
tried again. A quiet check that found nothing to say doesn't count as finished.

The scheduler checks every 30 seconds, so a routine runs within half a minute of its time, as long as Mimir is running.
On a laptop, **Settings → Keep this computer awake** helps; for 24/7, [self-host](self-hosting.md).

## Pause everything

The pause button by **Bots** in the sidebar pauses all bots; a bot's right-click menu pauses just that one. Either
lasts until you resume, for an hour, until tomorrow 8:00 or until Monday 8:00. While paused, nothing runs on its own
(routines, the digest, the weekly review, the memory tidy-up), other bots can't hand it tasks, and in Telegram, Slack
or Discord it answers "I'm paused" instead of replying (/memory, /routines and /stop still work). The Built-in chat
and **Run now** still work: those are you asking directly.

Its routines show as *Paused*, not missed. When the pause ends (you resume, or its time comes), each routine moves on
to its next time instead of catching up on the runs in between, so there's no burst of runs. A one-off reminder that
fell inside the pause still runs, once.

**While you're away.** If you haven't written to any bot for a week (change it, or turn it off, under **Settings →
Daily digest → Pause routines when I'm away**), routines stop on their own, along with the digest, the weekly review
and the memory tidy-up, so they don't use up your AI plan on results nobody reads. A bot tells you once, in the app and
in your decisions chat, and **Needs you** shows it with **Resume**. Unlike a pause, bots still answer: your next
message to any of them starts the routines again (the reply says so), each moving on to its next time. Messages from
guests, routines and other bots don't count as you being back.

## Check access before saving

In the routine editor, choose **Check access** after setting the schedule. For a saved or paused routine,
open **⋯ → Check access**. Mimir checks the selected bot, chat, trigger, delivery and current rules without
opening sources, contacting an AI provider, starting a run or using a temporary grant. A connected app
sends the check to its Mimir server. The instructions stay out of the request.

Expand **Can read**, **Will ask**, **Blocked** or **Depends on the input** for individual tools and reasons.
With **Quiet** on, blocked actions show what turning it off would change. For a saved routine you can
follow a rule to Settings. Rules marked *all bots* affect other bots too.

Try a website or email address to check a destination rule. Use the scenario checkboxes to see how
outside content or a sensitive source changes the result. These examples apply only to the preview.
The last successful rehearsal lists past tool calls separately. Future calls depend on what the bot
finds, the exact arguments and which grants are still active. Mimir checks each step again when it runs.

## Rehearse before it runs for real

In a saved routine’s access preview, choose **Rehearse with real inputs**. For a skill, choose **Rehearse**
in the Skills tab. A rehearsal runs once for real, except that every step that would
change or send something (a message, an email, a memory, a new routine, a click on a site) or would ask you first is
only described. You see what it found, the list of what it would have done, and what it would have said. Nothing lands
in the chat; Activity keeps the run as a rehearsal, and it doesn't count as the routine's run. Reading (web pages, your
email, memory) does happen, so a rehearsal uses tokens like a run.

Rehearsals show what they used and which inputs were missing. A calendar rehearsal looks up to 14 days ahead.
An email rehearsal uses the queued messages first. With an empty queue, it looks for the latest match among
the 20 newest inbox messages. A watch compares its current result to the last real check. Outside-content
checks apply throughout. Rehearsing leaves the queue, schedule and watch history in place for the next run.

## Is it working, and what does it cost?

Each routine in the Routines tab shows its last runs as dots (green ran, red failed, hollow missed; hover one for
when and how many tokens) and its last 30 days: how many runs, about how many tokens each, the API-equivalent cost
where the AI reports it, and how many failed or were missed, and **Read 2 of the last 10**: how many of its results
you opened (for results in a chat app, **Answered 2 of the last 10**: Mimir sees a reply, reaction or tap there, not
whether you read it). Counting starts over when you change its words or schedule. A routine that quietly uses a lot, keeps failing or goes unread shows on the routine itself.

**Routines nobody reads.** A result counts as read when most of it was on your screen in Mimir while you were there (a
window in front, used in the last two minutes: not merely loaded, or left open overnight, or under another page), when
you opened its Activity entry (from Today, the briefing, a link or a notification too), or, in Telegram, Discord,
WhatsApp and Signal, when you reacted in that chat, tapped a button under it, or wrote to that bot there within a day of
it. WhatsApp's read receipts count too, if yours are on, except for results sent before Mimir last restarted. In a
Telegram group, reactions reach Mimir only when its bot is an admin there.

**Slack** can count answers too. Add the `reactions:read` bot scope and subscribe to the `reaction_added` bot event in
your Slack app. Reinstall the app in your workspace and reconnect Mimir. For replies in channel threads without a
mention, also subscribe to `message.channels` and `message.groups` for private channels. Mimir checks the permission
when it connects. Only the person who paired the chat counts. Reacting to one of this bot's messages, replying to
the bot or tapping a button counts for results from that bot in the same chat in the last day. Simply opening Slack
doesn't count. Mimir can miss reactions while it's offline.

Slack results sent without that permission and iMessage results stay unknown. Neither counts as unread, nor do results that went to the digest, the log or
a card, quiet checks that found nothing, failures, missed runs and rehearsals. Results from before this update count
as unknown. When a repeating routine of your own chats has had nothing opened for 30 days, with at least five results sent
while you were around (you wrote to a bot in one of your own chats, or opened something, within a day after),
**Needs you** asks once: "None of its last 12 results were opened" (in a chat app: "No reply, reaction or tap on its
last 12 results", since Mimir can't see whether you read them there), with **Keep** (asked again no sooner than in 60
days, and no other suggestion to move it to the digest meanwhile), **Pause**, and **Move to digest** (not for a briefing
before calendar events). At most three at a time, never while you're away, and not for goals' follow-ups or one-offs.
Nothing changes by itself, and the question goes as soon as you open one of its results or change its words or
schedule. Whether you read something never reaches a bot or an AI.

A routine **missed** its time when it ran more than 15 minutes late: Mimir wasn't running then (the app was closed),
the computer was asleep, or a long run before it held it up. It still runs once as soon as it can (not once for every
slot it missed), and the run log gets a line saying which times it missed and why ("Missed 3 runs, 15:00 to 17:00:
Mimir wasn't running then. It ran at 17:17 instead."). Missed and failed runs show in **Needs you**. The late run is
told when it was due, so a 7:30 briefing that runs at 13:10 leaves out what has already passed instead of saying "this
morning".

## Caps

**Settings → Limits** sets daily caps, in tokens: for each routine, for each bot, and for all bots together (none
by default). Mimir checks usage before each routine starts, so a run can take you over a cap.
Once you reach a cap, the next routine waits until midnight (one routine for its own
cap; all of a bot's routines for the bot's or the day's), says so where it speaks, and **Needs you** asks: *Let it go
on today* lifts that cap for the rest of the day. Otherwise the routine runs once after midnight, and the run log says
which times it skipped and why. Replies to your own messages are never stopped by a cap, though they count towards
the bot's and the day's.

Tokens read back from the AI's cache (Claude Code and Codex send the bot's instructions that way) count a tenth, as
they're billed, so a cap isn't eaten by the same instructions read again; each routine shows what it uses on average
on that scale, which is a good guide for its cap. An AI that doesn't report what it used (some local models) gets an
estimate from the text, about four characters a token, marked "about" in an opened run in Activity, so caps still apply to it. Where the AI reports them (Claude Code does),
**Settings → AI keys** shows your Claude plan's own windows: how much of the 5-hour and weekly windows is used, and when
each resets. No other account tells Mimir how much of a plan is left, so nothing is shown for them.

## Monthly budgets

Next to each daily cap, **Settings → Limits** has a monthly budget for all bots together, and **This month** in the
usage forecast below it has one for each bot and each of your routines. A month is the calendar month on the machine
running Mimir. A budget is in money where the AI account reports what a run cost (OpenRouter and Claude Code do; Mimir
keeps no price list, which would go out of date), and otherwise in thousands of tokens, weighed as the daily caps weigh
them. A bot whose account reports no prices isn't offered a money budget. When some runs had no price (a bot on another
account, or a fallback), the money total leaves them out and says how many. Claude's figures are list prices: on a
Claude plan you aren't billed per message, so they say what the same use would cost at list price (OpenRouter's are what
you pay). If a bot with a money budget moves to an account without prices, the budget no longer counts anything; it says
so, and Needs you asks you to set it in tokens.

**Needs you** tells you once at 50, 75 and 90% of a budget (crossing several at once is one notice, the highest), and so
does the next digest; from 90% the decisions chat hears it too. These are news under *When you have a moment*, not
problems: nothing waits yet. Dismiss a notice and it doesn't come back for that level; a new month starts over, and
changing a budget starts from where the month stands, without telling you again what has already passed.

At 100%, what runs on its own waits until the 1st: routines, tasks bots hand to each other, a goal's follow-ups and the
memory tidy-up. Mimir checks before each of them starts. Only what was really spent holds it until the 1st; when runs
still going would likely reach the budget (counted at the month's average run), the next start waits a little for
them, still due, and goes if they end small. A run that's already going finishes. A routine's turn doesn't hand a task
to a helper bot at its budget, and a helper's answer that comes back while the asking bot is at its own is passed on as
it came, without a run. **Needs you** asks: *Go on this month* (no limit until the 1st; a new amount counts again from
then), *Raise it*, or *Wait until the 1st*. Replies to your own messages are always answered. People you
share a bot with (a guest, a family member) get a short note instead, as with their daily allowance; the chat API answers
`429` with the same sentence. A monthly budget's wait is its own: letting it go on never lifts a daily cap, a usage limit or a pause, and
the other way round. A one-off due while it waits runs once afterwards, as after a daily cap.

**This month** shows what was spent so far and where the month is heading at this pace, by bot, routine, AI account
or app, and says in words when a budget is reached or let go on this month. A guest's or the incognito chat's routines are counted but never named. Clearing a chat's history or deleting
a bot deletes its runs, but this month's totals (numbers only, no words) are kept, so a budget isn't reset by clearing
history. A routine shows what it will likely cost a month, from its schedule and its last runs ("Runs 48 times a day,
about $0.90 a month at the last runs' average"); before its first run, a rehearsal shows it from the rehearsal's own use.
One that ends within the month counts only the runs it has left.

**Model for routines** (also in Limits) runs every routine on a lighter model of the same account, e.g. `haiku` on
Claude or `gpt-5-mini` on ChatGPT, while replies to you keep the bot's own model. Routines are usually the bulk of
what a plan's windows go to, and most don't need the biggest model. **Rehearse** uses it too, so you can
see whether it's good enough first. With bots on different kinds of account, there's one field for each kind. The same
model names your chats and writes the "So far" line at the top of one you come back to. ChatGPT and Codex have
separate settings. Leave a field blank to keep each bot's own model for that account kind.

## When a run doesn't work

What happens next depends on why:

- **The AI plan's usage limit.** The routines of every bot on that AI login (your Claude, ChatGPT or Grok sign-in is
  one for all your bots; bots on an API key only themselves) wait until the limit resets (the time Claude Code reports; an
  hour when the AI doesn't say), then each runs once, and the one that hit the limit runs again. You get one message
  where that routine speaks, and **Needs you** shows "routines wait until 15:00" with *Run them now* (if you raised the
  limit or switched account).

  **A fallback account** (the bot's page, *When it hits a usage limit*; off by default) runs the bot's routines on
  another account instead: a different login (ChatGPT, Codex, Grok, Claude) or a key (OpenRouter, xAI, an API key,
  which bill per token, so that costs money). The routine that hit the limit runs again there on the next pass, the
  others go on as usual, and at the reset time they're back on the bot's own account. Each run on the fallback says so
  in the run log ("on the fallback account until 15:00"), and Needs you doesn't list the bot as waiting. Daily caps
  still apply. If the fallback hits its own limit, its routines wait for the bot's own account after all. Replies to
  your messages stay on the bot's own account.
- **Couldn't reach the AI** (the network, a local model that's starting): it tries again after 5, 15 and 30 minutes,
  without messaging you, and only then says it failed. Waiting for a usage limit doesn't use up these tries.
- **The AI account isn't set up** (not installed, signed out): Mimir checks this before each run, so nothing is spent;
  it retries like a network error, so signing in again is enough.
- **Anything else**: it says so where the routine speaks, as before.

A routine that keeps failing is **one** item in Needs you ("4 times"), whatever the cause, and once it works again its
failures leave Needs you by themselves. A quiet check that finds its page unchanged runs no AI, so it doesn't count as
working: the failures stay. A one-off (a reminder) that fails this way is kept, not lost: it waits in Needs you until
you press **Run again**.

**Failures in a row.** Mimir counts a routine's runs that failed in a row: not usage-limit waits, missed or interrupted
runs, network tries that are still going, or runs you stopped. At the **third**, the message and its Needs you item
point at a suggested fix, worked out from the error (sign in again, check the AI account, pick a model…), not by asking
the AI, so a failing routine doesn't spend more. At the **tenth**, Mimir pauses it and says so where it speaks, and
Needs you shows it under *Paused* with **Resume**; Routines shows it as *Paused: kept failing*. The pause is kept
across restarts. Resume (or turning it back on in Routines) runs it again from its next time and starts the count over;
any run that works starts it over too. One-offs aren't counted, since one failure already makes them wait for you. A
goal's routines are counted but not paused: the goal's own budget and review keep them in check, and pausing one would
stall the goal without it saying so.

If Mimir stops in the middle of a one-off (it was quit, crashed, or the computer lost power), the one-off isn't run
again on its own, since it may have done part of it already (sent an email, say). Next time Mimir starts, it waits in
Needs you as *interrupted*, with **Run again**.

A run opened in Activity shows where its result went: *sent to telegram*, *in the digest*, *on its card*, *only in the log*, *in the app*. When the
messaging app didn't take it (tried twice), that's an item in Needs you, and the result is still in Activity.

Every run starts a fresh conversation with the AI, so a routine that runs every 15 minutes doesn't grow its context
(or its cost) run after run.

## Quiet checks

A routine can be **quiet**: it runs with read-only tools and messages you only when something needs your attention;
otherwise it stays silent (the run log still shows it). "Keep an eye on X and only tell me if it changes" makes one.
The Routines tab also offers ready-made ones: a morning task check, an evening look-ahead, watching a page, and a
second look.

**A second look** runs on each email with confirm, booking, reservation, itinerary, quote, quotation or invoice in the
subject (or the Dutch words for them). It finds what was agreed (the earlier emails with that sender, your calendar,
memory and the chat) and compares the dates, amounts, names and quantities. It speaks up only when something differs:
"Hotel confirmation says 12–14 Nov; your calendar says 13–15." Like any quiet check it only reads, so it never replies
to the email. It's off until you add it; edit its rule or words like any routine's.

Quiet checks don't act, with one exception: with [email](connect.md#email) set up, one may save a short reply as a
draft (the **What I noticed** skill does). Each draft waits for your OK in **Needs you** before it's saved, and
nothing is ever sent.

A quiet check can **watch** one page, a feed or your inbox. Enter the page’s address, or use `mail` for new
unread email in your own private chat. A watch stops reading mail if the chat becomes a guest or group chat. Mimir then looks itself before each run: when nothing
changed, the AI doesn't run at all (the run log shows "nothing changed, no AI run", and the routine counts these as
free). When something did change, the AI runs with what changed: the lines that are new or gone (for mail, the new
unread messages), up to about 3,000 characters. So a check every 15 minutes costs a fetch, not 96 AI runs a day.
The first look runs the AI as usual, since there's nothing to compare with yet. If Mimir can't reach the page, the
check runs as it would without a watch.

Some pages build themselves in the browser (a booking calendar, a price, a stock level), so a plain fetch sees nothing.
Open such a page on the [bots' computer](computer.md) while you're in control (taking over, or showing a task): Mimir
notes the JSON the page loads for itself (GET requests only). When a quiet check then watches that page, the form offers
the address that held what you clicked: "Watch this instead: `GET …/availability?date=…`". Mimir compares that data a
value per line (`slots[2].free: true`), with no browser and no AI until it changes. It's sent with the cookies the bot's
own browser had for that site, kept with Mimir's secrets; the AI never sees them, and what comes back is outside
content like any page. When those cookies go stale the look fails and the check runs as it would without a watch,
until you open the page on the computer again.

Pages say things that change on their own. Times of day, timestamps and "5 minutes ago" are never counted. A time of
day is a clock time: `9:14` or `09:14:00`, an hour up to 23 and minutes in two digits. So a score or a ratio such as
`1:0` or `2:1` changing counts, but one written like a time (`3:16`) reads as a time and doesn't. A line longer than
4,000 characters (JSON holding a whole page, say) is kept cut short with a mark made from all of it: a change anywhere
in it still counts, and the lines after it are still read. When a
page did change, Mimir looks again a few seconds later: lines that differ between those two looks (a visitor counter,
a session id, a rotating ad) are the page's own churn, and lines like them are left out from then on. The routine
shows "ignoring 2 lines that change on every load" (hover for which), with **Reset** to notice them again. A line
that only moved isn't a change.

## When routines speak

Each routine is sent:

- **right away**: a message and a notification;
- **in your daily digest**: one message a day at the time you set (Settings → Daily digest), with a line like "4 quiet
  checks ran; nothing needed you";
- **on a card**: nothing is sent; the result replaces a card pinned at the top of the chat in the app (bills due,
  this week's to-buy list). A first line `# Title` names the card. Each run is shown the card as it is now, including
  items you ticked; your ticks stay on items it writes again, and the card lists what changed since its last version.
  Remove the card and the next run makes a new one. See [Pinned cards](bots-and-chats.md#pinned-cards).
- **just logged**: nothing is sent; Activity shows what it found.

Every run's reply is kept in **Activity**.

**Come through right away if…** A routine that would wait (in the digest, just logged, or in quiet hours) can have
one line of your own, like "my flight is delayed or cancelled". The AI is told your rule and starts its reply with
URGENT only when it holds; that result is then sent right away, starting with "🔔 Came through because: my flight is
delayed or cancelled", instead of waiting. At most 3 results a day come through this way, all bots together; past
that, the result waits as usual and says it matched. You set the rule in the Routines tab (Edit); a bot can't set or
change it, so nothing it reads on a web page can widen it. A page can still try to make the AI think your rule holds,
which is what the daily cap is for. Rehearsals and **Run now** don't use it.

**On your phone** (on a Mimir server): **Like my phone settings** follows each phone's own **Failures** and
**Finished work** switches ([Browser notifications](self-hosting.md#install-on-a-phone-and-get-notifications)); a
digest or log-only routine's results stay off the phone unless you choose **Always tell me**, which sends its results
and failures to every phone with notifications on, whatever its switches. **Never** keeps them off. Quiet hours still
hold them. What a routine asks you to approve always follows each phone's **Approvals** switch. Only you set this, in
the routine's editor; a bot can't, and a copy of the routine (an exported bot) starts as the phones are set.

**Only tell me when** is available when you create or edit a routine. It controls whether a result is worth
reporting. The routine still runs. While editing you can try a numeric condition against up to 20 past results.
For example, “at most $80” includes $80 and “below $80” excludes it. The preview compares numbers with matching
units, so a report with multiple prices may match on an old price. The bot judges the full condition on the next run.

**Why now?** In the app, every message a routine sent has a *Why now?* link under it. It says what started it (its
schedule, a one-off reminder, a follow-up the bot booked, a watched page that changed), why it came right away rather
than waiting (results set to come right away, or your *come through right away* rule), and how often it has written
to you lately ("wrote to you in 4 of its last 20 runs"). Three ways to hear from it less, right there:

- **Only when…**: one line of your own, like "the price is below $80" or "Sam replied". The bot is told it on each
  run and stays silent when it doesn't hold (as a quiet check does when there's nothing). As you type, Mimir tries a
  rule with a number in it ("below $80", "over 25%") against the routine's last 20 results and shows which would have
  come through; a rule without a number it can't check, and says so. Like *come through right away*, only you set it.
- **Move to digest**: its results wait for the daily digest.
- **Pause**: it stops until you resume it in Routines.

You can reply to what a routine sent ("skip the crypto stuff"), and the same goes for the digest and the weekly review.
A new routine's first three results end by asking "Anything here you didn't need, or something missing?": reply, and
the bot rewrites the routine's brief to match (`routine_update`), keeping what you didn't ask to change. You can ask
for changes any time after that too ("move the news to 9", "make it shorter").

In Telegram, Slack and Discord a result also comes with buttons, so you can tap instead of typing. Mimir handles taps
itself, with no AI turn:

- **A one-off** (a reminder): **Done**, **Snooze 1h** (it comes again in an hour) or **Tomorrow** (same time
  tomorrow).
- **A routine**: **👍**, **👎**, **Less like this**, **Pause** (pauses the routine), **For tomorrow…** (asks what to
  change; your reply goes to the bot like any other reply).

Any tap, or a reaction, also marks the result read (above). 👍, 👎 and Less like this never edit the routine. They are evidence for the memory tidy-up, which proposes changes for
you to accept, the same as when you correct a reply ([Memory](memory.md)). Each message's buttons work once, and in a
group only the person who paired the chat can press them. Results that go into the digest, and failures, have no
buttons.
A routine runs in its own session, so on Claude, Codex and Grok the bot's next turn gets that last message with your
reply. If the routine had read a web page, that turn counts as having read it too; so does a reply to the digest or the
weekly review, which are put together from routine results and learned memories.

## Quiet hours

Set quiet hours under Settings → Daily digest (e.g. 22:00–07:00). They hold everything proactive: routines that would
message right away go into the digest, the digest and the weekly review wait until quiet hours end, and approval cards
from routines wait until morning. Replies to your own messages still come, and so does a result that matches its
routine's "come through right away if" rule (above).

## Needs you

Open **Inbox** to see decisions, problems and suggestions. Live requests appear in order of
expiry before requests a routine left for later. The sections collect approvals, runs that didn't work (in plain words, with a
fix button: "Couldn't reach the AI. Is it running?" → *Check the AI account*), bots that can't connect (a rejected
token, an AI account that's signed out; the bot's chat says so too, with a way to its settings), approvals nobody
answered in time, memory suggestions, and [goals](#goals) that are over their budget or blocked on you.

When a channel fails to deliver a saved answer, **See result** in Today or Inbox opens the original run in
Activity. The row tells you whether Mimir is still trying to deliver it. If a private app run failed after
making a change, **Review completed steps** shows the log so you can check what happened before trying again.

A suggestion appears when you've allowed the same plain ask five times in 30 days and never denied it: **Allow…**
sets that tool (or that tool on that site) to Allow for every bot, after saying so; it still asks after outside
content. **Keep asking** dismisses it. For one bot or one task instead, use *Allow for…* on its next card.

**Following.** The **Following** tab in Tasks answers "what changed while I was away?" across every bot, without
opening each chat. It lists, one under the other:

- **Goals:** every goal still on, with its bot, who it's waiting on ("Waiting on you", "Ready for your review",
  "Checks again tomorrow at 9:00"), the last thing done for it and when.
- **Watching:** every quiet check and watch, with what it found last time ("No change"), when it looks next, and
  Pause / Resume.
- **Finished lately:** goals finished in the last two weeks, with what each was closed on.

**Timeline** on a goal (here, or the clock on its pinned card) lists what was done for it, oldest first: when it was
set, each follow-up and handed-over task, each email sent or file saved (from the run log), each ask and your answer,
and when it went to your review or was done; then what's booked next. Turns in its chat that only talked are counted,
not listed; Activity has every run.

Routines run with nobody watching, so an approval a routine needs is **parked** there for 24 hours instead of being
denied after 5 minutes. When you approve, Mimir checks current access and limits again, then says whether it ran.
Deleting a routine or pausing its goal closes its waiting requests. The menu-bar / tray icon shows
the count, and its menu lists what's waiting with Allow and Deny, so you can answer without opening the window.

### One chat for decisions

A parked approval's card goes to the chat its routine belongs to, so one made in the app chat waits until you open
the app. Settings → Decisions picks one of your own private chats in Telegram, Slack or Discord (never a group or a
guest's chat) that also gets them: a parked approval from any other chat comes there as a card saying where it's from
("From: This computer"), a routine that failed for good says so, and new memory suggestions are mentioned (accept or
dismiss them in Needs you). Answer the card in either place and the other one shows the outcome, without buttons.
Quiet hours hold these too. Only the bot that asked sends the card, using its own app connection, so that bot needs a
connection to the same app as the chat.
