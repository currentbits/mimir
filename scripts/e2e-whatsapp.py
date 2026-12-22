"""A bot on WhatsApp, end to end: `mimir server` with a fake Graph API (in this script) and fake-ai.py, messages sent to
its /whatsapp webhook signed as Meta signs them. Meta's webhook check, an unsigned call refused, pairing, typing, a
reply, a question's buttons tapped, an approval card, a forward, a file sent to the bot and one sent back. And (#376):
a file over 20 MB (said so, or one that turns out bigger than Meta said), a `failed` delivery status shown in its
run, the 24-hour window kept over a restart, and a call that comes while the listener is still connecting answered
503 (Meta sends it again) but one for a number nobody here has answered 200.

    cargo build -p mimir && cp $CARGO_TARGET_DIR/debug/mimir /tmp/whatsapp/mimir   # worktrees share the target: copy it out
    python3 scripts/e2e-whatsapp.py /tmp/whatsapp
"""
import hashlib, hmac, json, os, re, sqlite3, subprocess, sys, threading, time, urllib.error, urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

W = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
DIR = sys.argv[1] if len(sys.argv) > 1 else "/tmp/whatsapp"
HOME, BIN, GRAPH, AI, PORT = f"{DIR}/home", f"{DIR}/mimir", 18083, 18899, 18790
TOKEN, SECRET, ANA = "e2e-admin-token-0123456789abcdef", "app-secret", "3161"
subprocess.run(["rm", "-rf", HOME]); os.makedirs(HOME)
CALLS, ids = [], iter(range(1, 10**6))
DOWN = [False]  # the number check fails: the listener can't come up


class Graph(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def reply(self, body, ctype="application/json"):
        b = body if isinstance(body, bytes) else json.dumps(body).encode()
        self.send_response(200); self.send_header("content-type", ctype); self.send_header("content-length", str(len(b))); self.end_headers(); self.wfile.write(b)

    def do_GET(self):
        if self.path.startswith("/v23.0/100?"):
            if DOWN[0]:
                self.send_response(500); self.send_header("content-length", "0"); self.end_headers(); return
            return self.reply({"id": "100", "display_phone_number": "+1 555-0000"})
        # 5555: Meta says it's 25 MB. 5556: Meta says 1 KB, but it's 21 MB.
        if self.path == "/v23.0/5555":
            return self.reply({"url": f"http://127.0.0.1:{GRAPH}/file/5555", "file_size": 25_000_000})
        if self.path == "/v23.0/5556":
            return self.reply({"url": f"http://127.0.0.1:{GRAPH}/file/big", "file_size": 1000})
        if m := re.fullmatch(r"/v23.0/(\d+)", self.path):
            return self.reply({"url": f"http://127.0.0.1:{GRAPH}/file/{m[1]}"})
        if self.path in ("/file/big", "/file/5555"):
            CALLS.append({"t": time.time(), "fetched": self.path})
            return self.reply(b"x" * 21_000_000, "application/pdf")
        if self.path.startswith("/file/"):
            return self.reply(b"Dentist is on Tuesday at nine", "text/plain")
        self.send_response(404); self.end_headers()

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("content-length", 0)))
        if self.path == "/v23.0/100/media":
            CALLS.append({"t": time.time(), "media": len(body), "name": b'filename="trip.md"' in body})
            return self.reply({"id": "9001"})
        c = json.loads(body); c["t"] = time.time(); c["id"] = f"wamid.out{next(ids)}"; CALLS.append(c)
        self.reply({"messaging_product": "whatsapp", "messages": [{"id": c["id"]}]})


threading.Thread(target=ThreadingHTTPServer(("127.0.0.1", GRAPH), Graph).serve_forever, daemon=True).start()
procs = [subprocess.Popen([sys.executable, f"{W}/scripts/fake-ai.py", str(AI)], stdout=open(f"{DIR}/ai.log", "w"))]
env = {**os.environ, "MIMIR_HOME": HOME, "MIMIR_ADMIN_TOKEN": TOKEN, "MIMIR_WHATSAPP_API": f"http://127.0.0.1:{GRAPH}/v23.0"}
err = open(f"{DIR}/server.log", "w")
server = subprocess.Popen([BIN, "server", "--listen", f"127.0.0.1:{PORT}"], env=env, stderr=err, stdout=err)
procs.append(server)
ok = True


