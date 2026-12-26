# New icons, and a search bar instead of the search window

Approved in the conversation on 2026-12-26, with a mockup.

## Why

The icons of Windows' own font look uneven next to each other, and some buttons needed icons that it doesn't have. The
window for Find and Replace is Windows' own: it ignores the theme, covers the text and can't show how many matches
there are.

## Icons

Tabler Icons (MIT), in the toolbar, the menus, the dialogs and the bars of the preview. Only the icons that are used
go into the program, as a small font inside the `.exe`. `src/icons.rs` names them; `vendor/tabler/subset.py` makes the
font from that list. A test checks that every named icon is in the font.

## Search bar

A bar below the toolbar, as wide as the window. The panes move down while it is open.

- **Find** (Ctrl+F): the text field with the number of the match and of all matches in it, previous, next, match case,
  whole word, and close at the right. **Replace** (Ctrl+H) adds the new text, Replace and Replace all:
  beside the rest if there is room, otherwise on a second line.
  The button in the toolbar is lit while its bar is open, and closes it.
- Selected text on one line is filled in.
- While typing, all matches are marked in the editor and the nearest one from the selection on is selected. Without a
  match the field says "No results" and the selection stays.
- Enter and Shift+Enter: next and previous. F3 and Shift+F3 work everywhere, also with the bar closed. In the second
  field Enter replaces. Ctrl+Alt+Enter replaces all, Alt+C and Alt+W switch the options, Tab changes the field, Esc
  closes the bar and goes back to the text.
- Shortcuts that change the document do nothing while the keyboard is in the bar; Cut, Copy, Paste, Delete and Select
  all in the Edit menu are for the field.
- Counting and marking stop at 10,000 matches and the field says "10,000+". Next, previous and Replace all have no
  limit. After a change to the text the matches are looked up again when typing pauses.
- With the caret in the preview, what is found is selected there as well, and Esc goes back to it.
- From Preview only, searching switches to the split view, as before. Switching to Preview only closes the bar.

## Other ways

- Windows' box in dark colours: still covers the text and has no count.
- A small box that floats in the corner: hides part of the text.

## Not included

Marking matches in the preview, regular expressions, and searching in a selection.
