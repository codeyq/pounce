# Runs one script of Pounce. Its calls go to Pounce as lines on one pipe, the answers come on another, and both are this process's alone: no program that it starts has them (what
# os.dup makes is closed in every one: PEP 446). Such a program reads nothing, and what it writes is printed, like what the script prints. It is never a call.
import json, os, sys, threading, traceback

_IN, _OUT, _ME = os.dup(0), os.dup(1), os.getpid()
_null = os.open(os.devnull, os.O_RDONLY)
os.dup2(_null, 0)
os.close(_null)
os.dup2(2, 1)
for _f in (sys.stdout, sys.stderr):
    _f.reconfigure(encoding="utf-8", errors="backslashreplace", line_buffering=True)
_answers = os.fdopen(_IN, "rb", closefd=False)
# (the mark of every line that this process says: Pounce has told it nobody else)
_key, _n, _ours = "", 0, True
_pounce, _ended = os.getppid(), False
# (Pounce reads a line up to this long)
_LONGEST = (16 << 20) - 1
_says, _asks = threading.Lock(), threading.Lock()


def _forked():
    # (a copy of the script, which shares its pipes: what is said to Pounce and what is answered stays with the script)
    global _ours
    if _ours:
        _ours = False
        os.close(_IN)
        os.close(_OUT)


os.register_at_fork(after_in_child=_forked)


def _gone():
    # (what it has started ends with it: _with_pounce, _last)
    global _ended
    _ended = True
    return SystemExit("Pounce has ended")


def _read(v):
    # what Pounce cannot read is told to whoever says it: a line that is no JSON is never answered
    if isinstance(v, float) and not (v - v == 0.0):
        raise ValueError("%r is not a number that Pounce reads" % v)
    if isinstance(v, int) and not -(1 << 63) <= v < 1 << 64:
        raise ValueError("a whole number has at most 64 bits")
    if isinstance(v, str):
        try:
            v.encode()
        except UnicodeEncodeError:
            raise ValueError("a text has half of a letter in it (%s)" % ascii(v[:40]))
    if isinstance(v, dict):
        for k, x in v.items():
            _read(k)
            _read(x)
    elif isinstance(v, (list, tuple)):
        for x in v:
            _read(x)


def _line(m):
    _read(m)
    b = (json.dumps(dict(m, key=_key), ensure_ascii=True, allow_nan=False) + "\n").encode()
    if len(b) > _LONGEST:
        raise ValueError("it has %d MB: what is said to Pounce at once has up to 16" % (len(b) >> 20))
    return b


def _send(m):
    b = memoryview(_line(m))
    with _says:
        while len(b):
            try:
                b = b[os.write(_OUT, b):]
            except OSError:
                raise _gone()


def _ask(m):
    global _n
    if os.getpid() != _ME:
        raise PounceError("commands are called by the script itself, not by a process that it has forked")
    # (one call at a time, whichever thread makes it)
    with _asks:
        _n += 1
        n = _n
        try:
            _send(dict(m, n=n))
        except (ValueError, TypeError, RecursionError) as e:
            raise PounceError("%s: this call cannot be made: %s" % (m["call"], e))
        while True:
            line = _answers.readline()
            if not line:
                raise _gone()
            r = json.loads(line)
            # (that of a call for which the script did not wait is nobody's; one that could not be read has no number)
            if r.get("n") == n or r.get("unread"):
                return r


def _all_end():
    import signal, time

    try:
        if os.getpgrp() == os.getpid():
            os.killpg(os.getpgrp(), signal.SIGTERM)
            time.sleep(2)
    finally:
        os._exit(1)


def _with_pounce():
    # whatever way Pounce has ended, what it started ends too, with what that has started
    import time

    while os.getppid() == _pounce:
        time.sleep(0.5)
    _all_end()


def _last():
    # the script learnt of it by its pipe, and has ended in order, before _with_pounce has looked: the same. (Its pipes are closed a moment before Pounce is gone. One that Pounce stops is
    # ended by Pounce, with what it has started.)
    import time

    if not _ended or os.getpid() != _ME:
        return
    for _ in range(200):
        if os.getppid() != _pounce:
            _all_end()
        time.sleep(0.01)


class _Inside:
    def call(self, tool, args):
        r = _ask({"call": tool, "args": args})
        if "error" in r:
            raise PounceError(r["error"])
        return r["ok"]


def _threads():
    # as at the end of every program, its threads are waited for
    getattr(threading, "_shutdown", lambda: None)()


def _text(e):
    return str(e).encode("utf-8", "backslashreplace").decode()[:100000]


def _printed():
    for f in (sys.stdout, sys.stderr, sys.__stdout__, sys.__stderr__):
        try:
            f.flush()
        except Exception:
            pass


def _main():
    global _key

    threading.Thread(target=_with_pounce, daemon=True).start()
    first = json.loads(_answers.readline())
    _key = first["key"]
    space = {"__name__": "__main__", "pounce": Pounce(_Inside()), "PounceError": PounceError, "args": first.get("args") or {}}
    try:
        # the value of the last line, if it is one
        import ast
        tree = ast.parse(first["code"], "script")
        last = tree.body.pop() if tree.body and isinstance(tree.body[-1], ast.Expr) else None
        exec(compile(tree, "script", "exec"), space)
        value = eval(compile(ast.Expression(last.value), "script", "eval"), space) if last else space.get("result")
        # (a process that it has forked ends here, and has nothing to say)
        if os.getpid() != _ME:
            return
        _threads()
        _printed()
        try:
            _line({"done": value})
        except Exception:
            # (what Pounce cannot read, in words)
            value = _text(repr(value))
        _send({"done": value})
    except SystemExit as e:
        if os.getpid() != _ME:
            raise
        _threads()
        _printed()
        _send({"done": None} if not e.code else {"error": _text(e.code)})
    except BaseException as e:
        if os.getpid() != _ME:
            raise
        _threads()
        _printed()
        line = None
        for f in traceback.extract_tb(e.__traceback__):
            if f.filename == "script":
                line = f.lineno
        if isinstance(e, SyntaxError) and e.filename == "script":
            line = e.lineno
        _send({"error": _text("%s: %s" % (type(e).__name__, e)), "line": line})


try:
    _main()
finally:
    _last()