def check(name, cond, detail=""):
    global ok
    ok &= bool(cond)
    print(("PASS " if cond else "FAIL ") + name + ("" if cond else f"  [{detail}]"), flush=True)


def until(pred, secs):
    end = time.time() + secs
    while time.time() < end:
        if (r := pred()):
            return r
        time.sleep(0.2)


def http(path, body=None, headers={}):
    req = urllib.request.Request(f"http://127.0.0.1:{PORT}{path}", body, {"content-type": "application/json", **headers})
    try:
        with urllib.request.urlopen(req) as r:
            return r.status, r.read().decode()
    except urllib.error.HTTPError as e:
        return e.code, e.read().decode()


def api(cmd, args={}):
    return json.loads(http(f"/api/{cmd}", json.dumps(args).encode(), {"authorization": f"Bearer {TOKEN}"})[1])


def signed_post(value, sign=SECRET):
    body = json.dumps({"object": "whatsapp_business_account", "entry": [{"id": "1", "changes": [{"field": "messages", "value": value}]}]}).encode()
    sig = "sha256=" + hmac.new(sign.encode(), body, hashlib.sha256).hexdigest()
    return http("/whatsapp", body, {"x-hub-signature-256": sig})[0]


def hook(message, sign=SECRET, number="100"):
    message = {"from": ANA, "id": f"wamid.in{next(ids)}", "timestamp": str(int(time.time())), **message}
    return signed_post({"messaging_product": "whatsapp", "metadata": {"phone_number_id": number}, "contacts": [{"wa_id": ANA, "profile": {"name": "Ana"}}], "messages": [message]}, sign)


def say(text, **extra):
    return hook({"type": "text", "text": {"body": text}, **extra})


def tap(data):
    return hook({"type": "interactive", "interactive": {"type": "button_reply", "button_reply": {"id": data, "title": "x"}}})


def sent(since):
    return [c for c in CALLS if c["t"] >= since and c.get("to") == ANA]


def texts(since):
    return [c["text"]["body"] if c["type"] == "text" else c["interactive"]["body"]["text"] for c in sent(since) if c.get("type") in ("text", "interactive")]


