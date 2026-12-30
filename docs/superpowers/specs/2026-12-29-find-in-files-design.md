# Search in all files

Status: asked for on 2026-12-29. Three places for it were drawn, and the panel below the text was chosen.

## Why

In a folder with a project, one often knows a word but not the file. Opening files one by one to find it is slow.

## What it does

- Ctrl+Shift+F opens a panel below the text, with the selected word in its box. While one types, it lists the files that
  have it, and below each its lines with the matches marked.
- The panel has the full width of the window, below the explorer too. A setting keeps it as wide as the text.
- A button at the left of the status bar opens the panel and closes it, while a folder is open. Other pages of the panel
  would get their buttons beside it. In a narrow window it only has its icon.
- A click or Enter goes to the match. F4 and Shift+F4 go on to the next or previous one, in whichever file it is.
- It has its own options for large and small letters and for whole words.
- While the panel is open, the matches are also marked in the text, the minimap and the scroll bar, as with Find. If the
  bar for Find is open too, that one decides.
- A file is a band with its name, folder and count. A dotted line leads from it along its lines, which are further in,
  and there is a space below them. Closed files have none, so they are a short list. All line numbers have the same room.
- The text of an open file counts, not what was saved of it. After a pause in typing, its lines in the list follow.

Not in this step: replacing in all files. That needs a look at what will change, and a way back.

## Approaches

1. **A panel below the text** (chosen). Lines are wide, and there is room for them. The panel can get other pages later,
   and so it is a part of its own that knows little about the search.
2. In the explorer. It takes no room from the text, but the lines would be cut after a few words.
3. In a tab. It has the most room, but one doesn't see the text and the list together.

## How

One thread goes through the folder in the order of the explorer, and gives 256 files at a time to up to eight others.
What they find is sent to the window in that order, at most every 80 ms, so the list only grows at its end. A new
letter ends the search before it. The old lines stay until there are new ones, or for 0.4 seconds, so nothing flickers.

It leaves out what the explorer hides, files with a zero in their first 8 KB, those over 20 MB, links to other
places, and those that would have to be downloaded first. It ends after 10,000 matches and says so.

It also leaves out what the `.gitignore` files list, those of the folder and those above it up to the one with `.git`.
The menu of the panel can switch that off. If nothing was found, the panel says that something was left out. Rules that
git has elsewhere, in `.git/info/exclude` or for the whole computer, aren't read, nor whether git has a file anyway.

In a folder with 6000 files and 108 MB, the whole list was there about 0.1 seconds after the pause in typing.
