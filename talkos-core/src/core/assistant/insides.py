# What stands in a spreadsheet, a mail, a page or a packed file. Looks at nothing else, writes nothing.
import datetime, email, email.policy, html, re, sys, zipfile
import xml.etree.ElementTree as tree

FAR = 200

def bare(tag):
    return tag.rsplit("}", 1)[-1]

def named(node):
    return {bare(k): v for k, v in node.attrib.items()}

def words(node):
    return re.sub(r"\s+", " ", "".join(node.itertext())).strip()

def plain(page):
    page = re.sub(r"(?is)<(style|script|head)\b.*?</\1>", "", page)
    page = re.sub(r"(?i)</(p|div|h\d|li|tr|table|title)>|<br[^>]*>", "\n", page)
    page = re.sub(r"(?i)</t[dh]>", "\t", page)
    page = html.unescape(re.sub(r"(?s)<[^>]+>", "", page))
    return re.sub(r"\n\s*\n+", "\n", page).strip()

def show(rows):
    empty = 0
    for row in rows:
        while row and not row[-1]:
            row.pop()
        if not row:
            empty += 1
            continue
        # The number of a line stays the number of its row.
        print("\n" * empty if empty <= 20 else "(%d empty rows)\n" % empty, end="")
        empty = 0
        print("\t".join(row))

def as_date(value, kind, since):
    at = since + datetime.timedelta(days=float(value))
    at = (at + datetime.timedelta(microseconds=500_000)).replace(microsecond=0)
    if kind == "time" and float(value) < 1:
        return at.strftime("%H:%M:%S")
    return at.strftime("%Y-%m-%d" if at.time() == datetime.time() else "%Y-%m-%d %H:%M:%S")

def date_styles(packed):
    if "xl/styles.xml" not in packed.namelist():
        return []
    styles = tree.fromstring(packed.read("xl/styles.xml"))
    own = {}
    for one in styles.iter():
        if bare(one.tag) == "numFmt":
            code = re.sub(r'"[^"]*"|\[(?!h|m|s)[^\]]*\]|\\.', "", one.get("formatCode", "").lower())
            own[one.get("numFmtId")] = "date" if re.search(r"[yd]", code) else "time" if re.search(r"[hs]", code) else ""
    usual = {str(n): "date" for n in (14, 15, 16, 17, 22)}
    usual.update({str(n): "time" for n in (18, 19, 20, 21, 45, 46, 47)})
    usual.update(own)
    cells = next((one for one in styles if bare(one.tag) == "cellXfs"), [])
    return [usual.get(one.get("numFmtId"), "") for one in cells]

def from_xlsx(packed):
    shared = []
    if "xl/sharedStrings.xml" in packed.namelist():
        for one in tree.fromstring(packed.read("xl/sharedStrings.xml")):
            for sound in [part for part in one if bare(part.tag) == "rPh"]:
                one.remove(sound)
            shared.append(words(one))
    book = tree.fromstring(packed.read("xl/workbook.xml"))
    since = datetime.datetime(1899, 12, 30)
    if any(named(one).get("date1904") in ("1", "true") for one in book.iter()):
        since = datetime.datetime(1904, 1, 1)
    links = tree.fromstring(packed.read("xl/_rels/workbook.xml.rels"))
    places = {one.get("Id"): one.get("Target", "") for one in links}
    styles = date_styles(packed)
    for sheet in (one for one in book.iter() if bare(one.tag) == "sheet"):
        about = named(sheet)
        place = places.get(about.get("id"), "")
        place = place[1:] if place.startswith("/") else "xl/" + place
        if place not in packed.namelist():
            continue
        print("== %s%s" % (about.get("name"), " (hidden)" if "idden" in about.get("state", "") else ""))
        show(rows_of(tree.fromstring(packed.read(place)), shared, styles, since))