try:
    until(lambda: http("/healthz")[0] == 200 if os.path.exists(f"{HOME}/mimir.db") else None, 15)
    fake = {"provider": "openai", "model": "fake", "base_url": f"http://127.0.0.1:{AI}/v1", "tools": "", "look": ""}
    api("onboarding_done")
    api("set_api_key", {"kind": "openai", "key": "test-key"})
    api("save_bot", {"bot": {"id": 1, "name": "Ada", "persona": "", **fake}, "secrets": {"whatsapp_number_id": "100", "whatsapp_token": "tok", "whatsapp_app_secret": SECRET}})
    check("connected", until(lambda: "whatsapp connected as +1 555-0000" in open(f"{DIR}/server.log").read(), 15), open(f"{DIR}/server.log").read())
    check("Meta's webhook check", http("/whatsapp?hub.mode=subscribe&hub.verify_token=100&hub.challenge=abc") == (200, "abc"))
    check("…not with another token", http("/whatsapp?hub.mode=subscribe&hub.verify_token=nope&hub.challenge=abc")[0] == 403)
    check("a call not signed with the app's secret is refused", hook({"type": "text", "text": {"body": "hi"}}, sign="wrong") == 401)

    code = until(lambda: next((s["pair_code"] for s in api("statuses") if s.get("bot_id") == 1 and s.get("pair_code")), None), 10)
    t = time.time(); say(f"pair {code}")
    check("paired", until(lambda: any("Paired" in x for x in texts(t)), 10), texts(t))

    t = time.time(); say("hello there")
    check("typing first", until(lambda: [c for c in CALLS if c["t"] >= t and "typing_indicator" in c], 5))
    check("reply", until(lambda: "OK: hello there" in texts(t), 15), texts(t))
    sqlq = lambda sql, *p: sqlite3.connect(f"{HOME}/mimir.db").execute(sql, p).fetchall()
    check("the chat is named for the person", sqlq("SELECT title FROM chats WHERE external=?", ANA) == [("WhatsApp Ana",)], sqlq("SELECT title FROM chats"))

    # A question: its choices are buttons, and tapping one answers it.
    t = time.time(); say("CHOOSE a day")
    q = until(lambda: [c for c in sent(t) if c.get("type") == "interactive"], 15)
    check("choices as buttons", q and [b["reply"]["title"] for b in q[0]["interactive"]["action"]["buttons"]] == ["Thursday", "Friday", "Something else"], sent(t))
    t = time.time(); tap(q[0]["interactive"]["action"]["buttons"][1]["reply"]["id"])
    check("a tap picks", until(lambda: "You chose: Friday" in texts(t), 10), texts(t))

    # An approval card: buttons if they fit, else numbered; either way it's answered.
    chat = sqlq("SELECT chat_id FROM chats WHERE external=?", ANA)[0][0]
    db = sqlite3.connect(f"{HOME}/mimir.db")
    rid = db.execute("INSERT INTO routines(chat_id, cron, prompt, next_fire) VALUES (?, '0 8 * * *', 'brief me', ?) RETURNING id", (chat, int(time.time()) + 86400)).fetchall()[0][0]
    db.commit()
    t = time.time(); say(f"DELETE ROUTINE {rid}")
    card = until(lambda: [c for c in sent(t) if c["type"] in ("text", "interactive") and "Approve this action?" in json.dumps(c, ensure_ascii=False)], 15)
    check("a card", card, sent(t))
    t = time.time()
    if card and card[0]["type"] == "interactive":
        tap(card[0]["interactive"]["action"]["buttons"][0]["reply"]["id"])
    else:
        say("1")
    check("approved", until(lambda: any(x.startswith("✅ Approved") for x in texts(t)), 10), texts(t))
    check("the reply goes on", until(lambda: any("DONE routine_delete" in x for x in texts(t)), 15), texts(t))

    # A forward is someone else's words: the conversation has read outside content.
    t = time.time(); say("dinner at 8?", context={"forwarded": True})
    check("a forward is answered", until(lambda: any(x.startswith("OK:") for x in texts(t)), 15), texts(t))
    check("…as outside content", sqlq("SELECT COUNT(*) FROM conv_taint WHERE chat_id=?", chat)[0][0] > 0)

    # Files both ways.
    t = time.time(); hook({"type": "document", "document": {"id": "4242", "mime_type": "text/plain", "filename": "note.txt"}})
    check("a file is read", until(lambda: any(x.startswith("OK:") for x in texts(t)), 15), texts(t))
    check("…and its text reaches the AI", "Dentist is on Tuesday at nine" in open(f"{DIR}/ai.log").read())
    # The chat has read outside content, so writing a file asks first.
    t = time.time(); say("FILE")
    card = until(lambda: [c for c in sent(t) if "Approve this action?" in json.dumps(c, ensure_ascii=False)], 15)
    t = time.time()
    tap(card[0]["interactive"]["action"]["buttons"][0]["reply"]["id"]) if card and card[0]["type"] == "interactive" else say("1")
    check("written", until(lambda: any("DONE file_write" in x for x in texts(t)), 15), texts(t))
    t = time.time(); say("SEND FILE")
    check("a file sent back", until(lambda: [c for c in CALLS if c["t"] >= t and c.get("media") and c["name"]] and [c for c in sent(t) if c.get("type") == "document"], 15), CALLS[-3:])

    # A file over 20 MB isn't fetched when Meta says so, and is cut off when it turns out bigger than Meta said (#376).
    t = time.time(); hook({"type": "document", "document": {"id": "5555", "mime_type": "application/pdf", "filename": "big.pdf"}})
    check("a file Meta says is over 20 MB is refused, and said so (#376)", until(lambda: any("big.pdf" in x and "20 MB" in x for x in texts(t)), 15), texts(t))
    check("…without fetching it", not [c for c in CALLS if c["t"] >= t and c.get("fetched") == "/file/5555"])
    t = time.time(); hook({"type": "document", "document": {"id": "5556", "mime_type": "application/pdf", "filename": "liar.pdf"}})
    check("a file bigger than Meta said is cut off at 20 MB (#376)", until(lambda: any("liar.pdf" in x and "20 MB" in x for x in texts(t)), 20), texts(t))

    # A routine's result Meta takes, then reports `failed`: its run shows it wasn't sent (#376).
    rid2 = db.execute("INSERT INTO routines(chat_id, cron, prompt, next_fire) VALUES (?, '0 8 * * *', 'morning brief', ?) RETURNING id", (chat, int(time.time()))).fetchall()[0][0]
    db.commit()
    t = time.time()
    out = until(lambda: [c for c in sent(t) if c.get("type") == "text" and "morning brief" in c["text"]["body"]], 30)
    delivered = lambda: (sqlq("SELECT delivered FROM runs WHERE routine_id=? ORDER BY id DESC LIMIT 1", rid2) or [[None]])[0][0] or ""
    check("the routine's result is sent", out and until(lambda: delivered().startswith("sent to whatsapp"), 10), (out, delivered()))
    if out:
        signed_post({"messaging_product": "whatsapp", "metadata": {"phone_number_id": "100"},
                     "statuses": [{"id": out[-1]["id"], "status": "failed", "recipient_id": ANA, "errors": [{"code": 131047, "title": "Re-engagement message"}]}]})
    check("a failed status shows in its run as not sent (#376)", until(lambda: delivered().startswith("not sent to whatsapp"), 10), delivered())

    # A restart, with Ana's last message two days back and the listener unable to come up for a while.
    server.kill(); server.wait()
    db.execute("INSERT INTO settings(key, value) VALUES ('whatsapp_heard:1:' || ?, ?) ON CONFLICT(key) DO UPDATE SET value=excluded.value", (ANA, str(int(time.time()) - 2 * 86400)))
    db.execute("DELETE FROM routines"); db.commit()
    DOWN[0] = True
    log_at = os.path.getsize(f"{DIR}/server.log")
    server = subprocess.Popen([BIN, "server", "--listen", f"127.0.0.1:{PORT}"], env=env, stderr=err, stdout=err)
    procs.append(server)
    def up():
        try:
            return http("/healthz")[0] == 200
        except urllib.error.URLError:
            return False  # not listening yet
    until(up, 15)
    # The 24-hour window survives it: a routine's result isn't sent, and its run says so.
    rid3 = db.execute("INSERT INTO routines(chat_id, cron, prompt, next_fire) VALUES (?, '0 8 * * *', 'evening brief', ?) RETURNING id", (chat, int(time.time()))).fetchall()[0][0]
    db.commit()
    t = time.time()
    late = lambda: (sqlq("SELECT delivered FROM runs WHERE routine_id=? ORDER BY id DESC LIMIT 1", rid3) or [[None]])[0][0] or ""
    check("after a restart, a send past the 24 hours is refused and shown as not sent (#376)", until(lambda: late().startswith("not sent") and "24 hours" in late(), 30), late())
    check("…and nothing went to WhatsApp", not [c for c in sent(t) if c.get("type") == "text" and "evening brief" in c["text"]["body"]], sent(t))
    # While the listener can't come up, a call for its number is answered 503 (Meta sends it again); one for a number
    # nobody here has is 200 (or Meta would keep trying it for days).
    held = {"from": ANA, "id": f"wamid.in{next(ids)}", "timestamp": str(int(time.time())), "type": "text", "text": {"body": "are you back"}}
    value = lambda: {"messaging_product": "whatsapp", "metadata": {"phone_number_id": "100"}, "contacts": [{"wa_id": ANA, "profile": {"name": "Ana"}}], "messages": [held]}
    check("a call while the listener is still connecting is answered 503 (#376)", signed_post(value()) == 503)
    check("a call for a number nobody here has is answered 200", hook({"type": "text", "text": {"body": "hi"}}, number="999") == 200)
    DOWN[0] = False
    check("the listener comes up", until(lambda: "whatsapp connected" in open(f"{DIR}/server.log").read()[log_at:], 30))
    t = time.time()
    check("Meta's retry is taken (#376)", signed_post(value()) == 200)
    check("…and answered", until(lambda: "OK: are you back" in texts(t), 15), texts(t))
    signed_post(value()); time.sleep(1.5)
    check("…once", texts(t).count("OK: are you back") == 1, texts(t))
finally:
    for p in procs:
        p.kill()
print("ALL PASS" if ok else "SOME FAILED")
sys.exit(0 if ok else 1)
