# File explorer

Status: approved on 2026-12-29. The layout, the two sides and how files open were chosen on mockups on 2026-12-29.

## Why

Someone who works on a project, or on a folder of notes, opens its files one by one in dialogs today. With the folder
beside the text, they are a double click away. Tabs already keep several files open.

Goals: see a folder, open its files, and do the small things with files without leaving Stryk. A big project is as quick
as a small one, and a start without a folder takes as long as today.

It must not turn into an IDE: no projects with settings of their own, no building, nothing that runs a file.

Not in this step: searching inside all files, marks for Git, several folders at once, moving files by dragging.

## What it does

### The panel

- It is beside the text, from the toolbar's lower edge to the status bar. The row of tabs is only above the text. While
  the panel is there, a single file has a tab, too.
- The user chooses the left or the right side. Left is the default.
- Dragging its inner edge changes the width. The text always keeps at least 320 px; in a narrower window the panel gets
  narrower first, and is then left out until there is room again.
- At its top are the name of the folder and three buttons: find a file, new file, more. More has: move to the other side,
  close all folders, open another folder, close the folder, settings.
- **View > Explorer**, Ctrl+Shift+B and a button at the right end of the toolbar show and hide it. Ctrl+B stays Bold.
- Without a folder it says that one can be dropped there, and has a button to open one.
- It follows the theme, the font of the menus, the toolbar style and its colour. The program's guide has no panel.

### Opening a folder

- Drop it anywhere on the window, or **File > Open folder** (Ctrl+Shift+O). Of several dropped folders, the first counts.
  Files dropped with it open in tabs.
- Another folder takes the place of the one before. Open tabs stay.
- When Stryk starts without a file, it opens the last folder again, with the same folders open in it. A setting turns
  that off. A double click on a file in Windows doesn't bring the folder along, or forget it. A panel that was hidden
  stays hidden, and a folder that was closed doesn't come back.

### The tree

- Folders first, then files, each by name as Windows sorts them (`file2` before `file10`).
- A click on a folder opens or closes it. A click on a file selects it, and a **double click** opens it in a tab, or
  goes to its tab.
- With the setting **Open files with: single click**, one click opens a file, too.
- The file in the tab in use has the glass of what is chosen. The selected row has a faint fill in the
  same colour. Going to another tab marks its file, and opens the folders above it.
- A file that isn't saved has a dot, as its tab does.
- `.git`, `node_modules`, and what Windows calls hidden or system files are left out. A setting shows them.
- A file that isn't text, such as a picture or a program, isn't opened. The status bar says so. Nothing is ever run.

### Finding a file

The button, **File > Find a file** and Ctrl+Shift+P open a search box above the tree. The list shows files from all
folders whose name has the typed letters, with their folder in grey. It looks into the same folders as the tree shows.

- Of several words, all have to be in the name. A word with a slash, such as `app/index`, looks at the folder too.
- Names that are or begin with the letters come first, then those with a word that does, then the rest.
- Up, Down and the Page keys select while one types. Enter or a double click opens the file, and the tree comes back
  with that file selected. Esc goes back without opening one. What was typed is still there the next time.
- The menu of a file only has what leaves it as it is: open, copy path, show in folder.
- Files that other programs make or delete meanwhile come and go in the list, too.

### Changing files

- A right click offers: open, new file, new folder, rename, delete, copy path, show in folder. On the name at the top,
  or below the last row, it is about the whole folder. The button for a new file uses the folder that is selected.
- Names are typed in the tree itself. Enter accepts, Esc or a click elsewhere cancels. A name that is taken or that Windows
  doesn't allow is refused with a line below it, and the typed name stays. A new file opens at once.
- For another name, the name is selected without its ending. F2 again selects the ending, then the name again, and so
  on.
- An open file that gets another name keeps its tab, its undo steps and unsaved text. So do files in a renamed folder.
- Delete moves to the recycle bin without a question, and closes the tabs of what is gone. It asks first if one of them
  isn't saved. Where there is no recycle bin, such as on a network drive, Windows asks whether to delete for good.
- What Windows refuses, such as a file in use, is told with its reason, and nothing changes.

### Keys in the tree

