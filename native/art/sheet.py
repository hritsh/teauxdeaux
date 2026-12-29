#!/usr/bin/env python3
"""Validate and render the bedroq pixel-art icon set using Python stdlib only."""

import os
import struct
import sys
import zlib

ART_DIR = os.path.dirname(os.path.abspath(__file__))

PALETTE = {
    ".": (0, 0, 0, 0),
    "K": (0x00, 0x00, 0x00, 255),
    "W": (0xFF, 0xFF, 0xFF, 255),
    "L": (0xC0, 0xC0, 0xC0, 255),
    "D": (0x55, 0x55, 0x55, 255),
    "R": (0xFF, 0x3B, 0x30, 255),
    "O": (0xFF, 0x8A, 0x00, 255),
    "Y": (0xFF, 0xDD, 0x33, 255),
    "G": (0x55, 0xDD, 0x33, 255),
    "C": (0x66, 0xDD, 0xFF, 255),
    "B": (0x33, 0x99, 0xFF, 255),
    "N": (0x0A, 0x2A, 0x6B, 255),
    "P": (0x88, 0x44, 0xCC, 255),
    "M": (0xFF, 0x77, 0xBB, 255),
    "T": (0x00, 0xAA, 0xAA, 255),
    "S": (0xA8, 0x64, 0x32, 255),
}

TILE_COLORS = [
    ("red",    (0xE0, 0x3A, 0x3E, 255)),
    ("orange", (0xF0, 0x7C, 0x22, 255)),
    ("yellow", (0xE8, 0xB9, 0x23, 255)),
    ("green",  (0x38, 0xB2, 0x49, 255)),
    ("cyan",   (0x25, 0xB5, 0xD3, 255)),
    ("blue",   (0x2E, 0x7C, 0xF6, 255)),
    ("purple", (0x89, 0x44, 0xCC, 255)),
    ("pink",   (0xE8, 0x52, 0x98, 255)),
    ("slate",  (0x5C, 0x66, 0x72, 255)),
    ("teal",   (0x15, 0x9A, 0x9C, 255)),
]

EXPECTED_TASK_ICONS = [
    "cart", "pin", "grad", "briefcase", "terminal", "dollar", "heart", "chat",
    "play", "bulb", "home", "mail", "phone", "book", "pencil", "doc",
    "calendar", "clock", "bug", "wrench", "gear", "key", "lock", "car",
    "plane", "train", "food", "coffee", "gift", "shirt", "pill", "dumbbell",
    "music", "camera", "game", "watch", "paint", "leaf", "trash", "box",
    "flag", "star", "people", "globe", "chart", "bank", "washer", "bed",
    "paw", "spark", "ticket", "scissors",
]

EXPECTED_APP_ICONS = [
    "inbox", "note", "canvas", "board", "kanban", "matrix", "shelf", "folder",
    "tag", "search", "sync", "agent", "hermes", "sweep", "plus", "check",
    "image", "link", "settings", "sidebar", "moon", "sun", "eye", "eyeoff",
    "warning",
]

EXPECTED_ICONS = EXPECTED_TASK_ICONS + EXPECTED_APP_ICONS

# Tiny 3x5 bitmap font for sheet labels
FONT_3X5 = {
    "a": ["010", "101", "111", "101", "101"],
    "b": ["110", "101", "110", "101", "110"],
    "c": ["011", "100", "100", "100", "011"],
    "d": ["110", "101", "101", "101", "110"],
    "e": ["111", "100", "110", "100", "111"],
    "f": ["111", "100", "110", "100", "100"],
    "g": ["011", "100", "101", "101", "011"],
    "h": ["101", "101", "111", "101", "101"],
    "i": ["111", "010", "010", "010", "111"],
    "j": ["001", "001", "001", "101", "010"],
    "k": ["101", "101", "110", "101", "101"],
    "l": ["100", "100", "100", "100", "111"],
    "m": ["101", "111", "111", "101", "101"],
    "n": ["110", "101", "101", "101", "101"],
    "o": ["010", "101", "101", "101", "010"],
    "p": ["110", "101", "110", "100", "100"],
    "q": ["010", "101", "101", "011", "001"],
    "r": ["110", "101", "110", "101", "101"],
    "s": ["011", "100", "010", "001", "110"],
    "t": ["111", "010", "010", "010", "010"],
    "u": ["101", "101", "101", "101", "111"],
    "v": ["101", "101", "101", "101", "010"],
    "w": ["101", "101", "111", "111", "101"],
    "x": ["101", "101", "010", "101", "101"],
    "y": ["101", "101", "010", "010", "010"],
    "z": ["111", "001", "010", "100", "111"],
    "-": ["000", "000", "111", "000", "000"],
    " ": ["000", "000", "000", "000", "000"],
    "0": ["111", "101", "101", "101", "111"],
    "1": ["010", "110", "010", "010", "111"],
    "2": ["110", "001", "010", "100", "111"],
}


