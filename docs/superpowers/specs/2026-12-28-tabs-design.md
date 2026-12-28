# Tabs

Status: approved on 2026-12-28.

## Why

One window holds one file today, so working on several means several windows. The file explorer comes next, where one
clicks through the files of a folder. That only makes sense when they stay open.

Goals: several files in one window, switching without a wait, and no unsaved text lost. A window with one file stays as
it is now, also in how fast it starts.

Not in this step: two files side by side, dragging a tab into another window, keeping unsaved text until the next start.

## What it does

### The row of tabs

- It is above the text and the preview, below the toolbar and the bar for Find and Replace. It is there from the second
  file on, and gone again with the second last. The program's guide keeps its own window without tabs.
- A tab has the name of its file, a dot if it isn't saved, and a button to close it. Two files of the same name also get
  the name of their folder. The full path shows when the mouse rests on it.
- Tabs get narrower when there are many. When they are at their narrowest, the wheel scrolls the row, and a button at its
  end lists all files. The tab in use can always be seen.
- Dragging a tab changes the order. The row has a button for a new document.
- A right click offers: close, close the others, close all, copy the path, show in its folder.
- It follows the theme, the font of the menus, and the style of the toolbar.

### Opening

- Whatever opens a file opens it in a new tab, beside the one in use: File > Open, recent files, dropping files, links in
  the preview, and double clicks in Windows. Several files can be picked or dropped at once.
- A file that is open already comes to the front instead. It counts as the same file however its path is written.
- An empty document that was never typed in or saved gives way to the file.
- New (Ctrl+N) starts a document in a new tab.

### Double clicks in Windows

- The file goes to the Stryk window that was used last, which comes to the front. Without one, a window opens, as now.
- Several files picked in Windows and opened together end up in one window, also when none was open before.
- While that window waits for an answer in a dialog, the file waits too, and opens after it.
- If the window doesn't answer within two seconds, or runs as administrator, the file gets a window of its own.
- File > New window opens an empty one. So does starting Stryk without a file, as now.

### What a tab keeps

Its text with undo and redo, the selection, how far it is scrolled in the editor and the preview, what is folded, its
language or kind, encoding, line ends, and its view (editor, both, or preview). A new tab gets the view used last.
Zoom, fonts, wrapping and the search are for the whole window. With the search bar open, the matches are those of the
tab in use.

### Closing

- The button on the tab, the middle mouse button, Ctrl+W or Ctrl+F4. If the file isn't saved, it asks as now.
- Next comes the tab to the right, or else the one to the left. After the last one there is an empty document.
- Closing the window, or Windows shutting down, with several unsaved files asks once and lists them: Save all, Don't
  save, Cancel. For a document without a name the file dialog follows. Cancelling that, or a file that can't be saved,
  keeps the window open.

### Keys

| To | Press |
| --- | --- |
| Go to the next or the previous tab | Ctrl+Tab, Ctrl+Shift+Tab, also Ctrl+Page Down and Ctrl+Page Up |
| Close | Ctrl+W, Ctrl+F4 |
| New | Ctrl+N |

They work in the preview, too. Ctrl+1 to Ctrl+6 stay headings, and Ctrl+Shift+T stays the task list.

### The next start

- Settings > Files gets "Open the files from last time", which is off at first.
- It keeps the names and the order of the saved files, and which was in front. Of several windows, the one closed last
  counts. A file that is given when starting comes on top of them.
- Only the file in front is read. The others are read when one goes to them, so many tabs don't slow the start down.
  Files that are gone by then are left out without a question. While their drive isn't there, their tabs stay.

### Files changed by other programs

The file in the tab in use is checked when the window comes to the front, as now. Any other is checked when one goes to
its tab.

### After a crash

The unsaved text of every tab is written next to the settings, each into a file of its own, starting with the one in use.

## Approaches

1. **One editor and one preview, which are given another document** (chosen). Scintilla keeps each text with its undo
   steps and colours, so going back reads nothing again. What belongs to the window rather than the text has to be
   kept by us: folding, scrolling, the selection.
2. An editor and a preview for each tab. Less to keep, but every tab costs windows and drawing surfaces, and each change
   of a setting has to reach all of them.
3. Reading the file again each time. The least code, but it loses undo, and large files would be slow.

For where the tabs go, the title bar was the other choice. It saves the height of a row, but the row stands beside the
coming file explorer, and the window's own title bar keeps working as Windows makes it.

## How

- `core/src/tabs.rs`: how wide tabs are, how far the row is scrolled, which place a dragged one gets, which one is next
  after closing, and names with folders. No windows, so all of it has unit tests.
- `src/app/tab_bar.rs`: paints the row with `Canvas`, and tells what is under the mouse.
- `src/app/tabs.rs`: the tabs. `App` keeps the state of the document in use where it is today. Going to another tab puts
  that state away into a `Tab`, together with the pointer to Scintilla's document, and takes out the other one.
- `src/instance.rs`: hands files over to an open window. It runs first in `run`, before anything is loaded, so that a
  double click is quick. A named lock lets programs that start together wait for the first window. Windows with other
  settings folders (`STRYK_CONFIG`) don't know each other, which the tests need.
- The parser gets a number with each text and gives it back, so a late result never lands in another tab. A `Tab` keeps
  its parsed document, so the preview is there at once. The parser compares the next version with that one.
- Scintilla forgets folds when it gets another document. The folded lines are kept and folded again before it is painted.

What it has to reach, in the release build: going to another tab takes less than 50 ms, also with a file of 10 MB. A
start with one file takes as long as in version 0.6.0. A double click with an open window shows the file within 150 ms.
If wrapping a large file again takes longer than that, its first screen comes first and the rest follows.

## Order of work

1. The rules in `core`, then several documents with keys and menus, without the row.
2. The row.
3. Closing with several unsaved files, the crash files, and changes by other programs.
4. Handing files over from Windows, and New window.
5. Open the files from last time.
6. The help, the README and its pictures.

After each step the program works, so it can be tried in between.
