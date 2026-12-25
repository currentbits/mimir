"""A Telegram message to a bot that's busy (issue #12), end to end against scripts/mock-telegram.py and fake-ai.py:
a slow routine in the same chat (typing at once, one "Finishing a routine first…", then the reply), and a reply
waiting on an approval (another chat isn't held up). Then steering (issue #90): a message sent mid-reply changes the
reply in progress (the draft says it changed course, one reply takes both in), and /stop still cuts one off. Then a
long reply (#322), on a debug build's short test limits: one notice with Stop and Wait; Wait buys time past the limit
(with fresh buttons), then it stops at its new limit keeping what it wrote; Stop on the notice stops exactly that
reply; a reply where nothing happens is stopped, saying why.

    cargo build -p mimir && cp $CARGO_TARGET_DIR/debug/mimir /tmp/busy/mimir   # worktrees share the target: copy it out
    python3 scripts/e2e-busy-chat.py /tmp/busy              # MOCK_NO_RICH=1: as on a Bot API before 10.1
"""
import itertools, json, os, re, sqlite3, subprocess, sys, time, urllib.request

W = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
DIR = sys.argv[1] if len(sys.argv) > 1 else "/tmp/busy"
HOME, LOG, BIN, TG, AI = f"{DIR}/home", f"{DIR}/calls.jsonl", f"{DIR}/mimir", 18081, 18899
subprocess.run(["rm", "-rf", HOME, LOG]); os.makedirs(HOME)
procs = [subprocess.Popen([sys.executable, f"{W}/scripts/mock-telegram.py", str(TG), LOG]),
         subprocess.Popen([sys.executable, f"{W}/scripts/fake-ai.py", str(AI)], stdout=open(f"{DIR}/ai.log", "w"))]
time.sleep(1.5)
env = {**os.environ, "MIMIR_HOME": HOME, "MIMIR_TELEGRAM_API": f"http://127.0.0.1:{TG}", "TELEGRAM_BOT_TOKEN": "test",
       "MIMIR_PROVIDER": "openai", "OPENAI_BASE_URL": f"http://127.0.0.1:{AI}/v1", "OPENAI_API_KEY": "k", "MIMIR_MODEL": "fake"}
err = open(f"{DIR}/serve.log", "w")
procs.append(subprocess.Popen([BIN, "serve"], env=env, stderr=err, stdout=err))
ok = True
# Telegram's message ids only grow (a replayed update is told apart by them).
MID = itertools.count(1)


def check(name, cond, detail=""):
    global ok
    ok &= bool(cond)
    print(("PASS " if cond else "FAIL ") + name + ("" if cond else f"  [{detail}]"), flush=True)


def push(u):
    urllib.request.urlopen(urllib.request.Request(f"http://127.0.0.1:{TG}/control/push", json.dumps(u).encode()))


def msg(text, chat=42):
    push({"message": {"message_id": next(MID), "date": int(time.time()), "chat": {"id": chat, "type": "private"}, "from": {"id": chat}, "text": text}})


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


def text(c):
    # A rich message's HTML, tags dropped.
    return c.get("text") or re.sub(r"<[^>]+>", "", c.get("rich_message", {}).get("html", "")).replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")


def texts(since, chat=42):
    # MOCK_NO_RICH=1 (an API before 10.1): the rich attempts it rejected aren't in the chat.
    sent = lambda c: not (os.environ.get("MOCK_NO_RICH") and "rich_message" in c)
    return [text(c) for c in calls(since) if c["method"] in ("sendMessage", "editMessageText", "sendMessageDraft", "sendRichMessage", "sendRichMessageDraft") and str(c.get("chat_id")) == str(chat) and sent(c)]


def new_code():
    """Another pairing code: one isn't logged after a pairing (#381), `mimir serve` prints it when it starts."""
    log = lambda: open(f"{DIR}/serve.log").read()
    check("the next pairing code isn't in the log (#381)", not re.search(r"pairing code is [0-9A-F]{10}", log()), log()[-300:])
    at = len(log()); procs[-1].kill(); procs[-1].wait()
    procs[-1] = subprocess.Popen([BIN, "serve"], env=env, stderr=err, stdout=err)
    return until(lambda: "telegram connected" in log()[at:] and (m := re.search(r"/pair (\S+)", log()[at:])) and m[1], 20)


