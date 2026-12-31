# Briefings and automation

Start on **Today** for a personal overview. Open **Routines** in a chat to plan an automation, **Activity** to
understand a past run, or **Settings → Limits** to manage usage. Press **Ctrl+K** (**⌘K** on Mac) and search
for “briefings”, “workflow templates”, “explanations” or “budgets” to find the corresponding screen.

These views work from records already in Mimir. Opening them uses no AI calls. A rehearsal or an actual run
can use your AI account.

## Personalize Today

Today is your briefing: in the morning it looks back to your last visit, and late in the day it adds one
**Tomorrow** row that opens to show what’s planned. Choose **This week** at the top for the week’s recap:
results and problems by bot, decisions, and work recorded in Tasks. Dates follow the device where you open Today.

Choose **Upcoming** to plan today and the next six days. Each day starts with unfinished tasks due that day,
followed by reminders and scheduled runs in time order. Each routine appears only at its next scheduled time.
Paused routines and triggers still waiting for an event stay out of the agenda.

Use the **Everything** menu to show just tasks, reminders or routines. Open an item to see its details,
or choose **Move** or **Skip** to [change a scheduled time](routines.md). A reminder moved beyond the seven
days stays in its chat’s **Routines** list. The agenda has its own filter, separate from briefing preferences.

Each section’s **⋯** menu holds its links and your say on each kind of thing in it. **Useful** or **Always** put
those rows first, and **Always** keeps the kind in view on a quiet day. **Less** shows only the newest one.
**Hide** takes them off Today and This week. **Customize** at the top lists every kind at once, with the hidden
ones to bring back and **Reset all to normal**. You can undo each change. **Needs you** always shows, and hiding
something leaves your Inbox and tasks intact.

To receive a scheduled message, set up a [routine](routines.md) or a [daily digest](routines.md#when-routines-speak).

## Review opportunities

Opportunity detection starts off. Choose **Customize → Opportunities → Set up** on Today. Pick the kinds of
connections to check, how often you want a new batch and how many suggestions to see at once. Daily and weekly
batches can shrink as you resolve items. New suggestions wait for the next batch. They appear as a short group in
Today’s list; select one for its evidence, **Review** or **Not now**.

For example, a proposal due Friday might depend on a quote due Monday of the following week. You can
inspect the dates and open the prerequisite to review it. Mimir leaves your deadlines and schedules alone.
Setting a suggestion aside hides it for up to 90 days, or until its supporting details change.

## Plan a workflow

Open **Routines** in the chat where you want the result. A workflow template gives you a starting schedule
and instructions for a bot. Review the trigger, information the bot needs and where the result will go.
You can edit the draft or cancel it. Templates cover meeting preparation, bills, price or stock changes,
a weekly review, follow-ups and GitHub events. They create a single routine with instructions for the bot.
The bot can only use sources it already has access to. The weekly review uses chat and memory. For a
summary of work recorded in Tasks, choose **This week** on Today.

Templates start as quiet checks. Review the instructions and permission implications before changing
that setting. **Add routine** activates the schedule. A [rehearsal](routines.md#rehearse-before-it-runs-for-real)
lets you test a saved routine.

**Suggestions** appear in Routines when recent activity shows a pattern such as repeated failures,
missed times, similar results or overlapping checks. Review the proposed change, save an edited schedule,
confirm a pause or choose **Not now**. Scheduled hours use the clock on the machine running Mimir.

## Understand a run

Open **Activity** in a chat. Each run says what was asked (your message, the routine's prompt, a task handed over)
and, under it, what came of it: the start of the reply, what went wrong, *Nothing new* for a quiet check, or *Working…*.
Mimir's own housekeeping (memory tidy-ups, naming a chat, imports, checking a suggestion) waits behind **Show
housekeeping**, which says if one of them failed. Expand a run, or select a recent result on **Today**, for why it ran,
what its tools did, where the result went, and the model, tokens and cost. For example, an unchanged watch skipped
the AI call. A quiet check can run the AI, use tokens and finish without sending a message. A result saved
for the digest waits for that digest even though the work is finished.

## Budget for routines

Open **Settings** and search for **Usage forecast**. **This month** shows what was spent since the 1st and where
the month is heading at this pace, with a [monthly budget](routines.md#monthly-budgets) for each bot and routine. The
forecast for today uses recent usage and the remaining schedule. Token estimates use the
[same weighting as daily caps](routines.md#caps).
Cache reads count at a tenth of their size. A forecast is a planning estimate. A burst of activity, a
long reply or a different model can change actual usage.

Enter a daily budget in thousands of tokens for a single routine. For example, enter 5 for 5,000 tokens.
Allowing that routine to exceed its own budget leaves the other limits in place. The **Each routine**
limit still applies, as do the limits on a bot and on all bots together. Mimir checks usage before a run
starts. A run in progress can finish above the cap. The next run waits until the day resets on the machine
running Mimir, unless you allow more in the Inbox. Replies to your own messages can continue.
