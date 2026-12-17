//! "Start with a result": before you connect your email or calendar, a sample of what a bot would make, written by
//! your own AI account from a made-up day. Nothing of yours is read or sent; tools are off.

/// A made-up day: mail, calendar and to-dos for someone called Sam.
const DAY: &str = "Today is Tuesday.
Calendar: 09:30 Weekly team standup (video) · 13:00 Lunch with Priya (Café Noord) · 16:00 Dentist (Dr. Okafor) \
· Thursday 10:00 Quarterly review with finance.
Unread mail:
- From Priya: \"Still on for lunch? I can only do 13:15 now.\"
- From Acme Energy: \"Your invoice of €84.20 is due Friday.\"
- From Lars (finance): \"Can you send the Q3 numbers before Thursday's review?\"
- From a newsletter: \"10 productivity tips\" (unread for 3 weeks, never opened).
- From the airline: \"Your flight AMS→LIS on Saturday 07:10 is confirmed. Check-in opens Thursday.\"
Open to-dos: renew passport (expires in 5 weeks) · book a padel court for Friday · send the Q3 numbers to Lars.
Weather: 14°C, rain after 15:00.";

/// What each starter asks for, as the person would.
fn ask(kind: &str) -> &'static str {
    match kind {
        "inbox" => "Triage my unread mail: what needs a reply today, what can wait, and what to unsubscribe from. Draft the one reply that matters most.",
        "tasks" => "Go through my open to-dos and today's mail: what's due, what's slipping, and what I should do first. One line each.",
        "meetings" => "Prepare me for today's meetings: for each, who, what it's about, and one thing to raise or bring.",
        "watch" => "Pretend you've been watching the flight and the energy invoice for me. Tell me only what changed or needs action, and when you'd tell me next.",
        "review" => "Write my end-of-week look back from this: what got done, what's still open, and one thing to change next week.",
        "research" => "Before Thursday's quarterly review: what should I check in my Q3 numbers, and which three questions will finance likely ask?",
        _ => "Write my morning briefing: the day in a few lines, what needs me today, and anything coming up I'd regret missing. Short and scannable.",
    }
}

/// The system prompt and the message for a sample of `kind` (a starter: brief, inbox, tasks, meetings, watch, review,
/// research).
pub fn prompt(kind: &str) -> (String, String) {
    (
        "You are showing someone what a personal assistant bot would give them, before they connect any of their own \
         accounts. Use only the made-up day you're given (it belongs to an example person, Sam); never claim to have read \
         anything else. Write the result itself, as the bot would send it, in Markdown: no preamble, no offer of more help. \
         Under 160 words."
            .to_string(),
        format!("{}\n\n<example_day>\n{DAY}\n</example_day>", ask(kind)),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_starter_has_its_own_ask() {
        let kinds = ["brief", "inbox", "tasks", "meetings", "watch", "review", "research"];
        let asks: std::collections::HashSet<&str> = kinds.iter().map(|k| super::ask(k)).collect();
        assert_eq!(asks.len(), kinds.len());
        assert_eq!(super::ask("nonsense"), super::ask("brief"));
        assert!(super::prompt("inbox").1.contains("<example_day>") && super::prompt("inbox").0.contains("never claim"));
    }
}
