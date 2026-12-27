"""A scripted fake AI with an OpenAI-compatible /chat/completions, for testing what bots do with their tools end to end
without a real model. Point a bot at it: AI account "OpenAI-compatible", base URL http://127.0.0.1:8899/v1, any key.

    python3 scripts/fake-ai.py [port]

The bot's name comes from its instructions ("Your name is …"). A bot named Search answers "SEARCH-ANSWER: …" to any
task. Any other bot looks at your latest message for a word in capitals and calls the tool it stands for, then
replies "DONE <tool>: <the tool's result>":

    REMIND SAM → routine_create for Sam    HOUSEHOLD → memory_store to the household
    EMAIL (email not connected) → points to Settings → Email, from its <not_connected> instructions
    ASK SEARCH → ask_bot    MAKE BOT → bot_create    ROUTINE → routine_create    REMEMBER → memory_store
    FORGET <n> → memory_forget(n)    CHOOSE → ask_choice    FILE → file_write    LIST FILES → file_list    DELETE ROUTINE <n> → routine_delete(n)
    SEND FILE → send_file(notes/trip.md)    CARD → card_write(Shopping: oat milk, eggs)    FETCH → web_fetch(https://blocked.example/page)
    SHOW CARD → demo__show(Cape Town), the interactive card of scripts/fake-mcp-app.py
    CHART → chart(Spending per month: groceries and eating out in €, with a gap)
    BRING <Name> → bring_in(<Name>) in a group chat: the first name after BRING that isn't the bot's own

A comment on part of a file or card (the app's "Ask for a change") looks at the person's words under the quoted part:
SHORTER changes just that part (file_write mode part, or card_write part), keeping its first line with " (shorter)";
EVERYTHING rewrites the whole file or card instead, which Mimir refuses. Anything else there is answered "OK".

Asked to turn a person's words into Never or ask first checks, it proposes "outside <domain>" as an email rule and
"open <site>" or "visit <site>" as a site rule, and says it can't check rudeness.

A routine asked to say URGENT when the person's rule holds, about something DELAYED, says so.
Anything else gets "OK: <your message>". A message with SLOW in it is answered after 3 seconds (any bot), for
switching away mid-reply; "SLOW <n>" waits n seconds. "LONG <n>" answers with about n characters in paragraphs
("Paragraph 1: …"), for replies split into parts; "TRICKLE <n>" streams its answer a word at a time for n seconds
(when asked to stream), for drafts that get edited; "STALL <n>" streams one word, then nothing for n seconds, for a
reply stopped when nothing happens. Each request is logged to stdout.

It also stands in for ChatGPT's sign-in and Responses API ("Sign in with ChatGPT"): start the server with
MIMIR_CHATGPT_AUTH=http://127.0.0.1:8899 MIMIR_CHATGPT_API=http://127.0.0.1:8899/v1. The fake sign-in code is
"nonce:<the nonce from the sign-in address>". Requests that break the route's rules (stored items, tools outside a
namespace, forbidden fields) get the 400 the real one would; web search is "not offered", and LIMIT in a message
answers with the plan's usage limit.

Speech to text (/v1/audio/transcriptions, whisper-1, for dictation and voice notes with the OpenAI-compatible key):
start the server with OPENAI_BASE_URL=http://127.0.0.1:8899/v1. A WAV with sound in it is heard as "Fake words from
<n.n> seconds of audio"; a silent one as "".

And for xAI's device-code sign-in ("Sign in with your Grok plan"): start the server with MIMIR_XAI_AUTH=http://127.0.0.1:8899
MIMIR_XAI_API=http://127.0.0.1:8899/v1. The code counts as confirmed on the second time Mimir asks; NOPLAN in a message
answers with the 403 xAI gives a plan it won't serve.
"""
import base64, json, re, sys, time, urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PORT = int(sys.argv[1]) if len(sys.argv) > 1 else 8899
SCRIPT = [
    ("REMIND SAM", "routine_create", lambda m: {"at": time.strftime("%Y-%m-%d 18:00", time.localtime(time.time() + 86400)), "prompt": "Remind Sam to take the bins out", "for": "Sam"}),
    ("HOUSEHOLD", "memory_store", lambda m: {"type": "task", "title": "Shopping list", "body": "milk, bread", "household": True}),
    ("ASK SEARCH", "ask_bot", lambda m: {"bot": "Search", "task": "Check the title tag of heymimir.app"}),
    ("MAKE BOT", "bot_create", lambda m: {"name": "Scout", "role": "You watch prices and only speak up when one drops."}),
    ("DELETE ROUTINE", "routine_delete", lambda m: {"id": int(re.search(r"DELETE ROUTINE (\d+)", m).group(1))}),
    ("ROUTINE", "routine_create", lambda m: {"cron": "0 8 * * *", "prompt": "Brief me on tech news"}),
    ("REMEMBER", "memory_store", lambda m: {"type": "knowledge", "title": "Dentist", "body": "Dr. Lee in Stellenbosch", "source": "user said"}),
    ("FORGET", "memory_forget", lambda m: {"id": int(re.search(r"FORGET (\d+)", m).group(1))}),
    ("CHOOSE", "ask_choice", lambda m: {"question": "Which day?", "options": ["Thursday", "Friday"]}),
    ("LIST FILES", "file_list", lambda m: {}),
    ("SEND FILE", "send_file", lambda m: {"path": "notes/trip.md"}),
    ("CHART", "chart", lambda m: {"title": "Spending per month", "kind": "line", "unit": "€", "labels": ["Jan", "Feb", "Mar", "Apr", "May"],
                                  "series": [{"name": "Groceries", "values": [320, 295.5, 340, None, 310]}, {"name": "Eating out", "values": [80, 120, 60, 95, 140]}]}),
    ("SHOW CARD", "demo__show", lambda m: {"city": "Cape Town"}),
    ("CARD", "card_write", lambda m: {"title": "Shopping", "body": "- [ ] oat milk\n- [ ] eggs"}),
    ("FILE", "file_write", lambda m: {"path": "notes/trip.md", "content": "- passport\n", "mode": "create"}),
    ("FETCH", "web_fetch", lambda m: {"url": "https://blocked.example/page"}),
]