def parse_grids(path):
    """Parse `@ name` blocks separated by blank lines."""
    with open(path, "r", encoding="utf-8") as f:
        raw_lines = [line.rstrip("\r\n") for line in f]

    grids = {}
    order = []
    i = 0
    n = len(raw_lines)
    while i < n:
        line = raw_lines[i]
        if line == "":
            i += 1
            continue
        if not line.startswith("@ "):
            raise ValueError(f"{path}:{i+1}: expected '@ <name>', got {line!r}")
        name = line[2:].strip()
        if not name:
            raise ValueError(f"{path}:{i+1}: empty icon name")
        if name in grids:
            raise ValueError(f"{path}:{i+1}: duplicate icon name {name!r}")
        i += 1
        rows = []
        while i < n and raw_lines[i] != "":
            if raw_lines[i].startswith("@ "):
                raise ValueError(f"{path}:{i+1}: missing blank line before {raw_lines[i]!r}")
            rows.append(raw_lines[i])
            i += 1
        grids[name] = rows
        order.append(name)
    return order, grids


def validate_grids(path, order, grids, width, height, legal_chars, expected_names,
                   require_margin=False, max_fills=None, forbid_transparent=False):
    errors = []
    for name in expected_names:
        if name not in grids:
            errors.append(f"{path}: missing required icon {name!r}")
    for name in order:
        if name not in expected_names:
            errors.append(f"{path}: unexpected icon {name!r}")

    for name in order:
        rows = grids[name]
        if len(rows) != height:
            errors.append(f"{path} [{name}]: expected {height} rows, got {len(rows)}")
            continue
        fills = set()
        for y, row in enumerate(rows):
            if len(row) != width:
                errors.append(f"{path} [{name}] row {y}: expected {width} cols, got {len(row)}")
                continue
            for x, ch in enumerate(row):
                if ch not in legal_chars:
                    errors.append(f"{path} [{name}] ({x},{y}): illegal char {ch!r}")
                if forbid_transparent and ch == ".":
                    errors.append(f"{path} [{name}] ({x},{y}): transparent pixel not allowed")
                if ch not in (".", "K"):
                    fills.add(ch)
                if require_margin and (x == 0 or x == width - 1 or y == 0 or y == height - 1):
                    if ch != ".":
                        errors.append(f"{path} [{name}] ({x},{y}): violates 1-cell margin ({ch!r})")
        if max_fills is not None and len(fills) > max_fills:
            errors.append(f"{path} [{name}]: {len(fills)} fills ({sorted(fills)}), max is {max_fills}")

    return errors


def write_png(path, width, height, rgba_bytes):
    """Write an RGBA PNG file using only stdlib zlib/struct."""
    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    stride = width * 4
    raw = bytearray()
    for y in range(height):
        raw.append(0)  # filter type 0 (None)
        start = y * stride
        raw.extend(rgba_bytes[start:start + stride])
    idat = zlib.compress(bytes(raw), level=9)

    with open(path, "wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n")
        f.write(chunk(b"IHDR", ihdr))
        f.write(chunk(b"IDAT", idat))
        f.write(chunk(b"IEND", b""))


class Canvas:
    def __init__(self, width, height, bg=(0x1C, 0x1E, 0x24, 255)):
        self.width = width
        self.height = height
        self.buf = bytearray(bytes(bg) * (width * height))

    def fill_rect(self, x0, y0, w, h, color):
        r, g, b, a = color
        if a == 0:
            return
        for y in range(max(0, y0), min(self.height, y0 + h)):
            row_off = y * self.width * 4
            for x in range(max(0, x0), min(self.width, x0 + w)):
                idx = row_off + x * 4
                if a == 255:
                    self.buf[idx:idx + 4] = bytes((r, g, b, 255))
                else:
                    inv = 255 - a
                    self.buf[idx] = (r * a + self.buf[idx] * inv) // 255
                    self.buf[idx + 1] = (g * a + self.buf[idx + 1] * inv) // 255
                    self.buf[idx + 2] = (b * a + self.buf[idx + 2] * inv) // 255
                    self.buf[idx + 3] = 255

    def draw_grid(self, rows, x0, y0, scale, bg_tile=None):
        h = len(rows)
        w = len(rows[0])
        if bg_tile is not None:
            self.fill_rect(x0, y0, w * scale, h * scale, bg_tile)
        for gy, row in enumerate(rows):
            for gx, ch in enumerate(row):
                col = PALETTE[ch]
                if col[3] == 0:
                    continue
                self.fill_rect(x0 + gx * scale, y0 + gy * scale, scale, scale, col)

    def draw_text(self, text, x0, y0, scale=2, color=(0xE6, 0xE8, 0xEE, 255)):
        cx = x0
        for ch in text.lower():
            glyph = FONT_3X5.get(ch, FONT_3X5[" "])
            for gy, row in enumerate(glyph):
                for gx, bit in enumerate(row):
                    if bit == "1":
                        self.fill_rect(cx + gx * scale, y0 + gy * scale, scale, scale, color)
            cx += 4 * scale

    def save(self, path):
        write_png(path, self.width, self.height, self.buf)


