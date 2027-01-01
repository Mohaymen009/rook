"""Draws every Rook logo and icon from one shape. Run: python brand/make.py (needs Pillow)."""
import io, os, struct
from PIL import Image, ImageDraw, ImageFilter, ImageFont

HERE = os.path.dirname(os.path.abspath(__file__))
# The mark, on a 56 x 56 sheet. The engine's own logo has 25 points, so this has to stay below that.
MARK = [(9.5, 8), (17.5, 8), (17.5, 14.5), (24, 14.5), (24, 8), (32, 8), (32, 14.5), (38.5, 14.5), (38.5, 8), (46.5, 8), (46.5, 22.5),
        (38, 29), (39.5, 38.5), (46.5, 42.5), (46.5, 48.5), (9.5, 48.5), (9.5, 42.5), (16.5, 38.5), (18, 29), (9.5, 22.5)]
ROUND = 0.9
SETS = {'rook': ((0x5A, 0x78, 0xFF), (0x24, 0x38, 0xA6), (255, 255, 255), (0xBF, 0xCB, 0xFF)),
        'private': ((0x3A, 0x3F, 0x5C), (0x14, 0x17, 0x2B), (0xF2, 0xF4, 0xFF), (0x9A, 0xA3, 0xCC))}


def shape(size, points, scale, left, top):
    """A mask of the shape with softly rounded corners."""
    m = Image.new('L', (size, size))
    d = ImageDraw.Draw(m)
    p = [(left + x * scale, top + y * scale) for x, y in points]
    r = ROUND * scale
    d.polygon(p, fill=255)
    for a, b in zip(p, p[1:] + p[:1]):
        d.line([a, b], fill=255, width=max(1, round(2 * r)))
        d.ellipse([a[0] - r, a[1] - r, a[0] + r, a[1] + r], fill=255)
    return m


