"""Builds public/images/marketing/* from the two ActaZ-owned source artworks (#210)."""
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

SRC = Path(sys.argv[1])
REPO = Path(sys.argv[2])
OUT = REPO / "public/images/marketing"
OUT.mkdir(parents=True, exist_ok=True)
HERO = SRC / "hero_themis_1797699968423.jpg"
OG = SRC / "og_default_1797699984408.jpg"
FONTS = REPO / "node_modules/@fontsource"
SERIF = FONTS / "instrument-serif/files/instrument-serif-latin-400-normal.woff"
SANS = FONTS / "instrument-sans/files/instrument-sans-latin-500-normal.woff"
SANS_SEMI = FONTS / "instrument-sans/files/instrument-sans-latin-600-normal.woff"

NAVY = (13, 19, 30)
IVORY = (246, 244, 238)
GOLD = (217, 199, 143)
MUTED = (214, 210, 200)


def hero():
    src = Image.open(HERO).convert("RGB")
    for width in (800, 1440):
        height = round(width * src.height / src.width)
        img = src.resize((width, height), Image.LANCZOS)
        img.save(OUT / f"hero-themis-{width}.webp", "WEBP", quality=78, method=6)
        if width == 1440:
            img.save(OUT / "hero-themis-1440.jpg", "JPEG", quality=80, optimize=True, progressive=True)


def cover(path):
    src = Image.open(path).convert("RGB")
    scale = 1200 / src.width
    img = src.resize((1200, round(src.height * scale)), Image.LANCZOS)
    top = (img.height - 630) // 2
    return img.crop((0, top, 1200, top + 630))


def scrim(img):
    """Navy gradient from the left so the copy stays legible on any backdrop."""
    overlay = Image.new("RGBA", img.size)
    draw = ImageDraw.Draw(overlay)
    for x in range(img.width):
        t = x / img.width
        alpha = int(240 * max(0.0, 1 - t / 0.72) ** 0.9) if t < 0.72 else 0
        draw.line([(x, 0), (x, img.height)], fill=(*NAVY, alpha))
    return Image.alpha_composite(img.convert("RGBA"), overlay)


def wrap(draw, text, font, width):
    lines, line = [], ""
    for word in text.split():
        trial = f"{line} {word}".strip()
        if draw.textlength(trial, font=font) <= width:
            line = trial
        else:
            lines.append(line)
            line = word
    lines.append(line)
    return lines


def og(name, base, eyebrow, title, subtitle):
    img = scrim(cover(base))
    draw = ImageDraw.Draw(img)
    x, y = 72, 92
    eyebrow_font = ImageFont.truetype(str(SANS_SEMI), 22)
    draw.text((x, y), eyebrow.upper(), font=eyebrow_font, fill=GOLD, spacing=4)
    y += 54
    title_font = ImageFont.truetype(str(SERIF), 68)
    for line in wrap(draw, title, title_font, 620):
        draw.text((x, y), line, font=title_font, fill=IVORY)
        y += 74
    y += 18
    sub_font = ImageFont.truetype(str(SANS), 27)
    for line in wrap(draw, subtitle, sub_font, 600):
        draw.text((x, y), line, font=sub_font, fill=MUTED)
        y += 38
    draw.line([(x, 540), (x + 64, 540)], fill=GOLD, width=2)
    brand = ImageFont.truetype(str(SERIF), 40)
    draw.text((x, 556), "ActaZ", font=brand, fill=IVORY)
    tag = ImageFont.truetype(str(SANS), 20)
    draw.text((x + 118, 574), "ERP jurídico para escritórios brasileiros", font=tag, fill=MUTED)
    img.convert("RGB").save(OUT / f"og-{name}.jpg", "JPEG", quality=82, optimize=True, progressive=True)


hero()
og("home", HERO, "ERP jurídico · pt-BR", "O ERP jurídico para escritórios brasileiros",
   "Prazos determinísticos, publicações, CRM, financeiro e IA revisável em um só lugar.")
og("seguranca", OG, "Segurança · LGPD · Sigilo", "Segurança e sigilo desde a arquitetura",
   "Isolamento por escritório, segredo de justiça (Art. 189 CPC) e trilha de auditoria.")
og("planos", OG, "Planos", "Planos sob medida para o seu escritório",
   "Valores de referência. Proposta comercial sob consulta.")
og("contato", HERO, "Demonstração", "Solicite uma demonstração do ActaZ",
   "Conheça o sistema com dados fictícios, sem compromisso.")

for f in sorted(OUT.iterdir()):
    with Image.open(f) as im:
        print(f.name, im.size, f.stat().st_size)
