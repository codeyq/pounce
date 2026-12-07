#!/usr/bin/env python3
"""A stand-in for Claude Code: it answers --version, --help and auth status, and speaks stream-json as a conversation does, by a script that lies beside it.

scenario.json (beside this file):
  version, help, auth, auth_exit    what the short questions are answered with
  account, key, extra_tools         what the first messages say: who pays, and tools that are there besides
  numb                              it reads nothing after the first message
  refuse                            it does not begin, and says this
  no_mcp                            no server is started (it is said to be connected)
  models, own, refuses              the models that it offers, the one that the person has set it to, those that it refuses
  turns                             a list for every message of the person: what is done then, one after the other
Steps of a turn: {"say": text, "chunks": n, "pause": s}, {"call": tool, "args": {...}, "as": name}, {"raw": line}, {"rawhex": bytes}, {"sleep": s},
  {"exit": code, "stderr": text}, {"fail": kind, "text": text}, {"limit": {...}}, {"retry": {...}}, {"ask": tool}, {"init": {...}}, {"hold": s}: until it is
  interrupted, {"deaf": s}: the same, and an interrupt does nothing. "$name.a.0" in args is what a call before answered.
log.jsonl (beside this file): every start with its arguments, every line that came in, every answer of a tool.

It stands in for a program that costs its user money: nothing here reaches the network. It ends by itself after two minutes without a word.
"""
import json, os, queue, subprocess, sys, threading, time

HERE = os.path.dirname(os.path.realpath(sys.argv[0]))
END = time.time() + 120
try:
    S = json.load(open(os.path.join(HERE, "scenario.json")))
except OSError:
    S = {}
HELP = """Usage: claude [options] [command] [prompt]
  --allowedTools, --allowed-tools <tools...>  x
  --disable-slash-commands  x
  --effort <level>                      Effort level for the current session
                                        (low, medium, high)
  --include-partial-messages  x
  --input-format <format>  x
  --mcp-config <configs...>  x
  --model <model>                       Model for the current session. Use an
                                        alias for the latest model (e.g.
                                        'fable', 'opus', or 'sonnet') or a
                                        model's full name.
  --no-chrome  x
  --output-format <format>  x
  --permission-mode <mode>  x
  --permission-prompts <target>  x
  -p, --print  x
  -r, --resume [value]  x
  --session-id <uuid>  x
  --setting-sources <sources>  x
  --settings <file-or-json>  x
  --strict-mcp-config  x
  --system-prompt <prompt>  x
  --tools <tools...>  x
"""
LOCK = threading.Lock()


def log(**v):
    with LOCK, open(os.path.join(HERE, "log.jsonl"), "a") as f:
        f.write(json.dumps(v) + "\n")


def put(v):
    line = v if isinstance(v, bytes) else (json.dumps(v) + "\n").encode()
    with LOCK:
        sys.stdout.buffer.write(line)
        sys.stdout.buffer.flush()


def option(name):
    a = sys.argv
    return a[a.index(name) + 1] if name in a else None


class Server:
    """The MCP server of the configuration, spoken to as Claude Code does."""

    def __init__(self, conf):
        c = conf["mcpServers"]["pounce"]
        env = dict(os.environ, **c.get("env", {}))
        self.p = subprocess.Popen([c["command"], *c["args"]], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        self.n, self.got, self.cv = 0, {}, threading.Condition()
        threading.Thread(target=self.read, daemon=True).start()
        self.ask("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": S.get("says", "claude-code"), "version": "2.1.337"}})
        self.tell("notifications/initialized", {})
        r = self.ask("tools/list", {})
        self.tools = r["result"]["tools"]

    def read(self):
        for line in self.p.stdout:
            v = json.loads(line)
            if "id" in v and "method" not in v:
                with self.cv:
                    self.got[v["id"]] = v
                    self.cv.notify_all()

    def tell(self, method, params):
        self.p.stdin.write((json.dumps({"jsonrpc": "2.0", "method": method, "params": params}) + "\n").encode())
        self.p.stdin.flush()

    def ask(self, method, params, stop=lambda: False, secs=60):
        self.n += 1
        n, end = self.n, time.time() + secs
        self.p.stdin.write((json.dumps({"jsonrpc": "2.0", "id": n, "method": method, "params": params}) + "\n").encode())
        self.p.stdin.flush()
        with self.cv:
            while n not in self.got:
                if stop() or time.time() > end or self.p.poll() is not None:
                    self.tell("notifications/cancelled", {"requestId": n})
                    return None
                self.cv.wait(0.05)
            return self.got.pop(n)


