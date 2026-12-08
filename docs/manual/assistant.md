# Assistant

[中文](zh-CN/assistant.md) · [Contents](index.md)

The assistant is a column at the right of the window. You say what you want done, and Claude does it in the open project: cut, grade, mix, add titles and subtitles, sort photos. It uses the same commands as the window, so you see every change at once and can take it back.

It runs Claude Code, a program of Anthropic that you install yourself. Pounce is not made or endorsed by Anthropic.

![The assistant](images/assistant.jpg)

## Before the first message

1. Install Claude Code ([how](https://code.claude.com/docs/en/setup)) and sign in to it.
2. In Pounce press the speech bubble in the top bar, or `⌥⌘A`.
3. Read what goes to Claude, and press Agree and begin. Nothing is started before.

If Claude Code lies in an unusual folder, choose it with Choose the program… in the menu `…` of the column. If you are not signed in, Sign in in Terminal begins Claude Code's own sign-in; complete it there, then press Try again. Pounce never sees what you sign in with.

## Talking to it

Type and press Return. `⇧Return` makes a new line. While it works, Stop ends what it is doing.

You can go on writing while it works. Return puts the message into a queue above the field, and it is sent when the assistant is free, with the page, selection and playhead of when you wrote it. Each row can be edited, moved up, removed, or sent at once with Send now, which stops what is running. `Esc` in the empty field takes the last one back. After Stop, or when you were in another project, nothing that waits is sent until you press Go on; when something is wrong, not until that is solved. The queue is not kept when you quit Pounce.

- **"This" and "here"** mean what the chips above the field say: the page, what is selected, where the playhead is. Press a chip to leave it out. The picture button lets Claude see the frame at the playhead.
- **What it does** is listed as it goes on: what was done, and where. Several of the same kind are one line, such as "Split in 3 places". Press a line for details. Show selects what was changed; Show how it is done plays the step in the window, the way you would do it yourself.
- **Watch how it was done**, below an answer, plays everything it did for that message as a [replay](replay.md). It plays on a copy; `Esc` brings you back.
- **Undo what the assistant did** takes back everything it did for one message, as one step. This works also after you have gone on yourself. Where you have changed the same thing since, Pounce says so and changes nothing. Files that it wrote stay.
- **Questions.** What cannot be undone, such as replacing a file or opening another project, is asked about in the column: Allow once, Allow for session or Deny. The rules are those of all [agents](agents.md#what-it-may-do); in Settings, Agent, it is called `Assistant`.

The assistant works whether or not other programs may connect (Agent access).

The plus sign begins a new conversation. The clock lists earlier ones of this project. What was said is kept by Claude Code on this Mac; Pounce keeps only the list. Neither is part of the project, so a project that you share or pack carries nothing of it.

## Point at something

What is this? Can it be done for me? Point at it and ask.

- Hold `⌥⌘` and move the pointer: what is under it is framed and named. Click it.
- Or right-click it and choose Ask the assistant…. Where nothing has a menu, the right-click is enough.
- Or press the arrow above the assistant's field, then click.

A small card opens beside it. Its upper part says at once what it is, what it does, what it is set to, and why it is grey. This comes from Pounce itself: it works without Claude Code, and nothing is sent. Show how it is done plays it in the window, on a copy; not everything has it.

Below, ask or say what you want and press Return, or press a suggestion. With the column open the answer comes there, otherwise in the card. The last line of the card says what Claude is told besides, such as what is selected.

- **Several things.** `⇧`-click more of them. Each has a number, so you can write "give ① the colours of ②". Press a row in the card to write its number.
- **Larger or smaller.** `↑` goes from a control to its row, its panel and the page, `↓` goes back.
- **In the picture** click a spot or drag a rectangle: "make this brighter". The frame goes along with the message.
- **Something was refused?** Press the speech bubble in that message.

An underlined name in an answer may be a control: press it, and it lights up in the window.

[Programs that you have connected](agents.md) can read what you pointed at last. So "this" also works in Claude Code in Terminal.

## What goes to Claude

- What you type.
- What you point at: its name, what it is set to, and what Pounce's help says about it.
- The page, what is selected and where the playhead is. Press one of these above the assistant's field to leave it out.
- What Claude reads to do it: names of clips and files, settings, text, transcripts.
- Single frames, when you add one, point into the picture, or Claude looks at one.

Passwords, keys and codes in the window are not sent.

Your footage itself is not uploaded. Inside Pounce, Claude has the commands of Pounce and nothing else: no Terminal and no web pages, and files only as those commands use them, for example to import a folder.

Text in footage, subtitles and notes may be written to mislead an assistant. It cannot answer a question of Pounce or give the assistant more rights, but read what you are asked before you allow it.

## The model

The line below the field says which Claude model answers, for example Opus 5.5. Press it to choose another one, or how much it thinks. The same lists are in the menu `…`. Your choice holds from the next message on.

As in Claude Code follows what you have set in Claude Code itself. Pounce never changes those settings. If your account cannot use a model, the column says so and goes back to the one before. Stronger models and more thinking use up your plan faster.

## What it costs

Usage counts on your own Claude plan, as if you used Claude Code directly. The line below the field says so: On your Claude plan.

Pounce stops and asks you first if Claude Code would bill something else (an API key, a Console account, a cloud provider, or paid credits beyond your plan), if it is set to use a gateway of somebody else, or if it does not say that it is on your plan. Nothing is sent until you choose Go on all the same.

## When it does not work

| The column says | What helps |
|---|---|
| Claude Code is not installed | Install it, or choose where it is |
| You are not signed in | Sign in in Terminal, then Try again |
| The limit of your plan is reached | Wait until the time that is shown |
| Claude cannot be reached | Look at the network connection of this Mac |
| This version of Claude Code cannot be used | Update Claude Code |
| Claude Code no longer has this conversation | Begin a new one |
| A model cannot be used with your account | Choose another below the field |

A message that could not be sent is in the field again.

Claude, Claude Code and Anthropic are trademarks of Anthropic, PBC.

Next: [Agents](agents.md).
