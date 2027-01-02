# Stryk help

Write markdown on the left and see how it looks on the right, or type straight into the preview.
This guide is part of the program, so it is also there without the internet.

## The three views

| View | Keys |
| --- | --- |
| Editor only | Ctrl+Shift+1 |
| Editor and preview | Ctrl+Shift+2 |
| Preview only | Ctrl+Shift+3 |

The buttons near the right end of the toolbar do the same. Drag the line between the editor and the preview to give one
of them more room.

## Files

| To | Press |
| --- | --- |
| Start a new document | Ctrl+N |
| Open a file | Ctrl+O, or drop it on the window |
| Save, or save under another name | Ctrl+S, Ctrl+Shift+S |
| Print, also to a PDF file | Ctrl+P |
| Open a folder | Ctrl+Shift+O, or drop it on the window |
| Open the settings | Ctrl+, |

To open files with a double click, go to **File > Settings > Windows** and press the button there.

## The explorer

Open a folder to have its files beside the text. A click on a folder opens or closes it, and a double click on a file
opens it in a tab. While no file is open, there is a page with hints in place of the text.

| To | Press |
| --- | --- |
| Show or hide the explorer | Ctrl+Shift+B |
| Find a file by its name | Ctrl+Shift+P |
| Select a file, and open it | Up and Down, Enter |
| Open or close a folder | Right, Left |
| Give another name | F2; again for the ending of the name |
| Delete | Del, which moves it to the recycle bin |
| Go back to the text | Esc |

The search looks in all folders. Type a few letters of the name, or several words: `app test` finds the names with both.
With a slash, such as `src/app`, it looks at the folders too.

Right click on a file or folder for the rest: a new file or folder, copying the path, and showing it in Windows. Below
the last file, the same menu is about the whole folder. The button with the three dots has a menu to move the explorer
to the other side, or to close the folder. Drag the edge of the explorer to change its width.

**File > Close folder** closes the folder and the files in it. It asks first if one of them isn't saved. Files from
elsewhere and documents without a name stay open.

If you open a folder while something else is open, you can choose: **Open here** shows it beside your other files, and
closes the folder that was open before and its files. Files that are in the new folder too stay open. **New window**
leaves this window as it is. For folders that you open from Windows, **File > Settings > Files** says where they open.

**File > Recent folders** has the last ten folders, to go back to another one.

If another program deletes or renames a file that is open here, its text stays in the tab. Before Stryk closes that tab,
it asks if you want to save the file again. It also asks before it loads a new file with the same name instead.

What other programs do in the folder is shown by itself. `.git`, `node_modules` and hidden files are left out. Files
that aren't text, such as pictures, aren't opened.

**File > Settings > Explorer** can open files with a single click, show the hidden ones, and has the side and whether
the last folder opens when Stryk starts. The width of the panel for the search in all files is there too.

## Tabs

Each file has a tab above the text, with an icon for its type. A dot in front of it means that it isn't
saved.

| To | Press |
| --- | --- |
| Go to the next or previous tab | Ctrl+Tab, Ctrl+Shift+Tab |
| Close a tab | Ctrl+W, or click it with the middle mouse button |
| Change the order | Drag a tab with the mouse |
| Close the others, copy the path or show the folder | Right click on a tab |

Files that you open in Windows get a tab in the window that has their folder, or else in the one you used last. Folders
get a window of their own. **File > Settings > Files** can change both. **File > New window** opens another window.
If there are more tabs than fit, turn the mouse wheel over them, or click the arrow at the end for a list.

When Stryk starts, it opens the files from last time, each where you were in it. Text that you haven't saved comes back
too, also in new documents, so closing the last window doesn't ask about it. The files themselves only change when you
save. **File > Settings > Files** switches both off.

**File > Settings > Windows** can add **Open with Stryk** to the menu that Windows shows when you right click on a file
or folder, or take it away. In Windows 11 it is below **Show more options**. Shift and a right click shows that menu at
once.

The setup can also have Stryk open your markdown and text files, and your source code, with a double click. Files that
Windows runs or shows in a browser, such as `.bat`, `.py` and `.html`, stay as they are, also if you choose
Stryk in the settings of Windows. To edit one, use **Open with Stryk** in that menu. `.js` and `.xml` files do count as
source code: with that tick, they open in Stryk.

## The minimap

Without a preview beside it, the text has a small picture of itself at its right edge, in place of the scroll bar. The box
in it is what you see now. Drag the box to scroll, or click where you want to go. **View > Minimap** switches it off.
**File > Settings > Minimap** has its width, side, colour and background, and can hide the thin scroll bar beside it. The
wider it is, the bigger is what it shows.

## Suggested words

While you type, a list suggests words that start like that: those in the file, the nearest first, and in code also those
of the language. Words from your other tabs come last. **Enter** or **Tab** takes the chosen one, the arrows choose
another, and **Esc** closes the list for this word.

