"""Slack via Socket Mode, end to end against scripts/mock-slack.py and fake-ai.py (issue #385):
envelope ack and retry with mark_seen's dedupe; a card's thread kept answering after an approval card, a plain
reply there being chat, not a denial (#375); interactions acked within 3s, including one that comes while a
message waits on a Slack API call (#378); a streamed reply addressed to the paired person, not a stranger who
mentioned the bot meanwhile (#383); and one channel's slow message holding up neither another channel nor "stop"
in its own (#378). known() is for a bug still open: KNOWN, not FAIL, until it's fixed.

    cargo build -p mimir && cp $CARGO_TARGET_DIR/debug/mimir /tmp/e2e-slack/mimir   # worktrees share the target
    python3 scripts/e2e-slack.py /tmp/e2e-slack
"""
import json, os, re, sqlite3, subprocess, sys, time, urllib.request

W = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
DIR = sys.argv[1] if len(sys.argv) > 1 else "/tmp/e2e-slack"
HOME, LOG, BIN, SLACK, AI = f"{DIR}/home", f"{DIR}/calls.jsonl", f"{DIR}/mimir", 18085, 18897
BOT = "UBOT1"
subprocess.run(["rm", "-rf", HOME, LOG]); os.makedirs(HOME)
procs = [subprocess.Popen([sys.executable, f"{W}/scripts/mock-slack.py", str(SLACK), LOG]),
         subprocess.Popen([sys.executable, f"{W}/scripts/fake-ai.py", str(AI)], stdout=open(f"{DIR}/ai.log", "w"))]
time.sleep(1.5)
env = {**os.environ, "MIMIR_HOME": HOME, "MIMIR_SLACK_API": f"http://127.0.0.1:{SLACK}", "SLACK_BOT_TOKEN": "xoxb-test",
       "SLACK_APP_TOKEN": "xapp-test", "MIMIR_PROVIDER": "openai", "OPENAI_BASE_URL": f"http://127.0.0.1:{AI}/v1",
       "OPENAI_API_KEY": "k", "MIMIR_MODEL": "fake"}
err = open(f"{DIR}/serve.log", "w")
procs.append(subprocess.Popen([BIN, "serve"], env=env, stderr=err, stdout=err))
ok = True


def check(name, cond, detail=""):
    global ok
    ok &= bool(cond)
    print(("PASS " if cond else "FAIL ") + name + ("" if cond else f"  [{detail}]"), flush=True)


def known(issue, name, cond, detail=""):
    # An open bug (#issue): reported, not failed. When it passes, the bug is fixed: turn this into a check().
    print(("FIXED? " if cond else "KNOWN ") + f"#{issue} {name}" + ("" if cond else f"  [{detail}]"), flush=True)


def calls(since):
    return [c for c in map(json.loads, open(LOG)) if c["t"] >= since] if os.path.exists(LOG) else []


def until(pred, secs):
    end = time.time() + secs
    while time.time() < end:
        if (r := pred()):
            return r
        time.sleep(0.2)


def q(sql, *p):
    c = sqlite3.connect(f"{HOME}/mimir.db"); r = c.execute(sql, p).fetchall(); c.commit(); return r


def control(path, body):
    req = urllib.request.Request(f"http://127.0.0.1:{SLACK}/control/{path}", json.dumps(body).encode(), headers={"content-type": "application/json"})
    return json.loads(urllib.request.urlopen(req).read())


_seq = [1_600_000_000_000_000]  # a fake, monotonic Slack ts (seconds.microseconds)


def ts():
    _seq[0] += 1
    v = _seq[0]
    return f"{v // 1_000_000}.{v % 1_000_000:06d}"


def mention(channel, text, thread_ts=None, user="U1"):
    ev = {"type": "app_mention", "channel": channel, "user": user, "team": "T1", "text": f"<@{BOT}> {text}", "ts": ts()}
    if thread_ts:
        ev["thread_ts"] = thread_ts
    return ev


def chat_msg(channel, text, thread_ts, user="U1"):
    return {"type": "message", "channel": channel, "channel_type": "channel", "user": user, "text": text, "ts": ts(), "thread_ts": thread_ts}


def push_event(ev, retry_after=None):
    body = {"type": "events_api", "payload": {"event": ev}}
    if retry_after:
        body["retry_after"] = retry_after
    return control("push", body)


def push_interactive(p):
    return control("push", {"type": "interactive", "payload": p})


def ack_latency(eid, since):
    pushed = next((c["t"] for c in calls(since) if c.get("call") == "push" and c.get("envelope_id") == eid), None)
    acked = next((c["t"] for c in calls(since) if c.get("call") == "ack" and c.get("envelope_id") == eid), None)
    # max(..., 1e-6): never exactly 0, so `until`'s truthiness check (and ours below) treat a real, fast ack as found.
    return None if pushed is None or acked is None else max(acked - pushed, 1e-6)


def posted(channel, since):
    return [c.get("text", "") for c in calls(since) if c.get("call") == "post" and c.get("method") in ("chat.postMessage", "chat.update") and c.get("channel") == channel]


