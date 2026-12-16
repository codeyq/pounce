#!/usr/bin/env python3
"""Writes the keyboard chapter of the manual from crates/views/src/registry.rs.

  python3 tools/gen_manual.py          write docs/manual/keys.md and docs/manual/zh-CN/keys.md
  python3 tools/gen_manual.py --check  fail when one of them is out of date

Python standard library only.
"""
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
REGISTRY = os.path.join(ROOT, "crates/views/src/registry.rs")
DOORS = os.path.join(ROOT, "crates/commands/src/doors.rs")
OUT = {"en": os.path.join(ROOT, "docs/manual/keys.md"), "zh": os.path.join(ROOT, "docs/manual/zh-CN/keys.md")}

# the first command of every group, in the order of the registry
GROUPS = [
    ("selection.all", "Objects and selection", "对象与选择"),
    ("play.toggle", "Time and playback", "时间与播放"),
    ("selection.prev", "Going to places", "前往"),
    ("cut.split", "Editing", "剪辑"),
    ("place.insert", "Placing", "放置素材"),
    ("still.grab", "Colour", "调色"),
    ("audio.record", "Audio", "音频"),
    ("tab.close", "View, pages and panels", "显示、页面与面板"),
    ("project.new", "Project, media, render", "项目、媒体与渲染"),
]
# a sentence after a group, by its first command: what macOS does with one of its keys (Apple, "Mac keyboard shortcuts": Fn-F11 shows the desktop)
AFTER = {
    "place.insert": (
        "macOS uses `F11` for Show Desktop unless that is turned off in System Settings › Keyboard › Keyboard Shortcuts › Mission Control.",
        "macOS 把 `F11` 用于“显示桌面”，除非在系统设置 › 键盘 › 键盘快捷键 › 调度中心中关闭了它。",
    ),
}
# what a key does while it is held (ui-spec GT-5): command, text in English, text in Chinese
HELD = [
    ("cut.split", "A press splits the clip under the pointer", "按下即在指针处分割片段"),
    ("trim.ripple", "Every edge that is dragged ripples", "拖动任何边缘都作波纹修剪"),
    ("trim.slip", "Dragging a clip anywhere slips it", "拖动片段任何位置都作滑移"),
    ("trim.slide", "Dragging a clip anywhere slides it", "拖动片段任何位置都作滑动"),
    ("range.pick", "Dragging over the tracks chooses a range of time", "在轨道上拖动选择一段时间"),
    ("range.focus", "Sound: the upper half of a track chooses a range, the lower half moves clips", "声音：轨道上半部选择范围，下半部移动片段"),
    ("toggle.linked", "Links are ignored, also in the middle of a drag", "不带链接，拖动途中也有效"),
    ("toggle.skim", "Skims as long as it is held", "按住期间悬停扫视"),
    ("view.fit", "Dragging a rectangle zooms to it", "拖出方框，放大到方框"),
    ("play.toggle", "Dragging moves the view", "拖动以移动视图"),
    ("pick.color", "A press in the viewer picks a colour for the subject", "在查看器中按下，为主体取色"),
    ("viewer.compare", "Compare with the reference while it is held", "按住时与参考比较"),
    ("viewer.bypass", "The picture without grades and effects while it is held", "按住时看不含调色与特效的画面"),
    ("viewer.key", "The key of the subject while it is held", "按住时看主体的键"),
    ("app.shortcuts", "Names and shortcuts of everything on screen", "显示屏幕上所有名称与快捷键"),
]
NAMED = {"left": "←", "right": "→", "up": "↑", "down": "↓", "backspace": "⌫", "escape": "⎋", "enter": "↩", "tab": "⇥", "home": "↖", "end": "↘",
         "minus": "-", "space": "Space"}
MODS = [("ctrl", "⌃"), ("alt", "⌥"), ("shift", "⇧"), ("cmd", "⌘")]


def shown(key):
    parts = key.split("+")
    name, mods = parts[-1], parts[:-1]
    unknown = [m for m in mods if m not in dict(MODS)]
    if unknown:
        raise SystemExit(f"{key}: unknown modifier {unknown[0]}")
    return "".join(s for m, s in MODS if m in mods) + NAMED.get(name, name.upper())


def unescape(s):
    return s.replace('\\"', '"').replace("\\\\", "\\")


def keys_of(text):
    """The keys of .key("a, b"); a comma is a key itself: ",, f9"."""
    if text is None:
        return []
    out = []
    for p in re.split(r",\s+", text):
        if p.endswith(",") and len(p) > 1 and p[-2] != "+":
            p = p[:-1]
        out.append(p)
    return out


def commands():
    text = open(REGISTRY, encoding="utf-8").read()
    s = r'"((?:[^"\\]|\\.)*)"'
    rows = []
    for line in text.splitlines():
        m = re.match(rf"\s*cmd\({s}, {s}, {s}\)", line)
        if not m:
            continue
        k = re.search(rf"\.key\({s}\)", line)
        rows.append((m[1], unescape(m[2]), unescape(m[3]), [shown(x) for x in keys_of(unescape(k[1]) if k else None)]))
    if len(rows) != text.count(" cmd("):
        raise SystemExit(f"{REGISTRY}: read {len(rows)} of {text.count(' cmd(')} commands")
    # what this version holds back is offered nowhere (doors::HELD, views extensions.rs)
    held = re.search(r"pub const HELD: &\[Door\] = &\[([^\]]*)\]", open(DOORS, encoding="utf-8").read())
    if held and "Panels" in held[1]:
        rows = [r for r in rows if r[0] not in ("panel.extensions", "extensions.install")]
    if held and "Providers" in held[1]:
        rows = [r for r in rows if r[0] != "media.generate"]
    return rows


