# Minimap

Status: asked for on 2026-12-28, on the branch of [source code with colours](2026-12-28-source-code-design.md).

## Why

A scroll bar says how far down one is, but not what is there. A small picture of the text does, so one can go straight to
a place that looks right.

## What it does

- The text gets a small picture of itself at its right edge, with its colours. A box shows which part is on the screen.
- Dragging the box scrolls. A click beside the box goes to that place. The wheel works there too.
- It takes the place of the usual scroll bar. A thin bar beside it still shows how far down one is, and can be dragged.
- In long files the picture moves along, so that both reach the end together.
- It is there for code, for plain text, and for markdown without its preview. Beside a preview, and in a narrow window,
  the usual scroll bar stays. View > Minimap switches it off.

- The settings have a page for it: its width, with bigger letters in a wider one, its side, and its colour, which is
  that of the text or a single one. The thin bar is always at the edge of the window. Its background is a bit different
  from that of the editor, so that it stays a part of its own, or darker, or the same. The thin bar can be hidden.

Not in this step: marks for what was found, and lines for headings.

## Approaches

1. **Drawing it ourselves, a few pixels for each letter** (chosen). The text already has its colours, and only the lines
   that fit are read, so a long file costs no more than a short one.
2. A second, tiny Scintilla window with the same text. Less code, but it draws hundreds of lines of real text for every
   step, and it folds and wraps lines on its own.

## How

Dragging counts from where the mouse went down, so taking something never moves the text. While typing, the
picture follows at most every 0.15 seconds, so it takes no time from a key. After a jump over a lot of text its colours
wait for the editor, which finds them bit by bit.

Drawing it more roughly was measured and not worth it: all of its letters take 0.2 ms of the 0.5 ms for a whole picture.

One line in the picture is one line on the screen, so folded and wrapped lines are right by themselves. A wrapped line is
divided evenly, without looking for the real places.

- `core/src/minimap.rs`: which lines are in the picture, where the box is, where clicks lead, and how dark letters are.
- `src/app/minimap.rs`: the window.