def pair(channel, code):
    t = time.time()
    push_event(mention(channel, f"pair {code}"))
    check(f"{channel} paired", until(lambda: any("aired" in x for x in posted(channel, t)), 10), posted(channel, t))


def new_code():
    """Another pairing code: one isn't logged after a pairing (#381), `mimir serve` prints it when it starts."""
    log = lambda: open(f"{DIR}/serve.log").read()
    check("the next pairing code isn't in the log (#381)", not re.search(r"pairing code is [0-9A-F]{10}", log()), log()[-300:])
    at = len(log()); procs[-1].kill(); procs[-1].wait()
    procs[-1] = subprocess.Popen([BIN, "serve"], env=env, stderr=err, stdout=err)
    return until(lambda: "slack connected" in log()[at:] and (m := re.search(r"/pair (\S+)", log()[at:])) and m[1], 20)


def chat_id(channel):
    return q("SELECT chat_id FROM chats WHERE channel='slack' AND external=?", channel)[0][0]


def brief(channel):
    return q("INSERT INTO routines(chat_id, cron, prompt, next_fire) VALUES (?, '0 8 * * *', 'daily news', ?) RETURNING id",
             chat_id(channel), int(time.time()) - 1)[0][0]


def result(rid):
    return q("SELECT read_at FROM runs WHERE routine_id=? AND status='ok' AND delivered='sent to slack'", rid)