def rows_of(sheet, shared, styles, since):
    last, first_of = 0, {}
    for row in (one for one in sheet.iter() if bare(one.tag) == "row"):
        number = int(row.get("r", last + 1))
        for _ in range(min(number - last - 1, 1_000_000)):
            yield []
        last = number
        line = []
        for cell in row:
            place = cell.get("r", "")
            letters = re.match(r"[A-Z]+", place)
            if letters:
                at = 0
                for letter in letters.group():
                    at = at * 26 + ord(letter) - 64
                line += [""] * min(at - 1 - len(line), FAR)
            parts = {bare(c.tag): c for c in cell}
            value = next((words(parts[k]) for k in ("v", "is") if k in parts), "")
            kind = cell.get("t", "n")
            style = int(cell.get("s", 0))
            if kind == "s" and value.isdigit() and int(value) < len(shared):
                value = shared[int(value)]
            elif kind == "b":
                value = "TRUE" if value == "1" else "FALSE"
            elif kind == "n" and value:
                try:
                    date = styles[style] if style < len(styles) else ""
                    value = as_date(value, date, since) if date else "%.15g" % float(value)
                except (ValueError, OverflowError):
                    pass
            if "f" in parts:
                same, formula = parts["f"].get("si"), words(parts["f"])
                if formula and same is not None:
                    first_of[same] = place
                formula = formula or "as in " + first_of.get(same, "?")
                value = (value + " (=" + formula + ")").strip()
            line.append(value)
        yield line

def from_ods(packed):
    for table in tree.fromstring(packed.read("content.xml")).iter():
        if bare(table.tag) == "table":
            print("== %s" % named(table).get("name"))
            show(rows_of_ods(table))

def rows_of_ods(table):
    for row in (one for one in table.iter() if bare(one.tag) == "table-row"):
        line = []
        for cell in row:
            if bare(cell.tag) not in ("table-cell", "covered-table-cell"):
                continue
            about = named(cell)
            says = " ".join(words(p) for p in cell if bare(p.tag) == "p")
            value = about.get("value") if about.get("value-type") == "float" else about.get("date-value")
            value = value or says
            if about.get("formula"):
                formula = re.sub(r"\[([^\]]*)\]", lambda m: m.group(1).replace(".", ""), about["formula"])
                value = (value + " (=" + re.sub(r"^\w+:=|^=", "", formula) + ")").strip()
            line += [value] * min(int(about.get("number-columns-repeated", 1)), FAR)
        while line and not line[-1]:
            line.pop()
        times = int(named(row).get("number-rows-repeated", 1))
        for _ in range(min(times, 1_000_000 if not line else 2_000)):
            yield list(line)

def from_mail(place):
    with open(place, "rb") as file:
        mail = email.message_from_binary_file(file, policy=email.policy.default)
    for name in ("From", "To", "Cc", "Date", "Subject"):
        if mail[name]:
            print(name + ": " + str(mail[name]))
    print()
    body = mail.get_body(preferencelist=("plain", "html"))
    if body is not None:
        text = body.get_content()
        print(plain(text) if body.get_content_subtype() == "html" else text.strip())
    for one in mail.iter_attachments():
        data = one.get_payload(decode=True) or b""
        print("== %s (%s, %d bytes)" % (one.get_filename() or "?", one.get_content_type(), len(data)))

def from_page(place):
    with open(place, "rb") as file:
        page = file.read(20_000_000)
    says = re.search(rb"charset=[\"']?([\w-]+)", page[:2000])
    for how in ([says.group(1).decode()] if says else []) + ["utf-8", "cp1252"]:
        try:
            page = page.decode(how)
            break
        except (UnicodeDecodeError, LookupError):
            continue
    page = page if isinstance(page, str) else page.decode("latin-1")
    title = re.search(r"(?is)<title[^>]*>(.*?)</title>", page)
    if title:
        print(plain(title.group(1)))
    print(plain(page))

def main(place, kind):
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    if kind == "mail":
        return from_mail(place)
    if kind == "page":
        return from_page(place)
    with zipfile.ZipFile(place) as packed:
        names = packed.namelist()
        if kind == "sheets" and sum(one.file_size for one in packed.infolist()) > 400_000_000:
            sys.exit("too big")
        if kind == "sheets":
            return from_xlsx(packed) if "xl/workbook.xml" in names else from_ods(packed)
        for one in packed.infolist():
            print("%s\t%d\t%04d-%02d-%02d" % ((one.filename, one.file_size) + one.date_time[:3]))

main(sys.argv[1], sys.argv[2])
