#!/usr/bin/env python3
"""Files the use-case scenarios bring to Folio (docs/use-cases.md), including the unhappy ones.

Everything is invented for illustration: names, numbers and identifiers are fictional (10.5555 is
the DOI prefix reserved for examples). Usage: make_fixtures.py <folder>
"""
import csv, json, os, subprocess, sys
from reportlab.lib.pagesizes import letter
from reportlab.pdfgen import canvas

out = sys.argv[1]
os.makedirs(out, exist_ok=True)
p = lambda n: os.path.join(out, n)


def pdf(name, pages, title=None, author=None):
    c = canvas.Canvas(p(name), pagesize=letter)
    if title:
        c.setTitle(title)
    if author:
        c.setAuthor(author)
    for lines in pages:
        y = 720
        c.setFont("Times-Roman", 12)
        for line in lines:
            c.drawString(72, y, line)
            y -= 18
        c.showPage()
    c.save()


# A good article (the night-before essay, the ESL literature review).
pdf("okonkwo-2023-sleep.pdf", [
    ["Sleep and Memory in First-Year Students (illustrative sample)", "C. Okonkwo", "",
     "Students who slept fewer than six hours before an exam recalled 18 percent fewer",
     "items than students who slept eight hours.",
     "All-night study sessions are common in the first year of university."],
    ["Sleep supports the consolidation of newly learned material.",
     "We recommend that instructors discourage all-night study."],
], title="Sleep and Memory in First-Year Students", author="C. Okonkwo")

# Several short PDFs for the literature review (many sources).
for i in range(1, 9):
    pdf(f"review-source-{i:02}.pdf", [[f"Second-language writing study {i} (illustrative sample)", f"Author {i}", "",
                                        f"Feedback on drafts improved accuracy in study {i}.",
                                        "Learners revised more when feedback was specific."]],
        title=f"Second-language writing study {i}", author=f"Author {i}")

# A damaged PDF: the first 600 bytes of a good one.
data = open(p("okonkwo-2023-sleep.pdf"), "rb").read()
open(p("damaged.pdf"), "wb").write(data[:600])

# A password-protected PDF (the user password is needed to open it).
subprocess.run(["qpdf", "--encrypt", "student", "owner", "256", "--", p("okonkwo-2023-sleep.pdf"), p("locked.pdf")], check=True)

# A long book chapter scan stand-in: 300 text pages.
pdf("long-book.pdf", [[f"Page {n} of a long illustrative book.", "",
                        "The narrator returns to the harbour each evening and counts the boats.",
                        f"On this page the count is {n % 37}."] for n in range(1, 301)],
    title="A Long Illustrative Book", author="R. Example")

# (Larger than the import limit: the scenario makes that one itself, sparse, where it is needed.)

# Named .pdf but really a Word file renamed by mistake.
open(p("not-really.pdf"), "wb").write(b"PK\x03\x04" + b"\x00" * 64)

# Lab report data (CSV) and the script a student wrote.
with open(p("pendulum.csv"), "w", newline="") as f:
    w = csv.writer(f)
    w.writerow(["length_m", "period_s"])
    for L, T in [(0.2, 0.90), (0.4, 1.27), (0.6, 1.55), (0.8, 1.79), (1.0, 2.01)]:
        w.writerow([L, T])
open(p("pendulum.py"), "w").write("import math\nprint(round(2*math.pi*math.sqrt(1.0/9.81), 3))\n")

# A scanned page (a picture of printed text), for OCR and close reading.
from PIL import Image, ImageDraw, ImageFont
font = ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf", 30)
img = Image.new("RGB", (1400, 900), "white")
d = ImageDraw.Draw(img)
lines = ["CHAPTER ONE", "", "The harbour was quiet when the boats came home.",
         "She counted them twice, as her mother had taught her,",
         "and wrote the number on the inside of her wrist."]
for i, line in enumerate(lines):
    d.text((90, 90 + i * 60), line, fill="black", font=font)
img = img.rotate(0.8, fillcolor="white")
img.save(p("scanned-page.png"))

# A saved web page about slang (contested, user-written definitions).
open(p("slang-entry.html"), "w").write("""<!doctype html><html><head>
<title>rizz - definition (illustrative)</title>
<meta name="citation_title" content="rizz">
<meta property="og:site_name" content="Illustrative Slang Dictionary">
<meta name="author" content="user4521">
</head><body><article><h1>rizz</h1>
<p>Charm or the ability to attract someone, short for charisma. Submitted by user4521.</p>
<p>Example: he has so much rizz.</p></article></body></html>""")

# A news page and a social post captured as HTML (journalism student).
open(p("news-article.html"), "w").write("""<!doctype html><html><head>
<title>Council approves new bus lanes (illustrative)</title>
<meta name="citation_title" content="Council approves new bus lanes">
<meta name="citation_author" content="Lee, J.">
<meta name="citation_publication_date" content="2026/10/04">
<link rel="canonical" href="https://news.example.org/2026/10/04/bus-lanes">
</head><body><article><h1>Council approves new bus lanes</h1>
<p>The council voted 7 to 2 on Tuesday to add bus lanes on three streets.</p></article></body></html>""")
open(p("social-post.html"), "w").write("""<!doctype html><html><head>
<title>@transit_watch on Example Social (illustrative)</title>
<meta property="og:title" content="@transit_watch: buses were 12 minutes late on average today">
</head><body><p>buses were 12 minutes late on average today</p></body></html>""")

# Many small sources (a project with 200 sources).
for i in range(1, 201):
    open(p(f"note-{i:03}.md"), "w").write(
        f"# Reading note {i}\n\nSource {i} argues that local records matter for case {i}.\n\n"
        f"It reports {i % 50} interviews in the field.\n")

json.dump({"made": True}, open(p("made.json"), "w"))
print("fixtures in", out)