try:
    code1 = until(lambda: (m := re.search(r"/pair (\S+)", open(f"{DIR}/serve.log").read())) and m[1], 15)
    pair("C1", code1)
    # Without the optional scope, a result stays unknown even when the owner later writes here.
    unknown = brief("C1")
    check("no reaction permission: silence stays unknown", until(lambda: result(unknown), 45) == [(None,)], result(unknown))
    control("scopes", {"scopes": "chat:write, reactions:read,im:history"})
    pair("C2", new_code())
    pair("C3", new_code())

    # Reactions and plain thread replies are signs of attention, without asking the AI for a reply (#301).
    first, second = brief("C2"), brief("C3")
    check("with reactions both results wait for an answer", until(lambda: result(first) and result(second), 45)
          and result(first) == result(second) == [(0,)], (result(first), result(second)))
    def react(channel, user="U1", author=BOT):
        push_event({"type": "reaction_added", "user": user, "item_user": author, "reaction": "eyes",
                    "item": {"type": "message", "channel": channel, "ts": ts()}})
    before = q("SELECT count(*) FROM runs WHERE trigger='message'")
    react("C3", user="U2")
    react("C3", author="U2")
    react("C2")
    check("the paired person's reaction counts", until(lambda: result(first) and result(first)[0][0] > 0, 5))
    check("other people and unrelated messages don't count", result(second) == [(0,)])
    push_event({**chat_msg("C3", "thanks", ts()), "parent_user_id": BOT})
    check("a thread reply to the bot counts without a mention", until(lambda: result(second) and result(second)[0][0] > 0, 5))
    check("feedback alone starts no new reply", q("SELECT count(*) FROM runs WHERE trigger='message'") == before)

    # 1. Every envelope is acked, and Slack's retry (a late ack, same ts, new envelope_id) is deduped by mark_seen:
    # answered once, not twice.
    t = time.time()
    r1 = push_event(mention("C1", "hello one"), retry_after=0.5)
    lat1 = until(lambda: ack_latency(r1["envelope_id"], t), 3)
    check("envelope acked under 3s", lat1 is not None, lat1)
    retried = until(lambda: next((c for c in calls(t) if c.get("call") == "push" and c.get("retry_attempt")), None), 3)
    check("Slack's retried envelope is resent", bool(retried), calls(t))
    lat1b = retried and until(lambda: ack_latency(retried["envelope_id"], t), 3)
    check("the retry is acked under 3s too", bool(lat1b), lat1b)
    got = until(lambda: [x for x in posted("C1", t) if "OK: hello one" in x], 10)
    check("answered once despite the retry", got and sum("OK: hello one" in x for x in posted("C1", t)) == 1, posted("C1", t))

    check("earlier results without permission stay unknown", result(unknown) == [(None,)])

    # 2. @-mentioned in a channel, it answers in a thread and asks approval there; a plain "go ahead" in that
    # thread is chat: it doesn't answer the card (#375).
    cid2 = chat_id("C2")
    rid1 = q("INSERT INTO routines(chat_id, cron, prompt, next_fire) VALUES (?, '0 8 * * *', 'placeholder', ?) RETURNING id", cid2, int(time.time()) + 86400)[0][0]
    m1 = mention("C2", f"DELETE ROUTINE {rid1}")
    push_event(m1)
    a1 = until(lambda: q("SELECT id FROM approvals WHERE chat_id=? AND status='pending' AND card_ref IS NOT NULL", cid2), 15)
    check("approval card requested in the thread", a1, q("SELECT * FROM approvals"))
    push_event(chat_msg("C2", "go ahead", m1["ts"]))
    time.sleep(1.5)
    status1 = q("SELECT status, reason FROM approvals WHERE id=?", a1[0][0])[0]
    check("a message in the thread a card sits in is chat, not an answer to it (#375)", status1[0] == "pending", status1)

    # 3. A button tap (interactive envelope) is acked within 3s, and decides the approval.
    cid3 = chat_id("C3")
    rid2 = q("INSERT INTO routines(chat_id, cron, prompt, next_fire) VALUES (?, '0 8 * * *', 'placeholder', ?) RETURNING id", cid3, int(time.time()) + 86400)[0][0]
    m2 = mention("C3", f"DELETE ROUTINE {rid2}")
    push_event(m2)
    a2 = until(lambda: q("SELECT id, card_ref FROM approvals WHERE chat_id=? AND status='pending' AND card_ref IS NOT NULL", cid3), 15)
    check("second approval card requested", a2, q("SELECT * FROM approvals"))
    aid2, card_ref2 = a2[0]
    card_ts2 = card_ref2.rsplit("/", 1)[-1]
    t3 = time.time()
    r3 = push_interactive({"type": "block_actions", "actions": [{"value": f"ap:{aid2}:y"}], "channel": {"id": "C3"}, "user": {"id": "U1"}, "message": {"ts": card_ts2, "blocks": []}})
    lat3 = until(lambda: ack_latency(r3["envelope_id"], t3), 5)
    check("a button tap is acked under 3s", lat3 is not None, lat3)
    check("the tap decides the approval", until(lambda: q("SELECT status FROM approvals WHERE id=?", aid2)[0][0] == "approved", 10), q("SELECT status FROM approvals WHERE id=?", aid2))
    check("the approved turn finishes", until(lambda: any("DONE routine_delete" in x for x in posted("C3", t3)), 20), posted("C3", t3))

    # A tap that arrives while a message waits on a Slack API call (here, a thread lookup following up a mention)
    # is still acked within 3s (#378).
    t5 = time.time()
    m3 = mention("C3", "hi again")
    push_event(m3)
    check("a fresh mention is answered", until(lambda: any("OK: hi again" in x for x in posted("C3", t5)), 10), posted("C3", t5))
    control("slow", {"method": "conversations.replies", "secs": 4})
    t6 = time.time()
    push_event(chat_msg("C3", "continue please", m3["ts"]))
    time.sleep(0.5)
    r4 = push_interactive({"type": "block_actions", "actions": [{"value": "noop"}], "channel": {"id": "C3"}, "user": {"id": "U1"}, "message": {"ts": "0.000001", "blocks": []}})
    lat4 = until(lambda: ack_latency(r4["envelope_id"], t6), 8)
    check("a tap while a message waits on a Slack API call is still acked under 3s (#378)", lat4 is not None and lat4 < 3, lat4)

    # A streamed reply is addressed to the person who paired the channel, even when a stranger mentions the bot
    # while it's being written (#383).
    t7 = time.time()
    push_event(mention("C1", "SLOW 3 TRICKLE 2 plan my week"))
    time.sleep(0.5)
    push_event(mention("C1", "hello bot", user="U2"))
    streams = until(lambda: [c for c in calls(t7) if c.get("method") == "chat.startStream" and c.get("channel") == "C1"], 15)
    check("a stranger's mention doesn't change whom a streamed reply is for (#383)", streams and all(c.get("recipient_user_id") == "U1" for c in streams), streams)
    until(lambda: any("word" in x for x in posted("C1", t7)) and time.time() - t7 > 7, 15)

    # One channel busy with a slow message (a thread lookup here; a voice note or a scan in life) doesn't hold up
    # another channel (#378).
    m5 = mention("C3", "one more")
    t8 = time.time(); push_event(m5)
    until(lambda: any("OK: one more" in x for x in posted("C3", t8)), 10)
    control("slow", {"method": "conversations.replies", "secs": 8})
    t9 = time.time()
    push_event(chat_msg("C3", "and this", m5["ts"]))
    time.sleep(0.5)
    push_event(mention("C1", "other channel"))
    got = until(lambda: any("OK: other channel" in x for x in posted("C1", t9)), 6)
    check("another channel is answered while one waits on a slow message (#378)", got and time.time() - t9 < 6, posted("C1", t9))
    until(lambda: any("and this" in x for x in posted("C3", t9)), 15)

    # "stop" gets through while its own channel is still busy with an earlier, slow message (#378).
    m6 = mention("C1", "SLOW 30 a long answer")
    t10 = time.time(); push_event(m6)
    time.sleep(1)
    control("slow", {"method": "conversations.replies", "secs": 10})
    push_event(chat_msg("C1", "also this", m6["ts"]))
    time.sleep(0.5)
    t11 = time.time(); push_event(mention("C1", "stop"))
    stopped = until(lambda: any("Stopped" in x for x in posted("C1", t11)), 8)
    check("stop cuts the reply off while the channel waits on a slow message (#378)", stopped and time.time() - t11 < 8, posted("C1", t10))
finally:
    for p in procs:
        p.kill()
print("ALL PASS" if ok else "SOME FAILED")
sys.exit(0 if ok else 1)
