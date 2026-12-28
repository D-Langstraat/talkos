# The biggest sheet of a spreadsheet as lines with tabs. Looks at nothing else, writes nothing.
import re, sys, zipfile
import xml.etree.ElementTree as tree

def bare(tag):
    return tag.rsplit("}", 1)[-1]

def words(node):
    return "".join(node.itertext()).replace("\t", " ").replace("\n", " ").strip()

def from_xlsx(packed):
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
                    line += [""] * min(at - 1 - len(line), 200)
                value = next((words(c) for c in cell if bare(c.tag) in ("v", "is")), "")
                if cell.get("t") == "s" and value.isdigit() and int(value) < len(shared):
                    value = shared[int(value)]
                line.append(value)
            rows.append(line)
        yield rows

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
