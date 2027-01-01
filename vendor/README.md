# Vendored code

`scintilla/` is Scintilla 5.7.0, with five changes, from https://www.scintilla.org/scintilla570.zip
(SHA-256 `3c295e5d84694b35e5cb7094b78fad617fcc0287390935e381ec2b66d09bb32e`).
Only `src`, `include`, `win32`, the licence and the version file are kept.

The first change: in `win32/ScintillaWin.cxx`, `D2D1_RENDER_TARGET_TYPE_DEFAULT` is replaced by
`D2D1_RENDER_TARGET_TYPE_SOFTWARE` (three places). Loading the graphics driver took about
200 ms at start-up and 50 MB of memory, and did not make drawing text faster.

The second: `Scintilla_SetLayoutHook` in `win32/SurfaceD2D.cxx`, which `LayoutCreate` calls for every piece
of text that is measured or drawn. `src/script_fonts.rs` uses it for the fonts of other languages.

The third: `Scintilla_SetFoldEndHook` and `EndOfFold` in `src/EditView.cxx`. A folded block has a small mark with
three dots, and after it the brackets that close the block, which `src/code_colours.rs` gives through the hook.
`dots_at` in `src/app/source.rs` finds clicks on the mark, so it has the same sizes.

The fourth, in `src/EditView.cxx`: the lines at the indentation (`DrawIndentGuide`) are not dotted, and are also in the
first column and beside the rest of a wrapped line. `WhiteSpace::VisibleInSelection` (`include/ScintillaTypes.h`) shows
spaces and tabs only where they are selected. The heads of the arrows for tabs are half as large. `NotifyModified` in
`src/Editor.cxx` also draws the empty lines beside a changed line again, as their lines depend on it.

The fifth: `SelectedSpans` and `DrawSelectionCorners` in `src/EditView.cxx` round the corners of what is selected, and
`InvalidateSelection` in `src/Editor.cxx` also draws the lines beside it again. This is for one colour behind the text
and one for everything that is selected.

Make the same changes after updating Scintilla.

`lexilla/` is Lexilla 5.6.0, unchanged, from https://www.scintilla.org/lexilla560.zip
(SHA-256 `141f6b226e537205ae42ebbc847d912884aff7b6dc3a0b2b63a1225348ac2fb9`). Its files are the same as those of
`rel-5-6-0` on https://github.com/ScintillaOrg/lexilla. Only `lexlib`, the licence, the version file, `SciLexer.h` and the
modules in `lexers` that are used are kept. To use another one, copy it from there, name it in `src/lexers.cxx`, and add
the language to `core/src/languages.rs`.

`tabler/icons.ttf` has the icons that `src/icons.rs` names, from Tabler Icons 3.62.0 (MIT):
https://cdn.jsdelivr.net/npm/@tabler/icons-webfont@3.62.0/dist/fonts/tabler-icons.ttf
(SHA-256 `fce0479dfd9a0cba939c2a537d1064b97d4a5d73283d9c29de0c3790f6600f3b`).
To use another icon, look up its code on https://tabler.io/icons, add it to `src/icons.rs` and run
`python vendor/tabler/subset.py path/to/tabler-icons.ttf`, which needs `pip install fonttools`.
