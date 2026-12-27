#!/usr/bin/env python3
"""Regenerates tests/fixtures/*.pdf (needs reportlab). The outputs are committed.

damaged.pdf is not made here: it is report.pdf with 59 bytes overwritten at random, and the tests rely on exactly those.
"""
import os
from reportlab.lib.pagesizes import A4, letter
from reportlab.pdfgen import canvas
from reportlab.lib.colors import HexColor

OUT = os.path.join(os.path.dirname(__file__), "..", "tests", "fixtures")
LOREM = ("Feiye is a small, fast reader. It opens documents instantly, keeps them on this "
         "computer and gets out of the way. Contact: jane@example.com or 555-010-4477. ")


def report():
    c = canvas.Canvas(f"{OUT}/report.pdf", pagesize=A4, invariant=1)
    c.setTitle("Quarterly report"); c.setAuthor("Feiye"); c.setSubject("Fixture")
    w, h = A4
    for n in range(1, 7):
        c.bookmarkPage(f"p{n}"); c.addOutlineEntry(f"Section {n}", f"p{n}", 0 if n % 2 else 1)
        c.setFillColor(HexColor("#0f172a")); c.setFont("Helvetica-Bold", 24)
        c.drawString(56, h - 84, f"Section {n}")
        c.setFont("Times-Roman", 12)
        words, y = (LOREM * 9).split(), h - 120
        line = ""
        for word in words:
            if c.stringWidth(line + word, "Times-Roman", 12) > w - 112:
                c.drawString(56, y, line.strip()); y -= 17; line = ""
            line += word + " "
        c.drawString(56, y, line.strip())
        for i, v in enumerate([40, 75, 55, 95, 120, 80]):
            c.setFillColor(HexColor(["#2563eb", "#16a34a", "#ea580c"][i % 3]))
            c.rect(80 + i * 70, 170, 44, v * 1.4, stroke=0, fill=1)
        c.setFillColor(HexColor("#2563eb")); c.setFont("Helvetica", 11)
        c.drawString(56, 120, "Visit https://example.com/docs for more")
        c.linkURL("https://example.com/docs", (56, 116, 260, 134))
        c.linkRect("", f"p{n % 6 + 1}", (400, 116, 540, 134)); c.drawString(400, 120, "Next section")
        c.showPage()
    c.save()


def form():
    c = canvas.Canvas(f"{OUT}/form.pdf", pagesize=letter, invariant=1)
    c.setTitle("Registration form"); f = c.acroForm
    c.setFont("Helvetica-Bold", 18); c.drawString(72, 720, "Registration")
    c.setFont("Helvetica", 11)
    for i, (lab, name) in enumerate([("Full name", "name"), ("Email", "email"), ("City", "city")]):
        y = 670 - i * 40
        c.drawString(72, y + 6, lab)
        f.textfield(name=name, tooltip=lab, x=180, y=y, width=280, height=22, borderWidth=1, fontSize=11)
    c.drawString(72, 550, "Subscribe"); f.checkbox(name="subscribe", x=180, y=546, size=16, buttonStyle="check")
    c.drawString(72, 510, "Plan")
    for i, v in enumerate(["basic", "pro", "team"]):
        f.radio(name="plan", value=v, selected=v == "pro", x=180 + i * 90, y=506, size=16)
        c.drawString(200 + i * 90, 510, v)
    c.drawString(72, 470, "Country")
    f.choice(name="country", value="Norway", options=["Norway", "Japan", "Brazil"], x=180, y=464, width=160, height=22, fontSize=11)
    c.drawString(72, 430, "Interests")
    f.listbox(name="interests", value="Music", options=["Music", "Art", "Sport"], x=180, y=380, width=160, height=60, fontSize=11)
    c.drawString(72, 340, "Notes")
    f.textfield(name="notes", x=180, y=270, width=280, height=84, fieldFlags="multiline", fontSize=11)
    c.save()


def rotated():
    c = canvas.Canvas(f"{OUT}/rotated.pdf", pagesize=letter, invariant=1)
    for rot in (0, 90, 180, 270):
        c.setPageRotation(rot); c.setFont("Helvetica", 20)
        c.drawString(100, 700, f"Rotated {rot} degrees")
        c.setFillColor(HexColor("#dc2626")); c.rect(100, 100, 120, 60, stroke=0, fill=1); c.setFillColor(HexColor("#000000"))
        c.showPage()
    c.save()


def secret():
    """Content that must really disappear when redacted: text, an image and a form XObject."""
    from reportlab.lib.utils import ImageReader
    from PIL import Image
    im = Image.new("RGB", (200, 100), "#ffcc00")
    for x in range(100, 200):
        for y in range(100):
            im.putpixel((x, y), (200, (x * 7) % 255, (y * 5) % 255))
    c = canvas.Canvas(f"{OUT}/secret.pdf", pagesize=letter, invariant=1)
    c.setFont("Helvetica", 14)
    c.drawString(72, 700, "Account holder: SECRETNAME lives here")
    c.drawString(72, 670, "Public line stays readable")
    c.drawImage(ImageReader(im), 72, 480, 300, 150)
    c.beginForm("fx"); c.setFont("Helvetica", 12); c.drawString(0, 0, "FORMSECRET inside xobject"); c.endForm()
    c.saveState(); c.translate(72, 400); c.doForm("fx"); c.restoreState()
    c.showPage()
    c.setFont("Helvetica", 12); c.drawString(72, 700, "Second page reuses the form:")
    c.saveState(); c.translate(72, 660); c.doForm("fx"); c.restoreState()
    c.save()


if __name__ == "__main__":
    os.makedirs(OUT, exist_ok=True)
    report(); form(); rotated(); secret()
