#!/usr/bin/env python3
"""Sample sources for the screenshots: a two-page journal article (PDF), field notes
(Markdown), survey results (JSON), a bar chart (PNG), a report saved from Word (DOCX), a saved
web page (HTML) and a reference file (BibTeX). Invented for illustration; every name, figure
and identifier is fictional (10.5555 is the DOI prefix reserved for examples)."""
import json, os, sys, zipfile
from reportlab.lib.pagesizes import letter
from reportlab.pdfgen import canvas

out = sys.argv[1]
os.makedirs(out, exist_ok=True)

pages = [
    ["Designing Responsibility",
     "A. Lindqvist (illustrative sample)",
     "",
     "Debates over autonomous systems in cyberspace have largely inherited the",
     "vocabulary of kinetic weapons. That inheritance brings an assumption about",
     "time: that a person can stand between detection and response.",
     "",
     "Defensive systems now act within milliseconds, faster than any review.",
     "In the 2023 exercise, 62 of 80 automated responses ran before an analyst saw an alert."],
    ["Responsibility need not be located at the moment of execution; it can be",
     "fixed, documented and audited at the moment the thresholds are set.",
     "",
     "The engineer who sets the threshold has made the decision.",
     "",
     "Critics will object that thresholds cannot anticipate every adversary."],
]
c = canvas.Canvas(os.path.join(out, "lindqvist-2024.pdf"), pagesize=letter)
c.setTitle("Designing Responsibility")
c.setAuthor("A. Lindqvist")
for lines in pages:
    y = 720
    for i, line in enumerate(lines):
        c.setFont("Helvetica-Bold" if (lines is pages[0] and i == 0) else "Times-Roman", 16 if (lines is pages[0] and i == 0) else 12)
        c.drawString(72, y, line)
        y -= 22
    c.showPage()
c.save()

open(os.path.join(out, "field-notes.md"), "w").write(
    "# Interview notes\n\nThe analyst said attribution of the incident took eleven days.\n\n"
    "Nobody reviewed the automated response before it ran.\n")
json.dump({"survey": "Automated response survey (illustrative)",
           "finding": "Most respondents could not name who approved the response threshold",
           "respondents": 40}, open(os.path.join(out, "survey.json"), "w"), indent=2)
# A bar chart as a picture (PNG): its words and numbers are drawn, so OCR can read them.
from PIL import Image, ImageDraw, ImageFont
font = lambda size, bold=False: ImageFont.truetype(
    f"/usr/share/fonts/truetype/dejavu/DejaVuSans{'-Bold' if bold else ''}.ttf", size)
img = Image.new("RGB", (900, 560), "white")
d = ImageDraw.Draw(img)
d.text((40, 24), "Days to attribute an incident (illustrative)", fill="black", font=font(30, True))
bars = [("2021", 19), ("2022", 15), ("2023", 13), ("2024", 11)]
base, left, w, scale = 470, 120, 120, 18
d.line((left - 20, base, 860, base), fill="black", width=2)
for i, (year, days) in enumerate(bars):
    x = left + i * 180
    d.rectangle((x, base - days * scale, x + w, base), fill=(52, 86, 140))
    d.text((x + 38, base - days * scale - 40), str(days), fill="black", font=font(28, True))
    d.text((x + 28, base + 14), year, fill="black", font=font(26))
d.text((40, 520), "Source: Field survey of 40 analysts", fill="black", font=font(22))
img.save(os.path.join(out, "attribution-chart.png"))

# A report saved from Word: its document properties name the title, author and date. The first
# page also prints a DOI (a clue Folio reads from the text).
W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
paras = [
    "Human Oversight of Automated Incident Response",
    "N. Okafor, Illustrative Institute for Network Policy, Technical Report 17",
    "https://doi.org/10.5555/folio.2025.017",
    "Automated response tools are now configured once and then left to act. "
    "In the twelve organisations we studied, thresholds were reviewed on average once every nine months.",
    "Oversight that happens only when a threshold is first set is oversight of a moment, not of a system.",
]
body = "".join(f'<w:p><w:r><w:t xml:space="preserve">{t}</w:t></w:r></w:p>' for t in paras)
with zipfile.ZipFile(os.path.join(out, "okafor-2025-oversight.docx"), "w", zipfile.ZIP_DEFLATED) as z:
    z.writestr("[Content_Types].xml", '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
        '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
        '<Default Extension="xml" ContentType="application/xml"/>'
        '<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>'
        '<Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/>'
        '<Override PartName="/docProps/app.xml" ContentType="application/vnd.openxmlformats-officedocument.extended-properties+xml"/>'
        '</Types>')
    z.writestr("_rels/.rels", '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>'
        '<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/>'
        '<Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties" Target="docProps/app.xml"/>'
        '</Relationships>')
    z.writestr("word/document.xml", f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="{W}"><w:body>{body}</w:body></w:document>')
    z.writestr("docProps/core.xml", '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" '
        'xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" '
        'xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">'
        '<dc:title>Human Oversight of Automated Incident Response</dc:title>'
        '<dc:creator>N. Okafor</dc:creator>'
        '<dcterms:created xsi:type="dcterms:W3CDTF">2025-03-14T09:00:00Z</dcterms:created>'
        '</cp:coreProperties>')
    z.writestr("docProps/app.xml", '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties">'
        '<Company>Illustrative Institute for Network Policy</Company></Properties>')

# A saved web page: its tags state the details for citing, and two of its places disagree
# (the page's own date and its structured data's date differ by a day; its window title adds the
# site's name).
open(os.path.join(out, "review-of-thresholds.html"), "w").write("""<!doctype html>
<html lang="en"><head><meta charset="utf-8">
<title>Who reviews the thresholds? | Illustrative Policy Review</title>
<meta name="citation_title" content="Who reviews the thresholds?">
<meta name="citation_author" content="Mensah, Kofi">
<meta name="citation_publication_date" content="2024/05/02">
<meta name="citation_journal_title" content="Illustrative Policy Review">
<meta name="citation_doi" content="10.5555/ipr.2024.0502">
<meta property="og:title" content="Who reviews the thresholds?">
<script type="application/ld+json">{"@context": "https://schema.org", "@type": "Article",
 "headline": "Who reviews the thresholds?", "datePublished": "2024-05-03",
 "author": {"@type": "Person", "name": "Kofi Mensah"}}</script>
<link rel="canonical" href="https://policy-review.example/2024/thresholds">
</head><body><article><h1>Who reviews the thresholds?</h1><p class="byline">By Kofi Mensah</p>
<p>A threshold written in January answers questions nobody had asked yet. By May it answers
questions nobody remembers asking.</p>
<p>Every organisation that automates its first response should name the person who reviews each
threshold, and say how often.</p></article></body></html>
""")

# A reference file exported from a reference manager: two entries, one already in the project.
open(os.path.join(out, "reading-list.bib"), "w").write("""@article{lindqvist2024,
  author  = {Lindqvist, A.},
  title   = {Designing Responsibility},
  journal = {Journal of Illustrative Cyber Ethics},
  year    = {2024},
  volume  = {3},
  number  = {2},
  pages   = {1--2}
}

@book{hale2023,
  author    = {Hale, Morgan and Ito, Ren},
  title     = {Who Answers for the Machine? Accountability in Automated Defense},
  publisher = {Illustrative University Press},
  year      = {2023}
}
""")
print("fixtures in", out)