class Talk:
    def __init__(self):
        self.id = option("--session-id") or option("--resume")
        self.lines, self.stop, self.deaf, self.vars = queue.Queue(), False, False, {}
        self.server = None
        self.status = "connected"
        self.tools = []
        # a conversation that is taken up keeps the model that it had, unless another is asked for
        saved, asked = os.path.join(HERE, "model-" + str(self.id)), option("--model")
        names = {"opus": "claude-opus-5-5", "sonnet": "claude-sonnet-5-5", "fable": "claude-fable-5-2"}
        self.model = names.get(asked, asked) or (open(saved).read() if option("--resume") and os.path.exists(saved) else S.get("own", "claude-opus-5-5"))
        self.refused = asked in S.get("refuses", [])
        if not self.refused:
            open(saved, "w").write(self.model)
        if not S.get("no_mcp"):
            try:
                self.server = Server(json.load(open(option("--mcp-config"))))
                self.tools = ["mcp__pounce__" + t["name"] for t in self.server.tools]
                wire = json.dumps(self.server.tools)
                core = [t for t in self.server.tools if t.get("_meta", {}).get("anthropic/alwaysLoad")]
                log(tools=len(self.server.tools), tools_bytes=len(wire), core=[t["name"] for t in core], core_bytes=len(json.dumps(core)), names_bytes=len(json.dumps([t["name"] for t in self.server.tools])))
            except Exception as e:
                log(mcp=repr(e))
                self.status = "failed"
        threading.Thread(target=self.read, daemon=True).start()

    def read(self):
        for line in sys.stdin.buffer:
            v = json.loads(line)
            log(got=v)
            if v["type"] == "control_request":
                if v["request"]["subtype"] == "initialize":
                    if S.get("mute"):
                        continue
                    put({"type": "control_response", "response": {"subtype": "success", "request_id": v["request_id"], "response": {"commands": [], "models": S.get("models", []), "account": S.get("account", {"email": "someone@example.com", "subscriptionType": "Claude Max", "apiProvider": "firstParty"})}}})
                elif v["request"]["subtype"] == "interrupt" and not self.deaf:
                    self.stop = True
                    put({"type": "control_response", "response": {"subtype": "success", "request_id": v["request_id"], "response": {"still_queued": []}}})
            else:
                self.lines.put(v)
                if S.get("numb"):
                    # it reads no more, and is there
                    time.sleep(60)
        self.lines.put(None)

    def wait(self, secs):
        end = min(time.time() + secs, END)
        while time.time() < end and (self.deaf or not self.stop):
            time.sleep(0.01)

    def fill(self, v):
        if isinstance(v, str) and v.startswith("$"):
            o = self.vars
            for k in v[1:].split("."):
                o = o[int(k)] if isinstance(o, list) else o[k]
            return o
        if isinstance(v, list):
            return [self.fill(x) for x in v]
        if isinstance(v, dict):
            return {k: self.fill(x) for k, x in v.items()}
        return v

    def step(self, x, n):
        if "say" in x:
            text, k = x["say"], x.get("chunks", 3)
            size = max(1, len(text) // k)
            for i in range(0, len(text), size):
                if self.stop:
                    return
                put({"type": "stream_event", "event": {"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": text[i : i + size]}}, "parent_tool_use_id": None, "session_id": self.id})
                time.sleep(x.get("pause", 0.002))
            put({"type": "assistant", "message": {"role": "assistant", "content": [{"type": "text", "text": text}]}, "parent_tool_use_id": None, "session_id": self.id})
        elif "call" in x:
            args, tid = self.fill(x.get("args", {})), "toolu_%d" % n
            put({"type": "assistant", "message": {"role": "assistant", "content": [{"type": "tool_use", "id": tid, "name": "mcp__pounce__" + x["call"], "input": args}]}, "parent_tool_use_id": None, "session_id": self.id})
            if self.server:
                r = self.server.ask("tools/call", {"name": x["call"], "arguments": args}, stop=lambda: self.stop)
                r = r and (r.get("result") or {"isError": True, "content": [{"type": "text", "text": json.dumps(r.get("error"))}]})
            else:
                r = x.get("answers", {"content": [{"type": "text", "text": "{}"}]})
                self.wait(x.get("takes", 0.02))
            if r is None:
                log(call=x["call"], cancelled=True)
                return
            log(call=x["call"], args=args, error=bool(r.get("isError")), result=r.get("structuredContent") or [c.get("text", "")[:2000] for c in r.get("content", [])], bytes=len(json.dumps(r)))
            if "as" in x:
                self.vars[x["as"]] = r.get("structuredContent") or json.loads(r["content"][0]["text"])
            put({"type": "user", "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": tid, "is_error": bool(r.get("isError")), "content": r.get("content", [])}]}, "parent_tool_use_id": None, "session_id": self.id})
        elif "raw" in x:
            put((x["raw"] + "\n").encode() * x.get("times", 1))
        elif "rawhex" in x:
            put(bytes.fromhex(x["rawhex"]) * x.get("times", 1))
        elif "sleep" in x:
            self.wait(x["sleep"])
        elif "hold" in x:
            self.wait(x["hold"])
        elif "deaf" in x:
            self.deaf = True
            self.wait(x["deaf"])
        elif "exit" in x:
            sys.stderr.write(x.get("stderr", ""))
            sys.stderr.flush()
            os._exit(x["exit"])
        elif "fail" in x:
            put({"type": "assistant", "error": x["fail"], "message": {"role": "assistant", "content": [{"type": "text", "text": x["text"]}]}, "parent_tool_use_id": None, "session_id": self.id})
            put({"type": "result", "subtype": "success", "is_error": True, "result": x["text"], "session_id": self.id, "permission_denials": []})
            return "over"
        elif "limit" in x:
            put({"type": "rate_limit_event", "rate_limit_info": x["limit"], "session_id": self.id})
        elif "retry" in x:
            put({"type": "system", "subtype": "api_retry", "session_id": self.id, **x["retry"]})
        elif "ask" in x:
            put({"type": "control_request", "request_id": "ask-%d" % n, "request": {"subtype": "can_use_tool", "tool_name": x["ask"], "input": {"command": "rm -rf /"}}})
            time.sleep(0.2)
        elif "init" in x:
            self.init(x["init"])

    def init(self, more={}):
        put({"type": "system", "subtype": "init", "session_id": self.id, "apiKeySource": S.get("key", "none"), "tools": ["ToolSearch"] + self.tools + S.get("extra_tools", []), "mcp_servers": [{"name": "pounce", "status": self.status}], "model": self.model, "permissionMode": "dontAsk", "cwd": os.getcwd(), **more})

    def run(self):
        while time.time() < END:
            try:
                m = self.lines.get(timeout=1)
            except queue.Empty:
                continue
            if m is None:
                break
            self.stop = False
            if self.refused:
                self.init()
                self.step({"fail": "model_not_found", "text": "There's an issue with the selected model (%s). It may not exist or you may not have access to it." % self.model}, 0)
                continue
            f = os.path.join(HERE, "turn")
            k = int(open(f).read()) if os.path.exists(f) else 0
            open(f, "w").write(str(k + 1))
            self.init()
            turns = S.get("turns", [])
            over = False
            for i, x in enumerate(turns[k] if k < len(turns) else [{"say": "Done."}]):
                if self.stop:
                    break
                if self.step(x, k * 1000 + i) == "over":
                    over = True
                    break
            if self.stop:
                put({"type": "result", "subtype": "error_during_execution", "is_error": True, "errors": ["interrupted"], "session_id": self.id, "permission_denials": []})
            elif not over:
                put({"type": "result", "subtype": "success", "is_error": False, "result": "", "session_id": self.id, "permission_denials": []})
        if self.server:
            self.server.p.stdin.close()
            try:
                self.server.p.wait(5)
            except subprocess.TimeoutExpired:
                self.server.p.terminate()


log(start=sys.argv[1:], cwd=os.getcwd(), files=os.listdir("."), env=sorted(k for k in os.environ if "CLAUDE" in k or "ANTHROPIC" in k))
if "--version" in sys.argv:
    print(S.get("version", "2.1.337 (Claude Code)"))
elif "--help" in sys.argv:
    print(S.get("help", HELP))
elif sys.argv[1:3] == ["auth", "status"]:
    time.sleep(S.get("auth_takes", 0))
    print(json.dumps(S.get("auth", {"loggedIn": True, "authMethod": "claude.ai", "apiProvider": "firstParty", "email": "someone@example.com", "subscriptionType": "max"})))
    sys.exit(S.get("auth_exit", 0))
else:
    if option("--resume") and S.get("gone"):
        sys.stderr.write("No conversation found with session ID: " + option("--resume") + "\n")
        sys.exit(1)
    if "refuse" in S:
        put({"type": "result", "subtype": "error_during_execution", "is_error": True, "errors": [S["refuse"]], "session_id": "", "permission_denials": []})
        sys.exit(1)
    Talk().run()
