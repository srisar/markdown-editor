"""Makes icons.ttf, with only the icons that src/icons.rs names, from Tabler's font.

    pip install fonttools
    python vendor/tabler/subset.py path/to/tabler-icons.ttf
"""
import re
import sys
from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont, newTable

here = Path(__file__).parent
used = re.findall(r"\\u\{([0-9A-F]{4})\}", (here / "../../src/icons.rs").read_text(encoding="utf8"))
options = subset.Options(layout_features=[], glyph_names=False, notdef_outline=True, recalc_bounds=True)
font = TTFont(sys.argv[1])
subsetter = subset.Subsetter(options)
subsetter.populate(unicodes=[int(code, 16) for code in used])
subsetter.subset(font)

# Tabler's own name could be installed on the computer, with other icons in it.
for record in font["name"].names:
    record.string = {2: "Regular", 5: "Version 1.0"}.get(record.nameID, "Markdown Editor Icons")
# The outlines are drawn from their left edge, which the original doesn't store.
for name, (width, _) in list(font["hmtx"].metrics.items()):
    glyph = font["glyf"][name]
    glyph.recalcBounds(font["glyf"])
    font["hmtx"][name] = (width, getattr(glyph, "xMin", 0))
# An icon is in the middle of its line.
font["OS/2"].usWinAscent, font["OS/2"].usWinDescent = font["hhea"].ascent, -font["hhea"].descent
font["OS/2"].sTypoAscender, font["OS/2"].sTypoDescender, font["OS/2"].sTypoLineGap = 900, -100, 0
# Smooth edges in both directions at every size.
gasp = font["gasp"] = newTable("gasp")
gasp.version, gasp.gaspRange = 1, {0xFFFF: 0x000A}
font.save(here / "icons.ttf")
print(len(used), "icons,", (here / "icons.ttf").stat().st_size, "bytes")