def app(size, look='rook'):
    """The app icon: the mark on a rounded tile, folded down the middle."""
    top, bottom, light, dark = SETS[look]
    s = max(size * 4, 512) if size < 512 else size * 2
    small = size <= 24
    pad = 0 if small else s * 0.035
    tile = Image.new('L', (s, s))
    ImageDraw.Draw(tile).rounded_rectangle([pad, pad, s - 1 - pad, s - 1 - pad], radius=s * 0.235, fill=255)
    back = Image.new('RGB', (1, s))
    for y in range(s):
        back.putpixel((0, y), tuple(round(a + (b - a) * y / s) for a, b in zip(top, bottom)))
    out = Image.new('RGBA', (s, s))
    out.paste(back.resize((s, s)), (0, 0), tile)
    k = s * (0.0152 if small else 0.0136)
    left, high = (s - 56 * k) / 2, (s - 56 * k) / 2
    mark = shape(s, MARK, k, left, high)
    if not small:
        shade = mark.filter(ImageFilter.GaussianBlur(s * 0.02)).point(lambda v: v * 0.28)
        drop = Image.new('L', (s, s))
        drop.paste(shade, (0, round(s * 0.018)))
        out.alpha_composite(Image.merge('RGBA', [Image.new('L', (s, s), v) for v in (8, 12, 48)] + [Image.composite(drop, Image.new('L', (s, s)), tile)]))
    out.paste(light, (0, 0), mark)
    half = Image.new('L', (s, s))
    half.paste(mark.crop((s // 2, 0, s, s)), (s // 2, 0))
    out.paste(dark, (0, 0), half)
    out = out.resize((size, size), Image.LANCZOS)
    # The smallest one has to fit into the 645 bytes the engine has for it.
    return out.point(lambda v: min(255, round(v / 6) * 6)) if size == 16 else out


def mono(size, colour):
    s = size * 8
    k = s / 50
    out = Image.new('RGBA', (s, s), colour + (0,))
    out.putalpha(shape(s, MARK, k, (s - 56 * k) / 2, (s - 56 * k) / 2))
    return out.resize((size, size), Image.LANCZOS)


def name(height, colour, tile=False):
    """The logo with the name next to it. `tile` shows the app icon in place of the plain mark."""
    from fontTools.ttLib import TTFont
    font = TTFont(os.path.join(HERE, '..', 'panel', 'font.woff2'))
    font.flavor = None
    file = io.BytesIO()
    font.save(file)
    s = 4
    h = height * s
    out = Image.new('RGBA', (round(h * 4.375), h), colour + (0,))
    file.seek(0)
    letters = ImageFont.truetype(file, round(h * .8))
    letters.set_variation_by_axes([600])
    icon = app(h) if tile else mono(h, colour)
    out.alpha_composite(icon, (0, 0))
    words = Image.new('L', out.size)
    ImageDraw.Draw(words).text((round(h * 1.16), round(h * .49)), 'Rook', font=letters, fill=255, anchor='lm')
    out.paste(colour + (255,), (0, 0), words)
    return out.resize((round(height * 4.375), height), Image.LANCZOS)


def page(size):
    """Documents that open in Rook: a sheet of paper with the app icon on it."""
    s = size * 4
    out = Image.new('RGBA', (s, s))
    d = ImageDraw.Draw(out)
    l, r, t, b, f = s * .16, s * .84, s * .04, s * .96, s * .2
    d.polygon([(l, t), (r - f, t), (r, t + f), (r, b), (l, b)], fill=(250, 251, 255, 255), outline=(176, 184, 214, 255))
    d.polygon([(r - f, t), (r - f, t + f), (r, t + f)], fill=(206, 213, 240, 255))
    n = round(s * .44)
    out.alpha_composite(app(n), ((s - n) // 2, round(s * .42)))
    return out.resize((size, size), Image.LANCZOS)


def png(image):
    b = io.BytesIO()
    image.save(b, 'PNG', optimize=True)
    return b.getvalue()


def ico(images):
    body, head, at = b'', struct.pack('<HHH', 0, 1, len(images)), 6 + 16 * len(images)
    for i in images:
        d = png(i)
        head += struct.pack('<BBBBHHII', i.width % 256, i.height % 256, 0, 0, 1, 32, len(d), at + len(body))
        body += d
    return head + body


def svg():
    at = lambda pts: 'M' + 'L'.join(f'{x:g} {y:g}' for x, y in pts) + 'Z'
    line = f'stroke-width="{2 * ROUND}" stroke-linejoin="round"'
    mark = f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 56 56"><path d="{at(MARK)}" fill="#3450d1" stroke="#3450d1" {line}/></svg>\n'
    k, o = 512 * .0136, (512 - 56 * 512 * .0136) / 2
    logo = (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512"><defs><linearGradient id="a" x2="0" y2="1"><stop stop-color="#5a78ff"/><stop offset="1" stop-color="#2438a6"/></linearGradient>'
            f'<clipPath id="b"><path d="M28 0h28v56H28z"/></clipPath></defs><rect x="18" y="18" width="476" height="476" rx="120" fill="url(#a)"/>'
            f'<g transform="translate({o:g} {o:g}) scale({k:g})"><path d="{at(MARK)}" fill="#fff" stroke="#fff" {line}/><path clip-path="url(#b)" d="{at(MARK)}" fill="#bfcbff" stroke="#bfcbff" {line}/></g></svg>\n')
    return mark, logo


def put(name, data):
    with open(os.path.join(HERE, name), 'wb') as f:
        f.write(data if isinstance(data, bytes) else data.encode())


if __name__ == '__main__':
    mark, logo = svg()
    put('mark.svg', mark)
    put('logo.svg', logo)
    for n in (16, 24, 32, 48, 64, 128, 256, 512):
        put(f'app-{n}.png', png(app(n)))
    for n in (16, 32):
        put(f'mono-{n}.png', png(mono(n, (0x5f, 0x63, 0x68))))
    for n in (32, 64):
        put(f'name-dark-{n}.png', png(name(n, (0, 0, 0))))
        put(f'name-light-{n}.png', png(name(n, (255, 255, 255))))
    for n in (16, 24, 32, 48, 64, 128, 256):
        put(f'page-{n}.png', png(page(n)))
    sizes = (16, 20, 24, 32, 40, 48, 64, 128, 256)
    put('private-256.png', png(app(256, 'private')))
    put('rook.ico', ico([app(n) for n in sizes]))
    put('private.ico', ico([app(n, 'private') for n in sizes]))
    put('page.ico', ico([page(n) for n in (16, 24, 32, 48, 64, 128, 256)]))
    print('drawn')