def code(k):
    return f"`` {k} ``" if "`" in k else f"`{k}`"


def cell(s):
    return s.replace("|", "\\|")


def page(lang, rows):
    zh = lang == "zh"
    by = {r[0]: r for r in rows}
    name = lambda r: r[2] if zh else r[1]
    starts = [g[0] for g in GROUPS]
    missing = [i for i in starts + [h[0] for h in HELD] if i not in by]
    if missing:
        raise SystemExit("not in the registry: " + ", ".join(missing))
    o = []
    w = o.append
    if zh:
        w("# 快捷键")
        w("")
        w("[English](../keys.md) · [目录](index.md)")
        w("")
        w("本页由 `tools/gen_manual.py` 从命令表生成，列出全部命令和默认的键。没有默认键的命令在菜单和命令面板（`⌘K`）里；每条命令都可以自己设键。")
        w("")
        w("- `⌘K` 打开命令面板，输入中文或英文名称即可找到并执行任何命令。")
        w("- 按住 `⌘/` 显示屏幕上每样东西的名称和快捷键。")
        w("- 键位可以在“设置”的“快捷键”中更改、搜索、存成文件；另有 Premiere Pro、Final Cut Pro、DaVinci Resolve 风格的键位。")
        w("- `1` 到 `9`（数字）切换所选多机位片段的机位，否则为照片和素材池里的媒体设星级与标签。其他键在照片页的作用见[照片](photos.md#按键)。")
        w("- 符号：`⌘` Command，`⌥` Option，`⌃` Control，`⇧` Shift，`⌫` 退格，`↩` 回车，`⎋` Esc，`⇥` Tab，`↖` Home，`↘` End。")
        w("")
        w("## 按住时另有作用的键")
        w("")
        w("轻按是表中的命令，按住则是下面的作用，松开即止。")
        w("")
        w("| 键 | 命令 | 按住时 |")
        w("|---|---|---|")
    else:
        w("# Keyboard")
        w("")
        w("[中文](zh-CN/keys.md) · [Contents](index.md)")
        w("")
        w("This page is generated from the table of commands by `tools/gen_manual.py`. It lists all commands and their default keys. Commands without a default key are in the menus and in the command palette (`⌘K`); every command can be given a key.")
        w("")
        w("- `⌘K` opens the command palette: type a name in English or Chinese to find and run any command.")
        w("- Hold `⌘/` for the names and shortcuts of everything on screen.")
        w("- Keys are changed, searched and saved to a file in Settings, section Shortcuts. There are also sets of keys like those of Premiere Pro, Final Cut Pro and DaVinci Resolve.")
        w("- `1` to `9` (Number) cut to an angle of the chosen multicam clip, else they give stars and labels to photos and to items of the Pool. What other keys do on the Photo page is in [Photos](photos.md#keys).")
        w("- Signs: `⌘` Command, `⌥` Option, `⌃` Control, `⇧` Shift, `⌫` Backspace, `↩` Return, `⎋` Esc, `⇥` Tab, `↖` Home, `↘` End.")
        w("")
        w("## Keys that do something else while they are held")
        w("")
        w("A tap is the command of the table; held, the key does what stands here until it is let go.")
        w("")
        w("| Key | Command | While held |")
        w("|---|---|---|")
    for i, en, cn in HELD:
        r = by[i]
        w(f"| {' '.join(code(k) for k in r[3])} | {cell(name(r))} | {cn if zh else en} |")
    # (held alone: they are no key of a command)
    w(f"| `⌥⌘` | {cell(name(by['assistant.point']))} | {'框出并写明指针下的内容，点一下即可询问' if zh else 'What is under the pointer is framed and named; a click asks about it'} |")
    n = 0
    for gi, (first, en, cn) in enumerate(GROUPS):
        a = next(i for i, r in enumerate(rows) if r[0] == first)
        b = next(i for i, r in enumerate(rows) if r[0] == GROUPS[gi + 1][0]) if gi + 1 < len(GROUPS) else len(rows)
        part = rows[a:b]
        n += len(part)
        w("")
        w(f"## {cn if zh else en}")
        w("")
        w("| 键 | 命令 | 标识 |" if zh else "| Keys | Command | Id |")
        w("|---|---|---|")
        for r in part:
            if r[3]:
                w(f"| {' '.join(code(k) for k in r[3])} | {cell(name(r))} | `{r[0]}` |")
        none = [name(r) for r in part if not r[3]]
        if none:
            w("")
            w(("没有默认键：" + "、".join(none) + "。") if zh else ("Without a default key: " + ", ".join(none) + "."))
        if first in AFTER:
            w("")
            w(AFTER[first][1] if zh else AFTER[first][0])
    if n != len(rows):
        raise SystemExit(f"the groups hold {n} of {len(rows)} commands: a command stands before the first group, or the order has changed")
    o.append("")
    return "\n".join(o)


def main():
    rows = commands()
    check = "--check" in sys.argv[1:]
    bad = []
    for lang, path in OUT.items():
        text = page(lang, rows)
        old = open(path, encoding="utf-8").read() if os.path.exists(path) else None
        if old == text:
            continue
        if check:
            bad.append(os.path.relpath(path, ROOT))
        else:
            with open(path, "w", encoding="utf-8") as f:
                f.write(text)
            print("written:", os.path.relpath(path, ROOT))
    if bad:
        raise SystemExit("out of date: " + ", ".join(bad) + " (run python3 tools/gen_manual.py)")
    print(f"in sync: {len(rows)} commands, {sum(len(r[3]) for r in rows)} keys")


if __name__ == "__main__":
    main()
