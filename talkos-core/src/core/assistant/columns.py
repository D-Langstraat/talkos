# ============================================================================
# File: talkos-core/src/core/assistant/columns.py
# Module: Spreadsheet as Lines (Python helper)
# ----------------------------------------------------------------------------
# PURPOSE
# --------
# Prints the biggest sheet of a spreadsheet as lines with tabs. Looks at
# nothing else, writes nothing.
#
#   - Input: the path of an .xlsx or .ods file. Both are zip files with XML
#     inside, so Python's own library is enough to read them.
#   - Limits: a file with more than 200 MB inside is not read, and a gap or a
#     repeated cell counts for 200 columns at most.
#   - Not in use: no other file in this repository runs it at present. The work
#     is done by insides.py.
# ============================================================================

import re, sys, zipfile
import xml.etree.ElementTree as tree

# The name of an XML tag without the address in braces that stands before it.
def bare(tag):
    return tag.rsplit("}", 1)[-1]

# All the text inside one XML element, on one line.
def words(node):
    return "".join(node.itertext()).replace("\t", " ").replace("\n", " ").strip()

# Gives the rows of each sheet of an .xlsx file, one sheet after the other. A
# row is a list of texts.
def from_xlsx(packed):
    # A text that is in several cells stands in the file once, and the cells
    # only have its number.
    shared = []
    if "xl/sharedStrings.xml" in packed.namelist():
        for one in tree.fromstring(packed.read("xl/sharedStrings.xml")):
            shared.append(words(one))
    for name in packed.namelist():
        if not re.fullmatch(r"xl/worksheets/sheet\d+\.xml", name):
            continue
        rows = []
        for row in tree.fromstring(packed.read(name)).iter():
            if bare(row.tag) != "row":
                continue
            line = []
            for cell in row:
                letters = re.match(r"[A-Z]+", cell.get("r", ""))
                if letters:
                    at = 0
                    for letter in letters.group():
                        at = at * 26 + ord(letter) - 64
                    # Empty cells are left out of the file. The letters say
                    # which column this one is in: A is 1, Z is 26, AA is 27.
                    # The gap is filled with empty texts.
                    line += [""] * min(at - 1 - len(line), 200)
                value = next((words(c) for c in cell if bare(c.tag) in ("v", "is")), "")
                if cell.get("t") == "s" and value.isdigit() and int(value) < len(shared):
                    value = shared[int(value)]
                line.append(value)
            rows.append(line)
        yield rows

# The same for an .ods file, where all sheets are in one XML file. A cell that
# is repeated stands there once, with how often.
def from_ods(packed):
    for table in tree.fromstring(packed.read("content.xml")).iter():
        if bare(table.tag) != "table":
            continue
        rows = []
        for row in table.iter():
            if bare(row.tag) != "table-row":
                continue
            line = []
            for cell in row:
                if bare(cell.tag) != "table-cell":
                    continue
                said = {bare(k): v for k, v in cell.attrib.items()}
                value = said.get("value") or words(cell)
                line += [value] * min(int(said.get("number-columns-repeated", 1)), 200)
            while line and not line[-1]:
                line.pop()
            rows.append(line)
        yield rows

with zipfile.ZipFile(sys.argv[1]) as packed:
    if sum(one.file_size for one in packed.infolist()) < 200_000_000:
        sheets = from_xlsx(packed) if "xl/workbook.xml" in packed.namelist() else from_ods(packed)
        for row in max(sheets, key=lambda rows: sum(map(len, rows)), default=[]):
            print("\t".join(row))

# END OF FILE
