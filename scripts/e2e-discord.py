"""mimir's Discord channel, end to end against scripts/mock-discord.py and fake-ai.py (issue #385):
dedupe of a replayed MESSAGE_CREATE, an approval card answered by a button tap, interactions answered within
3s and heartbeats kept while a slow catch-up runs (#378), a reconnect when heartbeats go unacknowledged (#213),
a "yes" reply to a card allowing it (#375), and one chat's slow file holding up neither another chat nor "/stop"
in its own (#378), and a webhook out from `mimir serve` signed with the stored secret. known() is for a bug still open: KNOWN, not FAIL, until it's fixed.

    cargo build -p mimir && cp $CARGO_TARGET_DIR/debug/mimir /tmp/e2e-discord/mimir   # worktrees share the target: copy it out
    python3 scripts/e2e-discord.py /tmp/e2e-discord
"""
import hashlib, hmac, json, os, re, sqlite3, subprocess, sys, threading, time, urllib.request
from http.server import BaseHTTPRequestHandler, HTTPServer

W = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
DIR = sys.argv[1] if len(sys.argv) > 1 else "/tmp/e2e-discord"
HOME, LOG, BIN, MOCK, AI = f"{DIR}/home", f"{DIR}/calls.jsonl", f"{DIR}/mimir", 18086, 18896
CHANNEL, USER = "200", "500"
subprocess.run(["rm", "-rf", HOME, LOG]); os.makedirs(HOME)
procs = [subprocess.Popen([sys.executable, f"{W}/scripts/mock-discord.py", str(MOCK), LOG]),
         subprocess.Popen([sys.executable, f"{W}/scripts/fake-ai.py", str(AI)], stdout=open(f"{DIR}/ai.log", "w"))]
time.sleep(1.5)
env = {**os.environ, "MIMIR_HOME": HOME, "MIMIR_DISCORD_API": f"http://127.0.0.1:{MOCK}", "MIMIR_DISCORD_GATEWAY": f"ws://127.0.0.1:{MOCK}/gateway",
       "DISCORD_BOT_TOKEN": "test", "MIMIR_PROVIDER": "openai", "OPENAI_BASE_URL": f"http://127.0.0.1:{AI}/v1", "OPENAI_API_KEY": "k", "MIMIR_MODEL": "fake"}
err = open(f"{DIR}/serve.log", "w")
procs.append(subprocess.Popen([BIN, "serve"], env=env, stderr=err, stdout=err))
ok = True
_mid = [3000]


def check(name, cond, detail=""):
    global ok
    ok &= bool(cond)
    print(("PASS " if cond else "FAIL ") + name + ("" if cond else f"  [{detail}]"), flush=True)


def known(issue, name, cond, detail=""):
    # An open bug (#issue): reported, not failed. When it passes, the bug is fixed: turn this into a check().
    print(("FIXED? " if cond else "KNOWN ") + f"#{issue} {name}" + ("" if cond else f"  [{detail}]"), flush=True)


def post(path, obj):
    urllib.request.urlopen(urllib.request.Request(f"http://127.0.0.1:{MOCK}{path}", json.dumps(obj).encode()))


def dispatch(t, d):
    post("/control/dispatch", {"t": t, "d": d})


def dm(content, mid=None, ref=None, channel=CHANNEL, user=USER, file_ms=None):
    if mid is None:
        _mid[0] += 1
        mid = str(_mid[0])
    d = {"id": mid, "content": content, "channel_id": channel, "author": {"id": user, "username": "tester"},
         "timestamp": time.strftime("%Y-%m-%dT%H:%M:%S+00:00", time.gmtime())}
    if ref:
        d["referenced_message"] = {"id": ref, "author": {"id": "1"}}
    if file_ms is not None:
        # A text file whose download takes file_ms (a voice note being transcribed, a scan being read, in life).
        d["attachments"] = [{"filename": "notes.txt", "content_type": "text/plain", "size": 29, "url": f"http://127.0.0.1:{MOCK}/files/notes.txt?ms={file_ms}"}]
    dispatch("MESSAGE_CREATE", d)
    return mid


def press(custom_id):
    _mid[0] += 1
    dispatch("INTERACTION_CREATE", {"id": f"int{_mid[0]}", "token": f"tok{_mid[0]}", "channel_id": CHANNEL, "data": {"custom_id": custom_id}, "user": {"id": USER}})


def calls(since):
    return [c for c in map(json.loads, open(LOG)) if c["t"] >= since] if os.path.exists(LOG) else []


def sent(since, channel=CHANNEL):
    return [c for c in calls(since) if c["method"] == "post" and c.get("path", "").startswith(f"/channels/{channel}/messages")]


