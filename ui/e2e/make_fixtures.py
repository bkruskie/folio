#!/usr/bin/env python3
"""Sample sources for the screenshots: a two-page journal article (PDF), field notes
(Markdown), survey results (JSON) and a bar chart (PNG). Invented for illustration; every
name and figure is fictional."""
import json, os, sys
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
print("fixtures in", out)
