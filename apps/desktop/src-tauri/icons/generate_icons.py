#!/usr/bin/env python3
"""Generate ADM app icon PNG files from SVG design."""
import struct
import zlib
import math

def make_png(width, height, pixels):
    """Create a PNG from RGBA pixel data (list of lists of (r,g,b,a))."""
    # IHDR
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    ihdr_crc = zlib.crc32(b"IHDR" + ihdr) & 0xFFFFFFFF
    ihdr_chunk = struct.pack(">I", 13) + b"IHDR" + ihdr + struct.pack(">I", ihdr_crc)

    # IDAT
    raw = b""
    for row in pixels:
        raw += b"\x00"  # filter type none
        for r, g, b, a in row:
            raw += bytes([r, g, b, a])
    compressed = zlib.compress(raw, 9)
    idat_crc = zlib.crc32(b"IDAT" + compressed) & 0xFFFFFFFF
    idat_chunk = struct.pack(">I", len(compressed)) + b"IDAT" + compressed + struct.pack(">I", idat_crc)

    # IEND
    iend_crc = zlib.crc32(b"IEND") & 0xFFFFFFFF
    iend_chunk = struct.pack(">I", 0) + b"IEND" + struct.pack(">I", iend_crc)

    return b"\x89PNG\r\n\x1a\n" + ihdr_chunk + idat_chunk + iend_chunk


def draw_icon(size):
    """Draw the ADM icon: dark emerald rounded square with white downward arrow."""
    img = [[(5, 150, 105, 255) for _ in range(size)] for _ in range(size)]  # #059669

    # Rounded square mask (slightly lighter at edges for depth)
    cx = cy = size / 2
    radius = size * 0.44
    corner_radius = size * 0.215

    for y in range(size):
        for x in range(size):
            dx = x - cx
            dy = y - cy
            dist = math.sqrt(dx * dx + dy * dy)

            # Rounded square: inside corner radius or within overall radius
            if dist < radius:
                # Check corners
                in_corner = (
                    abs(dx) > size * 0.27 and abs(dy) > size * 0.27
                )
                if in_corner:
                    # Distance from nearest corner center
                    corner_dx = abs(dx) - size * 0.27
                    corner_dy = abs(dy) - size * 0.27
                    corner_dist = math.sqrt(corner_dx * corner_dx + corner_dy * corner_dy)
                    if corner_dist > corner_radius:
                        continue  # outside rounded corner
                # Inside the icon - fill with gradient-like effect
                # Slightly lighter center
                intensity = 1.0 - (dist / radius) * 0.15
                r = min(255, int(5 * intensity))
                g = min(255, int(150 * intensity))
                b = min(255, int(105 * intensity))
                img[y][x] = (r, g, b, 255)

    # Draw downward arrow (white)
    arrow_w = size * 0.22
    arrow_h = size * 0.18
    arrow_x0 = cx - arrow_w / 2
    arrow_y0 = size * 0.34
    arrow_x1 = cx
    arrow_y1 = arrow_y0 + arrow_h
    arrow_x2 = cx + arrow_w / 2

    # Arrow shaft
    shaft_w = size * 0.075
    shaft_x0 = cx - shaft_w / 2
    shaft_y0 = arrow_y1
    shaft_y1 = size * 0.72

    def in_triangle(px, py, x0, y0, x1, y1, x2, y2):
        """Barycentric coordinate test for point in triangle."""
        def sign(p1, p2, p3):
            return (p1[0] - p3[0]) * (p2[1] - p3[1]) - (p2[0] - p3[0]) * (p1[1] - p3[1])
        d1 = sign((px, py), (x0, y0), (x1, y1))
        d2 = sign((px, py), (x1, y1), (x2, y2))
        d3 = sign((px, py), (x2, y2), (x0, y0))
        has_neg = (d1 < 0) or (d2 < 0) or (d3 < 0)
        has_pos = (d1 > 0) or (d2 > 0) or (d3 > 0)
        return not (has_neg and has_pos)

    for y in range(size):
        for x in range(size):
            # Arrow head (triangle)
            if in_triangle(x, y, arrow_x0, arrow_y0, arrow_x1, arrow_y1, arrow_x2, arrow_y0):
                img[y][x] = (255, 255, 255, 255)
            # Arrow shaft (rectangle)
            if shaft_x0 <= x <= shaft_x0 + shaft_w and shaft_y0 <= y <= shaft_y1:
                img[y][x] = (255, 255, 255, 255)

    return img


# Generate all sizes
sizes = [32, 128, 256, 512]
for s in sizes:
    img = draw_icon(s)
    png_data = make_png(s, s, img)
    name = f"{s}x{s}.png"
    if s == 512:
        name = "icon.png"
    with open(name, "wb") as f:
        f.write(png_data)
    print(f"Generated {name} ({s}x{s})")

# Generate 32x32 specifically
img32 = draw_icon(32)
with open("32x32.png", "wb") as f:
    f.write(make_png(32, 32, img32))
print("Generated 32x32.png")

print("\nDone! You still need to generate icon.ico manually using an image editor.")
print("Recommended sizes for icon.ico: 16x16, 32x32, 48x48, 256x256")

# Generate icon.ico
import os
ico_entries = []
ico_image_data = []

for s in [16, 32, 48, 256]:
    png_path = f"{s}x{s}.png"
    if not os.path.exists(png_path):
        img = draw_icon(s)
        png_data = make_png(s, s, img)
        with open(png_path, "wb") as f:
            f.write(png_data)
    with open(png_path, "rb") as f:
        png_bytes = f.read()
    ico_entries.append((s, len(png_bytes)))
    ico_image_data.append(png_bytes)

# Build ICO
# Header: reserved(2), type(1=ICO), count(2)
header = struct.pack("<HHH", 0, 1, len(ico_entries))
# Directory entries: width, height, color_count(0), reserved(1), planes(2), bit_count(32), size(4), offset(4)
dir_entries = b""
offset = 6 + 16 * len(ico_entries)
for (s, data_size) in ico_entries:
    w = s if s < 256 else 0
    h = s if s < 256 else 0
    dir_entries += struct.pack("<BBBBHHII", w, h, 0, 0, 1, 32, data_size, offset)
    offset += data_size

ico_data = header + dir_entries + b"".join(ico_image_data)
with open("icon.ico", "wb") as f:
    f.write(ico_data)
print("Generated icon.ico")