def texts(since, channel=CHANNEL):
    return [c["body"].get("content", "") for c in sent(since, channel)]


def until(pred, secs):
    end = time.time() + secs
    while time.time() < end:
        if (r := pred()):
            return r
        time.sleep(0.2)


def q(sql, *p):
    c = sqlite3.connect(f"{HOME}/mimir.db"); r = c.execute(sql, p).fetchall(); c.commit(); return r


def new_code():
    """Another pairing code: one isn't logged after a pairing (#381), `mimir serve` prints it when it starts."""
    log = lambda: open(f"{DIR}/serve.log").read()
    check("the next pairing code isn't in the log (#381)", not re.search(r"pairing code is [0-9A-F]{10}", log()), log()[-300:])
    at = len(log()); procs[-1].kill(); procs[-1].wait()
    procs[-1] = subprocess.Popen([BIN, "serve"], env=env, stderr=err, stdout=err)
    return until(lambda: "discord connected" in log()[at:] and (m := re.search(r"/pair (\S+)", log()[at:])) and m[1], 20)


try:
    code = until(lambda: (m := re.search(r"/pair (\S+)", open(f"{DIR}/serve.log").read())) and m[1], 15)
    t = time.time(); dm(f"/pair {code}")
    check("paired", until(lambda: any("Paired" in x for x in texts(t)), 10), texts(t))

    # 1. The same MESSAGE_CREATE delivered twice (a reconnect's catch-up, or a gateway resend): answered once.
    # Ids must keep increasing (mark_seen rejects an id at or below one already seen, like a real snowflake would).
    _mid[0] += 1; dupe_id = str(_mid[0])
    t = time.time(); dm("hello dedupe", mid=dupe_id); dm("hello dedupe", mid=dupe_id)
    check("dedupe: answered once", until(lambda: any("OK: hello dedupe" in x for x in texts(t)), 10), texts(t))
    time.sleep(1)
    check("dedupe: not twice", sum("OK: hello dedupe" in x for x in texts(t)) == 1, texts(t))

    chat = q("SELECT chat_id FROM chats WHERE channel='discord' AND external=?", CHANNEL)[0][0]

    # 2. An approval card, answered by a button tap (INTERACTION_CREATE), then the reply goes on.
    rid1 = q("INSERT INTO routines(chat_id, cron, prompt, next_fire) VALUES (?, '0 8 * * *', 'brief me', ?) RETURNING id", chat, int(time.time()) + 86400)[0][0]
    t = time.time(); dm(f"DELETE ROUTINE {rid1}")
    a1 = until(lambda: q("SELECT id FROM approvals WHERE status='pending' AND chat_id=?", chat), 15)
    check("card posted", until(lambda: [c for c in sent(t) if c["body"].get("components")], 10), sent(t))
    check("approval pending", a1, q("SELECT * FROM approvals"))
    t2 = time.time(); press(f"ap:{a1[0][0]}:y")
    cb = until(lambda: [c for c in calls(t2) if c["method"] == "callback"], 10)
    check("interaction answered", cb and "Approved" in json.dumps(cb[0]["body"]), cb)
    check("interaction within 3s", cb and cb[0]["t"] - t2 < 3, cb)
    check("tool ran once approved", until(lambda: any("DONE routine_delete" in x for x in texts(t)), 15), texts(t))

    # 3 & 4. A busy handler: a slow catch-up on reconnect doesn't hold up interactions or heartbeats (#378).
    rid3 = q("INSERT INTO routines(chat_id, cron, prompt, next_fire) VALUES (?, '0 8 * * *', 'brief me', ?) RETURNING id", chat, int(time.time()) + 86400)[0][0]
    t = time.time(); dm(f"DELETE ROUTINE {rid3}")
    a3 = until(lambda: q("SELECT id FROM approvals WHERE status='pending' AND chat_id=?", chat), 15)
    check("second approval pending", a3, q("SELECT * FROM approvals"))

    post("/control/slow", {"ms": 4000})
    t_close = time.time(); post("/control/close", {})
    t_ident = until(lambda: [c for c in calls(t_close) if c["method"] == "identify"], 15)
    check("reconnected after the gateway dropped", t_ident, calls(t_close))
    t_catchup = until(lambda: [c for c in calls(t_ident[0]["t"]) if c["method"] == "catchup"], 10)
    check("catch-up ran on reconnect", t_catchup, calls(t_ident[0]["t"] if t_ident else t_close))

    t_dispatch = time.time(); press(f"ap:{a3[0][0]}:y")
    cb2 = until(lambda: [c for c in calls(t_dispatch) if c["method"] == "callback"], 10)
    latency = (cb2[0]["t"] - t_dispatch) if cb2 else None
    check("an interaction is answered within 3s while a slow catch-up runs (#378)", latency is not None and latency < 3, f"{latency}s" if latency else "no callback in 10s")

    window_end = cb2[0]["t"] if cb2 else time.time()
    hb = sorted(c["t"] for c in calls(t_close) if c["method"] == "heartbeat" and c["t"] <= window_end)
    edges = [t_ident[0]["t"]] + hb + [window_end] if t_ident else hb
    gap = max((b - a for a, b in zip(edges, edges[1:])), default=0)
    check("no heartbeat gap much longer than the 1s interval while a slow catch-up runs (#378)", gap < 2.0, f"gap {gap:.1f}s")

    # A half-open socket: heartbeats go unacknowledged, so the bot reconnects (#213). Its third drop in two minutes:
    # the reconnect backs off 20 s.
    t = time.time(); post("/control/noack", {"on": True})
    check("unacknowledged heartbeats (no op 11) make it reconnect (#213)", until(lambda: [c for c in calls(t) if c["method"] == "identify"], 30), "no new IDENTIFY in 30s")
    time.sleep(1)

    # A reply saying "yes" to a pending card allows it, as its button would (#375).
    rid4 = q("INSERT INTO routines(chat_id, cron, prompt, next_fire) VALUES (?, '0 8 * * *', 'brief me', ?) RETURNING id", chat, int(time.time()) + 86400)[0][0]
    t = time.time(); dm(f"DELETE ROUTINE {rid4}")
    card4 = until(lambda: [c for c in sent(t) if c["body"].get("components")], 15)
    a4 = until(lambda: q("SELECT id FROM approvals WHERE status='pending' AND chat_id=?", chat), 15)
    check("third approval card posted", card4 and a4, (card4, a4))
    dm("yes", ref=card4[0]["id"] if card4 else None)
    time.sleep(2)
    status4 = q("SELECT status FROM approvals WHERE id=?", a4[0][0])[0][0] if a4 else "?"
    check("a 'yes' reply to a card allows it (#375)", bool(a4) and status4 == "approved", status4)

    # A second chat, paired by someone else.
    code2 = new_code()
    t = time.time(); dm(f"/pair {code2}", channel="201", user="501")
    check("second chat paired", until(lambda: any("Paired" in x for x in texts(t, "201")), 10), texts(t, "201"))

    # One chat busy with a slow file doesn't hold up another chat (#378).
    t = time.time(); dm("read this", channel="201", user="501", file_ms=8000)
    time.sleep(0.5)
    t2 = time.time(); dm("hello other chat")
    got = until(lambda: any("OK: hello other chat" in x for x in texts(t2)), 6)
    check("another chat is answered while one downloads a slow file (#378)", got and time.time() - t2 < 6, texts(t2))
    check("…and the slow file is read once it comes", until(lambda: any(x.startswith("OK:") for x in texts(t, "201")), 20), texts(t, "201"))

    # "/stop" gets through while its own chat is still busy with an earlier, slow file (#378).
    t = time.time(); dm("SLOW 30 a long answer")
    time.sleep(1)
    dm("and this file", file_ms=10000)
    time.sleep(0.5)
    t2 = time.time(); dm("/stop")
    stopped = until(lambda: any("Stopped" in x for x in texts(t2)), 8)
    check("/stop cuts the reply off while the chat downloads a slow file (#378)", stopped and time.time() - t2 < 8, texts(t))

    # A webhook out is signed with the secret kept in the database, which `mimir serve` has to be able to read.
    hooks = []

    class Hook(BaseHTTPRequestHandler):
        def do_POST(self):
            hooks.append((self.headers.get("x-hub-signature-256"), self.rfile.read(int(self.headers["content-length"]))))
            self.send_response(204); self.end_headers()

        def log_message(self, *a):
            pass

    srv = HTTPServer(("127.0.0.1", 0), Hook)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    db = sqlite3.connect(f"{HOME}/mimir.db")
    for k, v in [("webhook_out_url", f"http://127.0.0.1:{srv.server_port}/hook"), ("webhook_out_events", "reply_sent"), ("secret:webhook_out_secret", "s3cret")]:
        db.execute("INSERT INTO settings(key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value=excluded.value", (k, v))
    db.commit(); db.close()
    dm("hello hook")
    check("a webhook out is sent", until(lambda: hooks, 20), open(f"{DIR}/serve.log").read()[-500:])
    check("…signed with the stored secret", hooks and hooks[0][0] == "sha256=" + hmac.new(b"s3cret", hooks[0][1], hashlib.sha256).hexdigest(), hooks)
finally:
    for p in procs:
        p.kill()
print("ALL PASS" if ok else "SOME FAILED")
sys.exit(0 if ok else 1)
