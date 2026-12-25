# The words in a document, for reading along. Looks at nothing else, writes nothing.
import html, re, sys, zipfile

INSIDE = r"word/document\.xml|content\.xml|ppt/slides/slide\d+\.xml|xl/sharedStrings\.xml|.*\.x?html"
said = 0
with zipfile.ZipFile(sys.argv[1]) as packed:
    parts = [one for one in packed.infolist() if re.fullmatch(INSIDE, one.filename)]
    parts.sort(key=lambda one: [int(n) if n.isdigit() else n for n in re.split(r"(\d+)", one.filename)])
    for part in parts:
        if part.file_size > 40_000_000 or said > 200_000:
            continue
        text = packed.read(part).decode("utf-8", "replace")
        text = re.sub(r"(?s)<(style|script)\b.*?</\1>", "", text)
        text = re.sub(r"</(w:p|text:p|text:h|a:p|si|p|div|h\d|li|tr)>|<br[^>]*>", "\n", text)
        text = re.sub(r"<(w:tab|text:tab)[^>]*>", "\t", text)
        text = html.unescape(re.sub(r"<[^>]+>", "", text))
        text = re.sub(r"\n\s*\n+", "\n", text).strip()
        said += len(text)
        print(text)
