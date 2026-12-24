# Vendored code

`scintilla/` is Scintilla 5.7.0, with one change, from https://www.scintilla.org/scintilla570.zip
(SHA-256 `3c295e5d84694b35e5cb7094b78fad617fcc0287390935e381ec2b66d09bb32e`).
Only `src`, `include`, `win32`, the licence and the version file are kept.

The change: in `win32/ScintillaWin.cxx`, `D2D1_RENDER_TARGET_TYPE_DEFAULT` is replaced by
`D2D1_RENDER_TARGET_TYPE_SOFTWARE` (three places). Loading the graphics driver took about
200 ms at start-up and 50 MB of memory, and did not make drawing text faster. Make the same
change after updating Scintilla.
