# Runs one script of Pounce: the calls go to Pounce as lines on the output of this process, the answers come on its input.
import json, sys, io, traceback

_in, _out = sys.stdin, sys.stdout


def _send(m):
    _out.write(json.dumps(m, ensure_ascii=True) + "\n")
    _out.flush()


def _ask(m):
    _send(m)
    line = _in.readline()
    if not line:
        raise SystemExit("Pounce has ended")
    return json.loads(line)


class _Printed(io.TextIOBase):
    def __init__(self):
        self.rest = ""

    def writable(self):
        return True

    def write(self, s):
        self.rest += s
        while "\n" in self.rest:
            line, self.rest = self.rest.split("\n", 1)
            _send({"print": line[:20000]})
        return len(s)

    def flush(self):
        pass

    def last(self):
        if self.rest:
            _send({"print": self.rest[:20000]})
            self.rest = ""


class _Inside:
    def call(self, tool, args):
        r = _ask({"call": tool, "args": args})
        if "error" in r:
            raise PounceError(r["error"])
        return r["ok"]


def _main():
    first = json.loads(_in.readline())
    out = _Printed()
    sys.stdout = sys.stderr = out
    sys.stdin = io.StringIO()
    space = {"__name__": "__main__", "pounce": Pounce(_Inside()), "PounceError": PounceError, "args": first.get("args") or {}}
    try:
        # the value of the last line, if it is one
        import ast
        tree = ast.parse(first["code"], "script")
        last = tree.body.pop() if tree.body and isinstance(tree.body[-1], ast.Expr) else None
        exec(compile(tree, "script", "exec"), space)
        value = eval(compile(ast.Expression(last.value), "script", "eval"), space) if last else space.get("result")
        out.last()
        try:
            json.dumps(value)
        except Exception:
            value = repr(value)
        _send({"done": value})
    except SystemExit as e:
        out.last()
        _send({"done": None} if not e.code else {"error": str(e.code)})
    except BaseException as e:
        out.last()
        line = None
        for f in traceback.extract_tb(e.__traceback__):
            if f.filename == "script":
                line = f.lineno
        if isinstance(e, SyntaxError) and e.filename == "script":
            line = e.lineno
        _send({"error": "%s: %s" % (type(e).__name__, e), "line": line})


_main()
