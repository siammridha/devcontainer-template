"""python3 test-look.py MODE FILE WIDTH_PT HEIGHT_PT [ARGS]; positions and lengths print in points."""

import colorsys
import struct
import sys


def load(path):
    data = open(path, "rb").read()
    offset = struct.unpack_from("<I", data, 10)[0]
    width, height = struct.unpack_from("<ii", data, 18)
    bpp = struct.unpack_from("<H", data, 28)[0] // 8
    stride = (width * bpp + 3) & ~3
    rows = []
    for r in range(abs(height)):
        # A positive height means the rows are stored bottom up.
        start = offset + (abs(height) - 1 - r if height > 0 else r) * stride
        rows.append([tuple(data[start + c * bpp + 2 - i] for i in range(3)) for c in range(width)])
    return rows


def hsv(p):
    return colorsys.rgb_to_hsv(*(v / 255 for v in p))


def lum(p):
    return 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]


# The capture is in the display's color space, so colors are matched by hue, saturation and brightness, not exactly.
def matcher(code):
    want = tuple(int(code[i : i + 2], 16) for i in (0, 2, 4))
    wh, ws, wv = hsv(want)

    def match(p):
        h, s, v = hsv(p)
        if ws < 0.15:
            return s < 0.2 and abs(lum(p) - lum(want)) <= 22
        dh = min(abs(h - wh), 1 - abs(h - wh))
        # A thin glyph at 1x blends into the dark background, so a darker shade of the hue still counts.
        return dh <= 0.05 and abs(s - ws) <= 0.3 and -0.4 <= v - wv <= 0.3

    return match


FAMILIES = [(15, "red"), (40, "orange"), (70, "yellow"), (165, "green"), (195, "cyan"), (255, "blue"), (290, "purple"), (340, "pink"), (360, "red")]


def family(p):
    h, s, v = hsv(p)
    if s < 0.3 or v < 0.25:
        return None
    return next(name for top, name in FAMILIES if h * 360 < top)


def runs(flags):
    count, longest, cur = 0, 0, 0
    for f in flags:
        cur = cur + 1 if f else 0
        count += cur == 1
        longest = max(longest, cur)
    return count, longest


def lines(means, scale):
    found = []
    for i in range(2, len(means) - 2):
        a, b = means[i] - means[i - 2], means[i] - means[i + 2]
        if (a > 6 and b > 6) or (a < -6 and b < -6):
            pt = int(i / scale)
            if pt not in found:
                found.append(pt)
    return found


def main():
    mode, path, w_pt = sys.argv[1], sys.argv[2], float(sys.argv[3])
    args = sys.argv[5:]
    px = load(path)
    scale = len(px[0]) / w_pt
    flat = [p for row in px for p in row]
    if mode == "near":
        need = max(3, len(flat) // 500)
        print(" ".join("1" if sum(map(matcher(c), flat)) >= need else "0" for c in args))
    elif mode == "glyph":
        # One character's worth of pixels, whatever the area's size, since a color can be a single digit.
        need = max(3, round(4 * scale * scale))
        print(" ".join("1" if sum(map(matcher(c), flat)) >= need else "0" for c in args))
    elif mode == "share":
        print(round(sum(map(matcher(args[0]), flat)) / len(flat), 3))
    elif mode == "hues":
        counts = {}
        for p in flat:
            f = family(p)
            if f:
                counts[f] = counts.get(f, 0) + 1
        print(" ".join(sorted(f for f, n in counts.items() if n >= max(3, len(flat) // 500))))
    elif mode == "mean":
        print(" ".join(str(int(sum(p[i] for p in flat) / len(flat))) for i in range(3)))
    elif mode == "lum":
        print(int(sum(map(lum, flat)) / len(flat)))
    elif mode == "rowlines":
        print(" ".join(map(str, lines([sum(map(lum, row)) / len(row) for row in px], scale))))
    elif mode == "collines":
        cols = [[row[c] for row in px] for c in range(len(px[0]))]
        print(" ".join(map(str, lines([sum(map(lum, col)) / len(col) for col in cols], scale))))
    elif mode == "span":
        match = matcher(args[0])
        xs = [c for row in px for c, p in enumerate(row) if match(p)]
        ys = [r for r, row in enumerate(px) for p in row if match(p)]
        print(f"{int(min(xs) / scale)} {int(max(xs) / scale)} {int(min(ys) / scale)} {int(max(ys) / scale)}" if xs else "none")
    elif mode == "longest":
        match = matcher(args[0])
        print(int(max(runs(map(match, row))[1] for row in px) / scale))
    elif mode == "hollow":
        match = matcher(args[0])
        hits = [(r, c) for r, row in enumerate(px) for c, p in enumerate(row) if match(p)]
        if not hits:
            print("none")
            return
        # The lane line runs through the strip, so the dot is found as the rows wider than the line.
        width = {}
        for h in hits:
            lo, hi = width.get(h[0], (h[1], h[1]))
            width[h[0]] = (min(lo, h[1]), max(hi, h[1]))
        thin = min(hi - lo for lo, hi in width.values())
        dot = [row for row, (lo, hi) in width.items() if hi - lo > thin + 2 * scale] or list(width)
        r = (min(dot) + max(dot)) // 2
        c = (min(width[row][0] for row in dot) + max(width[row][1] for row in dot)) // 2
        print("0" if match(px[r][c]) else "1")
    elif mode == "dashes":
        floor = min(map(lum, flat)) + 25
        bright = [[lum(p) > floor for p in row] for row in px]
        if args[:1] == ["edge"]:
            # A label's text sits inside its border, so only the first and last rows with any light are counted.
            lit = [line for line in bright if any(line)]
            print(max(runs(line)[0] for line in lit[:2] + lit[-2:]) if lit else 0)
            return
        cols = [[row[c] for row in bright] for c in range(len(bright[0]))]
        print(max(runs(line)[0] for line in bright + cols))
    elif mode == "stripes":
        row = [lum(p) for p in px[len(px) // 2]]
        avg = sum(row) / len(row)
        print(sum((a - avg) * (b - avg) < 0 for a, b in zip(row, row[1:]) if abs(a - b) > 3))
    elif mode == "leftmost":
        # Gray line numbers come first in a code row, so text starts at the first bright or colored pixel.
        match = matcher(args[0])
        color = [c for row in px for c, p in enumerate(row) if match(p)]
        text = [c for row in px for c, p in enumerate(row) if lum(p) > 160 or family(p)]
        print(f"{int(min(color) / scale)} {int(min(text) / scale)}" if color and text else "none")
    else:
        sys.exit(f"unknown mode {mode}")


main()
