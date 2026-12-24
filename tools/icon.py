"""Draws assets/mac-shell.ico: the same coloured dots as the Apps icon in the dock."""
from PIL import Image, ImageDraw
n = 1024
tile = Image.new("RGBA", (n, n))
shade = Image.new("RGBA", (1, n))
for y in range(n):
    t = y / n
    shade.putpixel((0, y), tuple(round(255 * (a + (b - a) * t)) for a, b in ((.98, .88), (.98, .89), (1, .93))) + (255,))
mask = Image.new("L", (n, n))
ImageDraw.Draw(mask).rounded_rectangle((40, 40, n - 40, n - 40), 215, 255)
tile.paste(shade.resize((n, n)), (0, 0), mask)
d = ImageDraw.Draw(tile)
colours = [(1, .27, .23), (1, .62, .04), (.2, .78, .35), (.04, .52, 1), (.69, .32, .87), (1, .8, 0), (.35, .78, .98), (1, .22, .45), (.55, .55, .6)]
for i, c in enumerate(colours):
    x, y, q = n * (.27 + .23 * (i % 3)), n * (.27 + .23 * (i // 3)), n * .08
    d.rounded_rectangle((x - q, y - q, x + q, y + q), q * .55, tuple(round(255 * v) for v in c) + (255,))
tile.resize((256, 256), Image.LANCZOS).save("assets/mac-shell.ico", sizes=[(s, s) for s in (16, 20, 24, 32, 40, 48, 64, 128, 256)])