try:
    code = until(lambda: (m := re.search(r"/pair (\S+)", open(f"{DIR}/serve.log").read())) and m[1], 15)
    t = time.time(); msg(f"/pair {code}")
    check("paired", until(lambda: any("aired" in x for x in texts(t)), 10), texts(t))
    code2 = new_code()
    t = time.time(); msg(f"/pair {code2}", 43)
    check("chat 43 paired", until(lambda: any("aired" in x for x in texts(t, 43)), 10), texts(t, 43))
    ai = lambda: open(f"{DIR}/ai.log").read()

    # 1. A slow routine in this very chat: typing at once, one note after a few seconds, then the reply.
    rid = q("INSERT INTO routines(chat_id, cron, prompt, next_fire) VALUES (42, '0 8 * * *', 'SLOW 12', ?) RETURNING id", int(time.time()) - 1)[0][0]
    check("routine running", until(lambda: "SLOW 12" in ai(), 45), ai())
    t = time.time(); msg("hello one")
    typing = until(lambda: [c for c in calls(t) if c["method"] == "sendChatAction"], 3)
    check("same chat: typing at once", typing and typing[0]["t"] - t < 2, calls(t))
    note = until(lambda: [c for c in calls(t) if "Finishing a routine first" in text(c)], 10)
    check("same chat: busy note after a few seconds", note and 3 < note[0]["t"] - t < 7, calls(t))
    check("same chat: no reply before the routine's", not any("OK: hello one" in x for x in texts(t)), texts(t))
    got = until(lambda: any("OK: hello one" in x for x in texts(t)), 20)
    check("same chat: reply once the routine is done", got, texts(t))
    check("same chat: note sent once", sum("Finishing" in x for x in texts(t)) == 1, texts(t))

    # 2. A reply in chat 42 waiting on an approval: chat 43 isn't held up.
    t = time.time(); msg(f"DELETE ROUTINE {rid}")
    a = until(lambda: q("SELECT id, tg_message_id FROM approvals WHERE status='pending' AND chat_id=42"), 15)
    check("chat 42 turn waits on approval", a, q("SELECT * FROM approvals"))
    t = time.time(); msg("hello two", 43)
    check("other chat: reply while 42 waits on approval", until(lambda: any("OK: hello two" in x for x in texts(t, 43)), 10), texts(t, 43))
    check("other chat: no busy note", not any("Finishing" in x for x in texts(t, 43)), texts(t, 43))
    t = time.time()
    push({"callback_query": {"id": "cb1", "from": {"id": 42}, "data": f"ap:{a[0][0]}:y", "message": {"message_id": int(a[0][1] or 0), "chat": {"id": 42}}}})
    check("same chat: the approved one finishes", until(lambda: any("DONE routine_delete" in x for x in texts(t)), 20), texts(t))

    # 3. Steering: a message sent while the reply is being written changes it, instead of waiting its turn.
    time.sleep(1)
    t = time.time(); msg("SLOW 4 plan my month")
    check("slow reply started", until(lambda: "plan my month" in ai(), 10), ai())
    time.sleep(1); msg("actually, only this week")
    check("draft says it changed course", until(lambda: any("Changing course" in x for x in texts(t)), 6), texts(t))
    got = until(lambda: [x for x in texts(t) if x.startswith("OK:")], 20)
    check("one reply, taking both in", got and "only this week" in got[-1], texts(t))
    time.sleep(1)
    check("no second reply, no busy note", sum(x.startswith("OK:") for x in texts(t)) == 1 and not any("Finishing" in x for x in texts(t)), texts(t))
    said = [r[0] for r in q("SELECT content FROM messages WHERE chat_id=42 ORDER BY id DESC LIMIT 3")][::-1]
    check("both messages in the chat's log, then the reply", said[:2] == ["SLOW 4 plan my month", "actually, only this week"] and said[2].startswith("OK:"), said)

    # 4. Stop still works, steered or not: what was asked (both messages) is kept.
    t = time.time(); msg("SLOW 8 a long one")
    until(lambda: "a long one" in ai(), 10)
    time.sleep(0.5); msg("and another thing")
    time.sleep(1); msg("/stop")
    check("stopped", until(lambda: any("Stopped" in x for x in texts(t)), 8), texts(t))
    said = [r[0] for r in q("SELECT content FROM messages WHERE chat_id=42 ORDER BY id DESC LIMIT 3")][::-1]
    check("stop keeps both messages", said[:2] == ["SLOW 8 a long one", "and another thing"] and "Stopped" in said[2], said)

    # 5. A long reply: one notice, with Stop and Wait as buttons (a debug build reads these short limits; 0: no idle stop).
    q("INSERT OR REPLACE INTO settings(key, value) VALUES ('test:reply_limits', ?)", json.dumps({"turn": 8, "more": 10, "most": 40, "notice_min": 1, "notice_max": 1, "tick_ms": 200}))
    q("INSERT OR REPLACE INTO settings(key, value) VALUES ('stall_secs', '0')")
    buttons = lambda c: [b for row in (c.get("reply_markup") or {}).get("inline_keyboard", []) for b in row]
    tap = lambda data, n=[0]: n.__setitem__(0, n[0] + 1) or push({"callback_query": {"id": f"long{n[0]}", "from": {"id": 42}, "data": data, "message": {"message_id": 0, "chat": {"id": 42, "type": "private"}}}})
    # Generous waits: a busy machine can be seconds late.
    answered = lambda since, words: until(lambda: [c for c in calls(since) if c["method"] == "answerCallbackQuery" and words in c.get("text", "")], 15)
    time.sleep(1)
    t = time.time(); msg("TRICKLE 30 a long one")
    notice = until(lambda: [c for c in calls(t) if c["method"] == "sendMessage" and "Still working" in text(c)], 20)
    check("long reply: one notice, with Stop and Wait", notice and [b["text"] for b in buttons(notice[0])] == ["Stop", "Wait"], calls(t))
    stop, wait = [b["callback_data"] for b in buttons(notice[0])]
    w = time.time(); tap(wait)
    check("Wait is said back", answered(w, "more minute"), calls(w))
    fresh = until(lambda: [c for c in calls(w) if c["method"] == "editMessageText" and "OK, up to" in text(c) and buttons(c)], 10)
    check("the notice says so, with fresh buttons", fresh and wait not in [b["callback_data"] for b in buttons(fresh[0])], calls(w))
    w = time.time(); tap(wait)
    check("a button works once", answered(w, "Already done"), calls(w))
    until(lambda: time.time() > t + 9, 12)
    check("Wait took it past its limit", not any("time limit" in x for x in texts(t)) and q("SELECT count(*) FROM runs WHERE chat_id=42 AND status='running' AND trigger='message'")[0][0] == 1, texts(t))
    cut = until(lambda: [x for x in texts(t) if "the time limit for a reply" in x], 30)
    check("it stops at its new limit, keeping what it wrote", cut and cut[-1].startswith("word0"), texts(t))
    check("the notice says it stopped", until(lambda: [c for c in calls(t) if c["method"] == "editMessageText" and "Stopped after" in text(c)], 10), calls(t))
    run = q("SELECT error FROM runs WHERE chat_id=42 AND trigger='message' ORDER BY id DESC LIMIT 1")
    check("its run says why", run and run[0][0].startswith("Stopped at the time limit"), run)
    check("not taken for you stopping it", not q("SELECT 1 FROM signals WHERE chat_id=42 AND kind='stopped' AND ts >= ?", int(t)), q("SELECT * FROM signals"))
    w = time.time(); tap(stop)
    check("its Stop, too late, says so", answered(w, "Already"), calls(w))

    # 6. Stop on the notice stops exactly that reply, as you stopping it.
    time.sleep(1)
    t = time.time(); msg("TRICKLE 30 another one")
    notice = until(lambda: [c for c in calls(t) if c["method"] == "sendMessage" and "Still working" in text(c)], 20)
    check("a notice for the next long reply", notice, calls(t))
    until(lambda: any("word1" in x for x in texts(t)), 20)
    w = time.time(); tap(buttons(notice[0])[0]["callback_data"]) if notice else None
    check("Stop on the notice", answered(w, "Stopping"), calls(w))
    said = until(lambda: (r := q("SELECT content FROM messages WHERE chat_id=42 ORDER BY id DESC LIMIT 1")) and r[0][0].endswith("_Stopped._") and r, 20)
    check("stopped as you stopping it, what it wrote kept", said and said[0][0].startswith("word0") and q("SELECT 1 FROM signals WHERE chat_id=42 AND kind='stopped' AND ts >= ?", int(t)), said)

    # 7. Nothing happening (2 s here): stopped, saying why; the run log says so.
    q("INSERT OR REPLACE INTO settings(key, value) VALUES ('stall_secs', '2')")
    time.sleep(1)
    t = time.time(); msg("STALL 20 a quiet one")
    idle = until(lambda: [x for x in texts(t) if "nothing happened for 2 s" in x], 25)
    check("a reply where nothing happens is stopped, saying why", idle and idle[-1].startswith("Looking"), texts(t))
    run = q("SELECT error FROM runs WHERE chat_id=42 AND trigger='message' ORDER BY id DESC LIMIT 1")
    check("its run says so", run and run[0][0] == "Stopped: nothing happened for 2 s", run)
finally:
    for p in procs:
        p.kill()
print("ALL PASS" if ok else "SOME FAILED")
sys.exit(0 if ok else 1)
