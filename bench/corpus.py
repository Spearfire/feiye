"""Makes the sample files for the speed measurements: `python3 bench/corpus.py <dir>`.

Needs reportlab and Pillow. The same input always gives the same bytes, so timings and
picture checksums taken on different days can be compared.
"""
import io, math, random, sys
from pathlib import Path
from PIL import Image, ImageDraw, ImageFilter
from reportlab.lib.utils import ImageReader
from reportlab.pdfbase import pdfmetrics
from reportlab.pdfbase.ttfonts import TTFont
from reportlab.pdfgen import canvas

out = Path(sys.argv[1]); out.mkdir(parents=True, exist_ok=True)
fonts = Path("/usr/share/fonts/truetype/dejavu")
for name, file in [("Body", "DejaVuSans.ttf"), ("Bold", "DejaVuSans-Bold.ttf"), ("Mono", "DejaVuSansMono.ttf")]:
    pdfmetrics.registerFont(TTFont(name, fonts / file))
rnd = random.Random(20260101)
WORDS = ["".join(rnd.choice("aeiou") if i % 2 else rnd.choice("bcdfghklmnprstvw") for i in range(rnd.randint(2, 10))) for _ in range(4000)]

def new(name):
    return canvas.Canvas(str(out / name), pagesize=(595, 842), pageCompression=1, invariant=1)

def book(pages=1000):
    c = new("book.pdf")
    for n in range(pages):
        c.setFont("Bold", 18); c.drawString(60, 780, f"Chapter {n // 20 + 1}, page {n + 1}")
        y = 750
        for line in range(52):
            text, font = "", "Mono" if line % 13 == 12 else "Body"
            while pdfmetrics.stringWidth(text, font, 10) < 440: text += rnd.choice(WORDS) + " "
            if line == n % 52: text = "needle " + text[7:]
            c.setFont(font, 10); c.drawString(60, y, text.strip()); y -= 13.5
        c.bookmarkPage(f"p{n}")
        if n % 20 == 0: c.addOutlineEntry(f"Chapter {n // 20 + 1}", f"p{n}")
        c.showPage()
    c.save()

def plans(pages=20, lines=20000):
    c = new("plans.pdf")
    for n in range(pages):
        c.setLineWidth(0.3)
        for i in range(lines // 40):
            c.setStrokeColorRGB(rnd.random(), rnd.random(), rnd.random())
            p = c.beginPath(); x, y = rnd.uniform(40, 555), rnd.uniform(40, 800); p.moveTo(x, y)
            for k in range(40):
                x += 14 * math.cos(k * 0.7 + i); y += 14 * math.sin(k * 0.5 + i); p.lineTo(x, y)
            c.drawPath(p)
        c.setFont("Bold", 14); c.drawString(40, 815, f"Sheet {n + 1}"); c.showPage()
    c.save()

def scans(pages=40):
    c = new("scans.pdf")
    for n in range(pages):
        im = Image.new("L", (1700, 2200), 245); d = ImageDraw.Draw(im)
        for y in range(150, 2050, 34):
            x = 150
            while x < 1500:
                w = rnd.randint(20, 120); d.rectangle((x, y, x + w, y + 16), fill=rnd.randint(10, 90)); x += w + 14
        im = Image.merge("RGB", (im.filter(ImageFilter.GaussianBlur(1.2)),) * 3)
        b = io.BytesIO(); im.save(b, "JPEG", quality=85); b.seek(0)
        c.drawImage(ImageReader(b), 0, 0, 595, 842); c.showPage()
    c.save()

book(); plans(); scans()