- In code, the list comes after two letters, but not in comments and quotes.
- In CSS, SCSS and Less, it has the properties, and after a colon their values and the names of colours. In HTML, it has
  the tags after `<`, and their attributes within a tag. Styles and scripts in a page have words of their own.
- In markdown and plain text, it comes after three letters.
- Code gets words from other tabs with code, those in the same language first. Markdown and plain text get them from
  other tabs with such text. Words of fewer than four letters are left out.
- **Ctrl+Space** shows the list anywhere, at once, with the words from all tabs.

**File > Settings > Editor** can switch it off, except for **Ctrl+Space**, or only leave out the words from other tabs.

## The light bulb

Select something, or click inside quotes or on a link, and a light bulb appears at a corner of it, where it covers no
other text if it can. A click on it, or **Ctrl+.**, shows how much is selected or how many places a word has, and what
can be done with it:

- **A word in code:** go to its definition or its first line, find or replace it as a whole word, or find it in all files
  of the open folder.
- **Quotes:** select or copy the text in them.
- **Several lines:** make them comments, sort them, or remove the duplicates. In markdown, also make a list or a quote.
- **Words in markdown:** bold, italic or a link.
- **A link:** open it, copy its address, or change it.

**File > Settings > Editor** can switch the bulb off. **Ctrl+.** works without it too.

## Plain text and source code

Files that aren't markdown, such as `.txt` files, open as plain text: without a preview, without colours, and exactly as
they are.

Source code gets colours, in about 50 languages, such as Python, JavaScript, HTML, C++ and SQL. The name of the file tells
which one it is, or its first line, such as `#!/bin/bash`. Files over 50 MB open without colours.

What helps with writing code, and only there:

- The bracket beside the caret and its partner get a box, or a red one if there is no partner. **Ctrl+M** goes to the
  partner.