def comment_call(msg):
    """The tool call for a comment on part of a file or card, or None (see the header)."""
    m = re.search(r"<about_part>\n\[About this part of (.+?), which the person selected[^\n]*\n(?:<document[^\n]*\n)?([\s\S]*?)\n(?:</document>\n)?\[Change only[^\n]*\n</about_part>\n([\s\S]*)", msg)
    if not m:
        return None
    name, part, words = m[1], m[2], m[3]
    card = re.match(r"the card \u201c(.*)\u201d$", name)
    if "SHORTER" in words:
        new = part.split("\n")[0] + " (shorter)"
        return ("card_write", {"title": card[1], "body": new, "part": True}) if card else ("file_write", {"path": name, "content": new, "mode": "part"})
    if "EVERYTHING" in words:
        return ("card_write", {"title": card[1], "body": "- [ ] everything rewritten"}) if card else ("file_write", {"path": name, "content": "Everything rewritten.\n", "mode": "replace"})
    return None


def text_of(c):
    t = c if isinstance(c, str) else " ".join(p.get("text", "") for p in c or [] if isinstance(p, dict))
    return re.sub(r"\ANow: [^\n]*\n\n", "", t)  # the time line each turn's message starts with


class H(BaseHTTPRequestHandler):
    def log_message(self, *a): pass

    def reply(self, msg):
        b = json.dumps({"id": "fake", "object": "chat.completion", "model": "fake", "choices": [{"index": 0, "message": msg, "finish_reason": "stop"}],
                        "usage": {"prompt_tokens": 10, "completion_tokens": 5}}).encode()
        self.send_response(200); self.send_header("content-type", "application/json"); self.send_header("content-length", str(len(b))); self.end_headers(); self.wfile.write(b)

    def transcribe(self, raw):
        # The multipart body's file part: a 16-bit WAV. Its length, and whether any of it is louder than a whisper.
        wav = raw[raw.find(b"RIFF"):] if b"RIFF" in raw else b""
        at = wav.find(b"data")
        data = wav[at + 8:at + 8 + int.from_bytes(wav[at + 4:at + 8], "little")] if at >= 0 else b""
        samples = [int.from_bytes(data[i:i + 2], "little", signed=True) for i in range(0, len(data) - 1, 2)]
        if not samples:
            return self.send_json(400, {"error": {"message": "no audio file"}})
        loud = max(abs(x) for x in samples) > 300
        print(f"[transcribe] {len(samples) / 16000:.1f} s loud={loud}", flush=True)
        self.send_json(200, {"text": f"Fake words from {len(samples) / 16000:.1f} seconds of audio" if loud else ""})

    def send_json(self, status, v):
        b = json.dumps(v).encode()
        self.send_response(status); self.send_header("content-type", "application/json"); self.send_header("content-length", str(len(b))); self.end_headers(); self.wfile.write(b)

    def do_GET(self):  # model list (a ChatGPT plan's has slugs, names and visibility)
        b = json.dumps({"data": [{"id": "fake", "slug": "fake-plan", "display_name": "Fake Plan", "visibility": "list"}, {"id": "hidden", "slug": "hidden", "visibility": "hide"}]}).encode()
        self.send_response(200); self.send_header("content-type", "application/json"); self.send_header("content-length", str(len(b))); self.end_headers(); self.wfile.write(b)

    def do_POST(self):
        raw = self.rfile.read(int(self.headers.get("content-length") or 0))
        if self.path.startswith("/api/accounts/oauth/"):
            return self.oauth(dict(urllib.parse.parse_qsl(raw.decode())))
        if self.path.startswith("/oauth2/"):
            return self.xai_oauth(dict(urllib.parse.parse_qsl(raw.decode())))
        if self.path.endswith("/audio/transcriptions"):
            return self.transcribe(raw)
        req = json.loads(raw or b"{}")
        if self.path.endswith("/responses"):
            return self.respond_api(req)
        msgs = req.get("messages", [])
        system = " ".join(text_of(m.get("content")) for m in msgs if m.get("role") == "system")
        bot = (re.search(r"Your name is ([^.]+)\.", system) or [None, "?"])[1]
        users = [text_of(m.get("content")) for m in msgs if m.get("role") == "user"]
        last_user = users[-1] if users else ""
        last = msgs[-1] if msgs else {}
        print(f"[{bot}] last={last.get('role')} user={last_user[-80:]!r}", flush=True)
        if self.headers.get("authorization") == "Bearer grok-access" and "NOPLAN" in last_user:
            return self.send_json(403, {"code": "The caller does not have permission to execute the specified operation", "error": "no API on this plan"})
        if "SLOW" in last_user and last.get("role") == "user":
            time.sleep(int((re.search(r"SLOW (\d+)", last_user) or [0, 3])[1]))
        if (m := re.search(r"TRICKLE (\d+)", last_user)) and req.get("stream") and last.get("role") == "user":
            self.send_response(200); self.send_header("content-type", "text/event-stream"); self.end_headers()
            try:
                for i in range(int(m[1]) * 4):
                    self.wfile.write(b"data: " + json.dumps({"choices": [{"index": 0, "delta": {"content": f"word{i} "}}]}).encode() + b"\n\n"); self.wfile.flush(); time.sleep(0.25)
                self.wfile.write(b'data: {"choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}]}\n\ndata: [DONE]\n\n')
            except (BrokenPipeError, ConnectionResetError):
                pass  # Mimir stopped the reply
            return
        if (m := re.search(r"STALL (\d+)", last_user)) and req.get("stream") and last.get("role") == "user":
            self.send_response(200); self.send_header("content-type", "text/event-stream"); self.end_headers()
            self.wfile.write(b"data: " + json.dumps({"choices": [{"index": 0, "delta": {"content": "Looking "}}]}).encode() + b"\n\n"); self.wfile.flush()
            time.sleep(int(m[1])); return
        if (m := re.search(r"LONG (\d+)", last_user)) and last.get("role") == "user":
            paras = [f"Paragraph {i}: " + "lorem ipsum dolor " * 20 for i in range(1, int(m[1]) // 375 + 2)]
            return self.reply({"role": "assistant", "content": "\n\n".join(paras)})
        if bot == "Search":
            return self.reply({"role": "assistant", "content": f"SEARCH-ANSWER: the title tag is fine (asked: {last_user[-60:]})"})
        # The one-time "get to know me" pass: one suggestion per email sender line it was shown.
        if "get to know them" in system:
            senders = re.findall(r"^- [^|]+\| ([^|]+) \|", last_user, re.M)
            return self.reply({"role": "assistant", "content": json.dumps([{"action": "add", "type": "knowledge", "title": f"Writes to you: {s.strip()}", "body": f"{s.strip()} emails you.", "reason": "Found in your email: a recent message"} for s in senders[:3]])})
        # Never or ask first, in the person's words: checks for the words it knows, and what it can't check.
        if "turn a person's rule for their AI bots into checks" in system:
            rules = [{"kind": "email", "pattern": "!" + m[1], "action": "deny"} for m in re.finditer(r"outside (\S+\.[a-z]+)", last_user)]
            rules += [{"kind": "site", "pattern": m[1], "action": "deny"} for m in re.finditer(r"(?:open|visit) (\S+\.[a-z]+)", last_user)]
            cant = "Mimir can't check how polite a reply is: it only sees where things go and what's sent." if "rude" in last_user else ""
            return self.reply({"role": "assistant", "content": json.dumps({"rules": rules, "cant": cant})})
        # Asked for email while it isn't connected: the bot points at the setting, as its instructions say.
        if "EMAIL" in last_user and "<not_connected>" in system and "Settings → Email" in system:
            return self.reply({"role": "assistant", "content": "Your email isn't connected yet. Connect it in Settings → Email and I'll try again."})
        if last.get("role") == "tool":
            # What the tool said, back to the person.
            name = next((c["function"]["name"] for m in reversed(msgs) if m.get("role") == "assistant" for c in m.get("tool_calls") or []), "?")
            return self.reply({"role": "assistant", "content": f"DONE {name}: {text_of(last.get('content'))[:300]}"})
        if "DELAYED" in last_user and "own rule holds now" in last_user:
            return self.reply({"role": "assistant", "content": "URGENT\nYour flight is DELAYED by 3 hours."})
        if call := comment_call(last_user):
            return self.reply({"role": "assistant", "content": None, "tool_calls": [{"id": "call1", "type": "function", "function": {"name": call[0], "arguments": json.dumps(call[1])}}]})
        # The latest line that says BRING: in a group chat, the person's message is one line of the conversation handed over.
        if others := [n for n in re.findall(r"BRING (\w+)", ([l for l in last_user.splitlines() if "BRING" in l] or [""])[-1]) if n.lower() != bot.lower()]:
            return self.reply({"role": "assistant", "content": None, "tool_calls": [
                {"id": "call1", "type": "function", "function": {"name": "bring_in", "arguments": json.dumps({"bot": others[0], "reason": "its turn"})}}]})
        for word, tool, args in SCRIPT:
            if word in last_user:
                return self.reply({"role": "assistant", "content": None, "tool_calls": [
                    {"id": "call1", "type": "function", "function": {"name": tool, "arguments": json.dumps(args(last_user))}}]})
        return self.reply({"role": "assistant", "content": f"OK: {last_user[-100:]}"})

    # ---- Sign in with ChatGPT ----

    def oauth(self, form):
        if self.path.endswith("/revoke"):
            return self.send_json(200, {})
        if form.get("grant_type") == "refresh_token":
            return self.send_json(200, {"access_token": "fake-access", "refresh_token": "r2", "expires_in": 3600})
        code = form.get("code", "")
        if not code.startswith("nonce:") or not form.get("code_verifier") or form.get("resource") != "https://api.openai.com/v1":
            return self.send_json(400, {"error": "invalid_grant"})
        b64 = lambda v: base64.urlsafe_b64encode(json.dumps(v).encode()).decode().rstrip("=")
        claims = {"iss": f"http://127.0.0.1:{PORT}", "aud": form["client_id"], "nonce": code[6:], "exp": int(time.time()) + 3600, "email": "you@example.com", "sub": "u1"}
        print(f"[chatgpt] signed in, client {form['client_id']}", flush=True)
        self.send_json(200, {"access_token": "fake-access", "refresh_token": "r1", "id_token": f"e30.{b64(claims)}.sig", "expires_in": 3600, "token_type": "Bearer"})

    # ---- Sign in with your Grok plan (xAI's device code) ----

    polls = 0

    def xai_oauth(self, form):
        if form.get("client_id") != "b1a00492-073a-47ea-816f-4c329264a828":
            return self.send_json(401, {"error": "invalid_client"})
        if self.path == "/oauth2/device/code":
            H.polls = 0
            if "api:access" not in form.get("scope", ""):
                return self.send_json(400, {"error": "invalid_scope"})
            return self.send_json(200, {"device_code": "dev1", "user_code": "ABCD-1234", "verification_uri": f"http://127.0.0.1:{PORT}/device",
                                        "verification_uri_complete": f"http://127.0.0.1:{PORT}/device?user_code=ABCD-1234", "expires_in": 600, "interval": 1})
        if form.get("grant_type") == "urn:ietf:params:oauth:grant-type:device_code" and form.get("device_code") == "dev1":
            H.polls += 1
            if H.polls < 2:
                return self.send_json(400, {"error": "authorization_pending"})
            b64 = lambda v: base64.urlsafe_b64encode(json.dumps(v).encode()).decode().rstrip("=")
            print("[xai] signed in with a Grok plan", flush=True)
            return self.send_json(200, {"access_token": "grok-access", "refresh_token": "gr1", "id_token": f"e30.{b64({'email': 'grok@example.com'})}.sig", "expires_in": 900})
        if form.get("grant_type") == "refresh_token" and form.get("refresh_token", "").startswith("gr"):
            return self.send_json(200, {"access_token": "grok-access", "refresh_token": "gr2", "expires_in": 900})
        self.send_json(400, {"error": "invalid_grant"})

    def respond_api(self, req):
        if self.headers.get("authorization") != "Bearer fake-access":
            return self.send_json(401, {"detail": "bad token"})
        bad = [k for k in ("temperature", "max_output_tokens", "previous_response_id", "user", "metadata") if k in req]
        items = req.get("input", [])
        tools = req.get("tools", [])
        if req.get("store") is not False or req.get("stream") is not True or bad or "instructions" not in req:
            return self.send_json(400, {"error": {"code": "subscription_sharing_unsupported_capability", "message": f"preview rules: {bad}"}})
        if any(t.get("type") == "web_search" for t in tools):
            return self.send_json(400, {"error": {"code": "subscription_sharing_unsupported_capability", "message": "web search isn't offered here"}})
        if any(t.get("type") == "function" for t in tools):
            return self.send_json(400, {"error": {"code": "subscription_sharing_unsupported_capability", "message": "function tools must be in a namespace"}})
        if any(isinstance(i, dict) and "id" in i for i in items):
            return self.send_json(400, {"error": {"code": "invalid_request_error", "message": "Items are not persisted when store is false"}})
        bot = (re.search(r"Your name is ([^.]+)\.", req["instructions"]) or [None, "?"])[1]
        users = [text_of(i.get("content")) for i in items if i.get("role") == "user"]
        last_user, last = (users[-1] if users else ""), (items[-1] if items else {})
        print(f"[{bot} via chatgpt] last={last.get('type') or last.get('role')} user={last_user[-80:]!r}", flush=True)
        self.send_response(200); self.send_header("content-type", "text/event-stream"); self.end_headers()
        ev = lambda v: self.wfile.write(f"event: {v['type']}\ndata: {json.dumps(v)}\n\n".encode())
        done = {"type": "response.completed", "response": {"model": req["model"], "usage": {"input_tokens": 20, "output_tokens": 4}, "output": []}}
        if "LIMIT" in last_user:
            return ev({"type": "response.failed", "response": {"error": {"code": "subscription_sharing_usage_limit_exceeded", "message": "weekly cap"}}})
        def say(text):
            for part in (text[:5], text[5:]):
                ev({"type": "response.output_text.delta", "delta": part})
            ev({"type": "response.output_item.done", "item": {"type": "message", "id": "msg_1", "role": "assistant", "content": [{"type": "output_text", "text": text}]}})
            ev(done)
        if req["instructions"].startswith("You label a conversation"):
            return say("Planning the week\nWe picked Monday.")
        if last.get("type") == "function_call_output":
            name = next((i["name"] for i in reversed(items) if i.get("type") == "function_call"), "?")
            return say(f"DONE {name}: {str(last.get('output'))[:300]}")
        for word, tool, args in SCRIPT:
            if word in last_user:
                ev({"type": "response.output_item.done", "item": {"type": "reasoning", "id": "rs_1", "summary": [], "encrypted_content": "opaque"}})
                ev({"type": "response.output_item.done", "item": {"type": "function_call", "id": "fc_1", "call_id": "call1", "namespace": "mimir", "name": tool, "arguments": json.dumps(args(last_user))}})
                return ev(done)
        say(f"OK: {last_user[-100:]}")


print(f"fake AI on http://127.0.0.1:{PORT}/v1", flush=True)
ThreadingHTTPServer(("127.0.0.1", PORT), H).serve_forever()
