# ============================================================================
# File: talkos-core/src/core/assistant/words.py
# Module: Words in a Document (Python helper)
# ----------------------------------------------------------------------------
# PURPOSE
# --------
# Prints the words in a document, for reading along. Looks at nothing else,
# writes nothing.
#
#   - Input: the path of a file. With a second word it is all of it: what
#     stands above and below the pages too, and notes.
#   - Office files and e-books are zip files with XML or web pages inside. The
#     tags are taken out with patterns, without reading the XML as a tree.
#   - Limits: a part of more than 40 MB is left out, and reading stops soon
#     after 200,000 letters, or 2 million when all of it is asked for.
#   - Fits in: this text is built into TalkOS and given to python3. There must
#     be no ampersand in this file, not even in a comment. A test in
#     what_stands_in.rs checks that.
# ============================================================================

import html, re, sys, zipfile

# The parts with the text itself, and those beside it, like footnotes.
INSIDE = r"word/document\.xml|content\.xml|ppt/slides/slide\d+\.xml|xl/sharedStrings\.xml|.*\.x?html"
BESIDE = r"word/(header|footer|footnotes|endnotes|comments)\d*\.xml|ppt/notesSlides/notesSlide\d+\.xml"
whole = len(sys.argv) > 2
most = 2_000_000 if whole else 200_000
said = 0
with zipfile.ZipFile(sys.argv[1]) as packed:
    parts = [one for one in packed.infolist() if re.fullmatch(INSIDE, one.filename)]
    # Numbers count as numbers here, so slide 10 comes after slide 9.
    parts.sort(key=lambda one: [int(n) if n.isdigit() else n for n in re.split(r"(\d+)", one.filename)])
    if whole:
        parts += [one for one in packed.infolist() if re.fullmatch(BESIDE, one.filename)]
    for part in parts:
        if part.file_size > 40_000_000 or said > most:
            continue
        text = packed.read(part).decode("utf-8", "replace")
        if whole:
            # Crossed out, or a note for the program that counts the pages.
            text = re.sub(r"(?s)<w:(del|instrText)\b[^>]*(?<!/)>.*?</w:\1>", "", text)
            # A row of a table is a line, with tabs in it.
            text = re.sub(r"</(w:p|text:p)>\s*</(w:tc|table:table-cell)>", "\t", text)
            text = re.sub(r"</a:p>\s*</a:txBody>(?=\s*(<a:tcPr|</a:tc>))", "\t", text)
            text = re.sub(r"</(w:tr|table:table-row|a:tr)>", "\n", text)
        text = re.sub(r"(?s)<(style|script)\b.*?</\1>", "", text)
        text = re.sub(r"</(w:p|text:p|text:h|a:p|si|p|div|h\d|li|tr)>|<br[^>]*>", "\n", text)
        text = re.sub(r"<(w:tab|text:tab)[^>]*>", "\t", text)
        text = html.unescape(re.sub(r"<[^>]+>", "", text))
        text = re.sub(r"\n\s*\n+", "\n", text).strip()
        text = re.sub(r"\t+(?=\n|$)", "", text) if whole else text
        said += len(text)
        if whole and text and not re.search(r"(document|content)\.xml$", part.filename):
            print("== " + re.sub(r".*/|\.\w+$", "", part.filename))
        print(text)

# END OF FILE