- **Ctrl+/** makes comments of the selected lines, or of the line with the caret, and turns them back.
- **Enter** starts a deeper line after an opening bracket, with the indentation that the file has.
- Thin lines show how deep each block is indented. **View > Indent lines** switches them off.
- The arrows beside the line numbers collapse and expand blocks. **Ctrl+Shift+[** and **Ctrl+Shift+]** do it for the
  block with the caret. The group Blocks of the toolbar and **View > Folding** can also do it for all of them at once.
  Of a collapsed block, the first line stays, and the closing bracket if it has one. A click on the three dots after
  the line expands it.

A new document is plain text, until you save it with another ending, such as `.md`, or choose what it is.

The status bar says what the document is. Click there to choose something else from the list, and type a few letters to
find it. **View > Language** opens the same list.

## Text

| To get | Press |
| --- | --- |
| **Bold** | Ctrl+B |
| *Italic* | Ctrl+I |
| ~~Strikethrough~~ | Ctrl+Shift+X |
| `Inline code` | Ctrl+E |
| A link | Ctrl+K |
| A picture | Ctrl+Shift+I |

## Headings, lists and blocks

| To get | Press | Or type |
| --- | --- | --- |
| A heading | Ctrl+1 to Ctrl+6 | `#` to `######` and a space |
| Normal text | Heading list > Normal text | |
| A bulleted list | Ctrl+Shift+8 | `-` and a space |
| A numbered list | Ctrl+Shift+7 | `1.` and a space |
| A task list | Ctrl+Shift+T | `- [ ]` and a space |
| A quote | Ctrl+Shift+9 | `>` and a space |
| A code block | Ctrl+Shift+E | three backticks and Enter |

Notes, tips and warnings are in the toolbar's list of alerts. They look like this:

> [!TIP]
> Alt+I opens a menu with everything that can be put into the text.

## Typing in the preview

Click anywhere in the text of the preview and type, as in a word processor.

| Key | Does |
| --- | --- |
| Enter | A new paragraph or item; in an empty one, ends the list or quote |
| Shift+Enter | A line break in the same paragraph |
| Tab, Shift+Tab | Moves a list item in or out |
| Backspace at the start | Turns a heading, item or quote into normal text |
| Ctrl+click | Opens a link |
| Esc | Leaves the text, so that the arrow keys scroll |

### Tables

Press the table button and choose the size. In the preview, a bar above the table aligns columns, and its menu adds,
moves and deletes rows and columns.

| Key | Does |
| --- | --- |
| Tab, Shift+Tab | Next or previous cell; after the last one, adds a row |
| Enter | The cell below |
| Ctrl+Enter | Adds a row below |
| Alt+arrows | Moves the row or column |

### Code blocks

The bar above a code block changes its language and copies the code.

| Key | Does |
| --- | --- |
| Tab, Shift+Tab | Adds or removes an indent |
| Ctrl+Enter | A paragraph below the block |
| Backspace in an empty block | Removes the block |

## Find and replace

| To | Press |
| --- | --- |
| Find | Ctrl+F |
| Find and replace | Ctrl+H |
| Go to the next or previous match | F3, Shift+F3 |
| Match case, or whole words only | Alt+C, Alt+W |
| Replace all | Ctrl+Alt+Enter |
| Close the bar | Esc |

All matches, up to 10,000, are marked in the text, and the one you are at is orange. **File > Settings > Editor** has
other ways to mark them. Small marks in the scroll bar show where they are in the whole file. The minimap has them too,
for the part that it shows. Click a mark to go there.

## Search in all files

With a folder open, **Edit > Find in files** opens a panel below the text. Type there, and it lists the lines of all
files that have it, also of text that isn't saved yet. If a word is selected, it looks for that.

| To | Press |
| --- | --- |
| Search in all files | Ctrl+Shift+F, or click **Find in files** in the toolbar or **Search** in the status bar |
| Select a line, and go there | Up and Down, Enter |
| Go to the next or previous line, also from the text | F4, Shift+F4 |
| Match case, or whole words only | Alt+C, Alt+W |
| Close the panel | Esc while you are in it, or click **Search** again |

While the panel is open, the matches are also marked in the text, and F3 goes through those of this file. If the bar for
Find is open too, it is about what is in that one.

A click on a line goes there, and a click on a file hides or shows its lines. Drag the upper edge of the panel to change
its height. The button with the three dots has a menu to give it the full width, or only that of the text.

What a `.gitignore` file lists, such as folders with generated files, is left out too. **Leave out what .gitignore
lists** in the menu with the three dots changes that. What Git keeps in `.git` is never searched or replaced.

### Replace in all files

**Edit > Replace in files**, or the small arrow beside **Search** in the panel, shows a second row for the new text.
Each line then has a box to tick, and shows what goes and what comes. Take out the tick of a line that should stay as it
is, or that of a file for all of its lines. The button says how many matches will be replaced.

| To | Press |
| --- | --- |
| Replace in all files | Ctrl+Shift+H |
| Take out or set the tick of a line or a file | Space in the list |
| Go from one box to the next, and to the list | Tab |
| Replace what is ticked | Ctrl+Enter |
| Take it back | Ctrl+Z in the list, or **Undo** at the bottom |

- A file that is open in a tab changes there and isn't saved yet, so you can look at it first.
- All other files change right away, and keep their encoding.
- **Undo** at the bottom of the panel takes back the last replacement in all files.
- A file that was changed after the search, or that can't be written, stays as it is, and Stryk names it. The same is
  true for Undo.
- The new text goes in as you typed it. With **Aa** off, `City` and `city` both become `town`.

### What is left out

Files that the explorer doesn't show, files that aren't text, and those over 20 MB are left out. So are links to other
places, and files of OneDrive that aren't on this computer yet. It stops after about 10,000 matches, or
100,000 files and folders, and says so.

## The row with tools

The second row of the toolbar has the tools for the file you are in: formatting for markdown, sorting and tidying lines
for plain text, and comments and collapsing blocks for code.

The first row has the buttons to cut, copy and paste. In a narrow window, they are behind the three dots.

**Right-click a button** and choose **Hide** if you don't need it. **Choose buttons…** in the same menu shows all of them in
the groups of the toolbar: for the main toolbar, markdown, source code and plain text. A click on a button hides it or
brings it back, and a click on the name of a group does that for all of it. A group without buttons isn't in the toolbar.
What is hidden stays in the menus, and the shortcuts work as before.

The menu that a right click opens can also hide or show the second row, and change how the toolbar looks.
**View > Row with tools** does the first of these too, and **Appearance > Choose toolbar buttons…** opens the window
with all buttons.

The pin at the right end of the first row keeps the window in front of those of other programs, until you click it again
or close the window. **View > Always on top** does the same.

## In the editor

| To | Press |
| --- | --- |
| Undo, redo | Ctrl+Z, Ctrl+Y |
| Bring back the text as it was when you opened it | **Revert** in the toolbar, or in the **Edit** menu |
| Copy a line below itself | Ctrl+D |
| Move a line up or down | Alt+Up, Alt+Down |
| Go to a heading, a function or a line | Ctrl+G, or click the line in the status bar |
| Make comments of lines of code, or turn them back | Ctrl+/ |
| Go to the matching bracket in code | Ctrl+M |
| Select the text in the quotes around the caret | Ctrl+' or a right click. Again: with the quotes |
| Suggest words that start like the one at the caret | Ctrl+Space |
| See what can be done with the selected text, quotes or link | Ctrl+. or the light bulb |
| Collapse or expand a block of code | Ctrl+Shift+[ or Ctrl+Shift+] |
| UPPER CASE, lower case | Ctrl+Shift+U, Ctrl+U |
| Write the time and the date | F5 |
| Wrap long lines or not | Alt+Z |
| Make everything larger or smaller | Ctrl++, Ctrl+- |
| Go back to the normal size | Ctrl+0 |

**Revert** is one step: Ctrl+Z after it brings your changes back. It goes back to the text that the tab began with. After
the file was read again because another program changed it, that is the new text, and for text that wasn't saved when you
closed Stryk, it is that text.

**In a Git repository**, marks beside the lines show what changed since the last commit: yellow for other lines, green for
new ones and red where some were deleted. Click a mark to see what was there before. **Restore** brings it back, and the
arrows go to the next change. Alt+F5 and Shift+Alt+F5 do that from the text. The explorer shows changed and new files in
the same colours, and the status bar has the branch. This needs Git on the computer.

**Ctrl+Shift+G**, or a click on **Changes** in the status bar, lists the changed files. The last commit and the text now
are beside each other, also while you type. Drag the edge between the list and the texts to make the list wider or
narrower; a double click on it brings the first width back. Above the texts are the name of the file and how many
changes it has. The arrows there go from change to change, and **Open file**, a double click on a file or Enter opens it
there. The letter of a file says what happened: **M** changed, **N** new, **D** deleted and **R** renamed. A renamed
file has its old name above the texts too. Git knows about files that you rename in the explorer here, or with `git mv`.
If another program renames one, the old name is deleted and the new one is new.

**To commit**, tick the files, write what you changed and click **Commit**, or press Ctrl+Enter. Only the ticked files are
in the commit. A right click on a file has **Discard changes**, which brings back the last commit. The file as it was goes
to the Recycle Bin.

**A click on the branch** in the status bar lists all branches. Choose one to go there, or type a new name to make a branch
from where you are. If that would overwrite something that isn't committed, nothing happens, and Stryk lists the files
in the way. A click on one shows its changes. In the list of changed files they are first, and only they are ticked.
Commit or discard them, and then click **Switch again** in the strip above the list. The cross closes the strip.

**Put aside and switch** keeps all your changes for later, also new files, and goes to the other branch. Back on the
first branch, a strip above the list says so, and **Bring back** in it puts everything where it was. **Put aside** at
the top of the panel, or **View > Put aside**, shows all that was put aside, also with `git stash` on the command line.
There, **Delete** or the Del key forgets what you don't need anymore. If a file was changed in the same place since
then, nothing happens, and Stryk can bring the changes back on a new branch.

The first time in each repository, click **Show Git changes** in the status bar and say yes. Only do that for folders you
trust, as Git follows what is in them. **File > Settings > Files** switches it off.

**Go to** lists the headings of markdown, or the functions, classes and other named parts of code. Type a few letters and
press Enter, or choose one with the arrow keys or the mouse. A number goes to that line, and 12:5 also to the column. If
only the preview is shown, it scrolls to the heading.

**Double-click a word** to mark all its places in the file, also beside the text. F3 goes to the next one, if nothing was
searched for. **File > Settings > Editor** switches the marks off.

**Edit > Change text** also sorts lines, and removes duplicate lines, empty lines and spaces at the ends of lines. It
changes the selected lines, or all of them if nothing is selected.

The text can be scrolled until its last line is at the top. **File > Settings > Editor** switches that off.

Spaces in the selected text are shown as dots, and tabs as arrows. **View > Spaces and line ends** shows them everywhere.
A click on the line endings or the encoding in the status bar changes them.

## How it looks

**Appearance > Theme** has two themes for the bars, menus and windows: **Glossy** and **Matte**. Both can be light or
dark, or follow Windows. **Appearance > Group names** shows what the groups in the second row of the toolbar are called.

**File > Settings > Theme** has all of this too, and eight colours for what is chosen or turned on. Each theme keeps its
own colour.

**File > Settings** also has the fonts, how new lists are written, and which extras of markdown are used, such as
`==highlight==`. The settings are chosen in the window of a document; in this guide they are grey.

**Settings > Fonts > Other languages:** choose a language, such as Tamil, and then the font for it. The list only has
fonts with the letters of that language. The table shows what you have chosen: click a row to change its font, or its
× to take it out. English and other text keeps its own font. If two languages share
letters, such as Chinese and Japanese, the one you chose a font for first gets them.

**Settings > Fonts > Menus and buttons:** the font of everything around the text, such as menus, tabs and the
explorer. The list only has fonts that fit there. Messages from Windows keep the font of Windows.

## Menus

Alt+F, Alt+E, Alt+V, Alt+A and Alt+H open the menus. While one is open, the left and right arrow keys go to the others.
F1 opens this guide. **Help > Welcome tour** shows the pages again that Stryk has on its first
start. The button for it is also at the bottom of the settings.