Up and Down, Home, End and Page keys select. Right opens a folder or goes into it, Left closes it or goes to the one above.
Enter opens, F2 renames, Delete deletes, a letter goes to the next name with it, Esc goes back to the text.

### Changes from outside

Files that other programs make, rename or delete appear by themselves within a second. The rows in sight stay where they
are, and so does a name that is being typed. If the selected file is gone, no other is selected, so that Delete can't
hit the wrong one.

Windows doesn't always tell, such as on some network drives, so open folders are also read again when the window comes
to the front. Drives that can be taken out are only read then, as Windows couldn't let go of a drive that is watched. If
the folder itself is gone, the panel says so and offers to open another, and shows it again if it comes back. A tab
whose file is gone stays, as today.

While a folder is open, Windows doesn't let other programs rename the folders above it. The folder itself and all in it
can be renamed.

### When no file is open

While the explorer is shown, closing the last tab leaves no empty document behind, and neither does starting without
a file. In place of the text there is a page with what one can do next: find a file, make a new one, open a file or a
folder, and some shortcuts that are good to know. Those that do something can be clicked. The logo is in the bottom
right corner. Small windows show less of it. There is no tab, the title has the name of the folder, and commands for a
text are disabled. The keyboard goes to the files. Without the explorer, there is an empty document as before.

### Settings

A page **Explorer**: side, open files with a double or a single click, show hidden files and skipped folders, open the last
folder when Stryk starts.

## Approaches

For the layout, the mockups had:

1. **A tree** (chosen). The whole project can be seen, and the tabs show what is open.
2. A list of open files above the tree, instead of tabs. It takes room from the tree, and tabs already exist.
3. One folder at a time. Calm, but moving between distant folders takes many clicks.

For how a file opens: a tab that only previews, and that the next file replaces, was tried in a mockup. A double click
does without it, and is easier to understand.

For the control:

1. **A list with rows that we draw** (chosen), as in the search list of languages. Only the rows in view are painted, the
   glass and the thin scroll bar exist, and Windows' list tells screen readers the names, for which it asks
   us. It must not be given them: it announces each to all programs, which took 400 ms for 10,000 files. A closed or
   open folder has to be put into the name for them.
2. The tree control of Windows. It has keys and typing of names, but its own look shows through in many places, and it
   gets slow with tens of thousands of rows.

## How

- `core/src/explorer.rs`: the tree without any windows. Which folders have been read and are open, the rows that follow from
  that, sorting, what is left out, valid names, what a renamed folder means for paths, matching for the search. All of
  it has unit tests.
- `src/folder.rs`: reads a folder, looks through all of them for the search, and listens for changes
  (`ReadDirectoryChangesW`), on threads of its own. Results come back as messages, so a slow drive never holds up typing.
  Each result carries a number, so one for a folder that was closed meanwhile is dropped.
- `src/file_work.rs`: new, rename and delete, with `IFileOperation` for the recycle bin.
- `src/app/explorer.rs`: the panel, with its keys, mouse, menus and typing of names.
- `core/src/file_search.rs`: which names fit the letters, and in which order.
- `src/app/explorer/finder.rs`: the search box. All files are looked through when it opens, and forgotten when it
  closes.
- `src/app/explorer/reading.rs`: when folders are read, and what follows. A folder is never read twice at the same time,
  as the older answer could come last.
- `src/app.rs`: `arrange` gives the text, the preview and the tabs what the panel leaves. The bar for Find and Replace stays
  as wide as the window.
- A folder is read when it is opened, not before. Links to folders are shown and can be opened, but the search doesn't
  follow them, as they can lead in circles. The search stops at 100,000 files and says so.

What it has to reach, in the release build: a folder with 10,000 files is there within 200 ms. Scrolling in it stays
smooth. Finding a name among 50,000 files takes less than 50 ms per typed letter, once they have been looked through. A
start without a folder takes as long as in version 0.14.0.

## Order of work

1. The rules in `core`, then the panel with a folder, the tree and opening files.
2. Both sides, the width, the settings and the last folder.
3. New, rename and delete.
4. Changes from outside.
5. Finding a file.
6. The help, the README and a picture.

After each step the program works, so it can be tried in between.
