"""Makes FerrisTubePictures.ttf: one wide and empty letter that a picture is drawn over, for emojis that no font has.

python pictures.py (needs fonttools)
"""

from pathlib import Path

from fontTools.fontBuilder import FontBuilder
from fontTools.ttLib import TTFont
from fontTools.ttLib.tables._g_l_y_f import Glyph

FOLDER = Path(__file__).parent
# YouTube draws an emoji 16 wide with 2 on both sides, in a text of 14.
WIDTH = 20 / 14
NAME = "FerrisTube Pictures"

roboto = TTFont(FOLDER / "Roboto-Regular.ttf")
em = roboto["head"].unitsPerEm
lines, sizes = roboto["hhea"], roboto["OS/2"]

font = FontBuilder(em, isTTF=True)
font.setupGlyphOrder([".notdef", "space", "m", "picture"])
# Without an "m", no text system of ours takes it for a font to write with.
font.setupCharacterMap({0x20: "space", 0x6D: "m", 0xFFFC: "picture"})
font.setupGlyf({name: Glyph() for name in font.font.getGlyphOrder()})
width = round(em * WIDTH)
font.setupHorizontalMetrics({".notdef": (width, 0), "space": (width, 0), "m": (width, 0), "picture": (width, 0)})
# The same heights as the text around it, so that no line gets taller.
font.setupHorizontalHeader(ascent=lines.ascent, descent=lines.descent, lineGap=lines.lineGap)
font.setupNameTable({"familyName": NAME, "styleName": "Regular", "uniqueFontIdentifier": NAME, "fullName": NAME,
                     "psName": NAME.replace(" ", "") + "-Regular", "version": "Version 1.0"})
font.setupOS2(sTypoAscender=sizes.sTypoAscender, sTypoDescender=sizes.sTypoDescender, sTypoLineGap=sizes.sTypoLineGap,
              usWinAscent=sizes.usWinAscent, usWinDescent=sizes.usWinDescent, fsSelection=sizes.fsSelection, fsType=0)
font.setupPost()
font.updateHead(created=0, modified=0)
font.font.recalcTimestamp = False
font.save(FOLDER / "FerrisTubePictures.ttf")
