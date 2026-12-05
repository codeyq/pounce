class _Outside:
    """Talks to Pounce over the Model Context Protocol: to the window when it is open, else to a Pounce of its own."""

    def __init__(self, program=None, options=()):
        import os, subprocess
        self.program = program or os.environ.get("POUNCE") or PROGRAM
        self.n = 0
        self.p = subprocess.Popen([self.program, "mcp", *options], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, encoding="utf-8")
        self._ask("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "pounce-python", "version": VERSION}})
        self._send({"jsonrpc": "2.0", "method": "notifications/initialized"})

    def _send(self, m):
        import json
        self.p.stdin.write(json.dumps(m) + "\n")
        self.p.stdin.flush()

    def _ask(self, method, params):
        import json
        self.n += 1
        n = self.n
        self._send({"jsonrpc": "2.0", "id": n, "method": method, "params": params})
        while True:
            line = self.p.stdout.readline()
            if not line:
                raise PounceError("Pounce has ended")
            m = json.loads(line)
            if m.get("id") == n and "method" not in m:
                if "error" in m:
                    raise PounceError(m["error"].get("message", "error"))
                return m["result"]

    def call(self, tool, args):
        import json
        r = self._ask("tools/call", {"name": "command_run", "arguments": {"id": tool, "args": args}})
        text = "\n".join(c["text"] for c in r.get("content", []) if c.get("type") == "text")
        if r.get("isError"):
            try:
                text = json.loads(text).get("error", text)
            except Exception:
                pass
            raise PounceError(text if isinstance(text, str) else str(text))
        if r.get("structuredContent") is not None:
            return r["structuredContent"]
        try:
            return json.loads(text)
        except Exception:
            return text

    def close(self):
        try:
            self.p.stdin.close()
            self.p.wait(10)
        except Exception:
            self.p.terminate()


def connect(program=None, options=()):
    """A Pounce to talk to. program: the pounce executable (default: POUNCE in the environment, else where this file was made)."""
    return Pounce(_Outside(program, options))
