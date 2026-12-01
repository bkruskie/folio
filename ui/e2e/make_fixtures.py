#!/usr/bin/env python3
"""Sample sources for the screenshots: a two-page journal article (PDF), field notes (Markdown)
and survey results (JSON). Invented for illustration; every name and figure is fictional."""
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
     "Defensive systems now act within milliseconds, faster than any review."],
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
print("fixtures in", out)