def render_scaled_grid(rows, scale, out_path):
    h = len(rows)
    w = len(rows[0])
    canvas = Canvas(w * scale, h * scale, bg=(0, 0, 0, 0))
    canvas.draw_grid(rows, 0, 0, scale, bg_tile=None)
    canvas.save(out_path)


def render_sheet(order, grids, out_path):
    cols = 7
    rows_count = (len(order) + cols - 1) // cols

    # Each cell: 4x tile (64x64) + gap (6) + right column with 2x (32x32) over 1x (16x16)
    cell_w = 120
    cell_h = 92
    pad_x = 16
    pad_y = 16

    width = pad_x * 2 + cols * cell_w
    height = pad_y * 2 + rows_count * cell_h
    canvas = Canvas(width, height, bg=(0x18, 0x1A, 0x20, 255))

    for idx, name in enumerate(order):
        col_i = idx % cols
        row_i = idx // cols
        cx = pad_x + col_i * cell_w
        cy = pad_y + row_i * cell_h

        _, tile_rgb = TILE_COLORS[idx % len(TILE_COLORS)]

        # Subtle cell frame
        canvas.fill_rect(cx + 2, cy + 2, cell_w - 6, cell_h - 6, (0x24, 0x27, 0x30, 255))

        # 4x icon on tile (64x64)
        canvas.draw_grid(grids[name], cx + 8, cy + 8, scale=4, bg_tile=tile_rgb)
        # 2x icon on same tile (32x32)
        canvas.draw_grid(grids[name], cx + 78, cy + 8, scale=2, bg_tile=tile_rgb)
        # 1x icon on same tile (16x16)
        canvas.draw_grid(grids[name], cx + 78, cy + 48, scale=1, bg_tile=tile_rgb)

        # Label underneath
        canvas.draw_text(name, cx + 8, cy + 76, scale=2, color=(0xD8, 0xDC, 0xE6, 255))

    canvas.save(out_path)


def main():
    icons_path = os.path.join(ART_DIR, "icons.txt")
    appicon_path = os.path.join(ART_DIR, "app-icon.txt")
    glyph_path = os.path.join(ART_DIR, "glyph.txt")

    all_errors = []

    icon_order, icon_grids = parse_grids(icons_path)
    all_errors.extend(validate_grids(
        icons_path, icon_order, icon_grids,
        width=16, height=16,
        legal_chars=set(PALETTE.keys()),
        expected_names=EXPECTED_ICONS,
        require_margin=True,
        max_fills=4,
    ))

    app_order, app_grids = parse_grids(appicon_path)
    all_errors.extend(validate_grids(
        appicon_path, app_order, app_grids,
        width=32, height=32,
        legal_chars=set(PALETTE.keys()),
        expected_names=["appicon-a", "appicon-b"],
        require_margin=False,
        forbid_transparent=True,
    ))

    glyph_order, glyph_grids = parse_grids(glyph_path)
    all_errors.extend(validate_grids(
        glyph_path, glyph_order, glyph_grids,
        width=16, height=16,
        legal_chars={".", "K"},
        expected_names=["glyph"],
        require_margin=False,
    ))

    if all_errors:
        print(f"VALIDATION FAILED ({len(all_errors)} errors):", file=sys.stderr)
        for err in all_errors:
            print("  -", err, file=sys.stderr)
        sys.exit(1)

    render_sheet(icon_order, icon_grids, os.path.join(ART_DIR, "sheet.png"))
    render_scaled_grid(app_grids["appicon-a"], 32, os.path.join(ART_DIR, "appicon-a-1024.png"))
    render_scaled_grid(app_grids["appicon-b"], 32, os.path.join(ART_DIR, "appicon-b-1024.png"))
    render_scaled_grid(glyph_grids["glyph"], 2, os.path.join(ART_DIR, "glyph.png"))

    print(f"OK: validated {len(icon_order)} icons, 2 app icons, 1 glyph.")
    print("Wrote: sheet.png, appicon-a-1024.png, appicon-b-1024.png, glyph.png")


if __name__ == "__main__":
    main()
