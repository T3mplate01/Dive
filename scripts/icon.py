import math, struct, zlib, sys
N = 1024
U = 6.0                     # px per logo unit (logo viewBox is 100)
CX = CY = N / 2
BODY = 824                  # macOS icon grid body
R = BODY * 0.225
def clamp(v, a=0.0, b=1.0): return a if v < a else b if v > b else v
def mix(a, b, t): return tuple(a[i] + (b[i] - a[i]) * t for i in range(len(a)))
def rr_dist(x, y):
    hx = hy = BODY / 2 - R
    qx, qy = abs(x - CX) - hx, abs(y - CY) - hy
    return math.hypot(max(qx, 0), max(qy, 0)) + min(max(qx, qy), 0) - R
def f(u): return 55 - 15 * math.sin(math.pi * (u - 14) / 36)
def fp(u): return -15 * math.pi / 36 * math.cos(math.pi * (u - 14) / 36)
PTS = [(14 + i * 0.05, f(14 + i * 0.05)) for i in range(1441)]
def wave_dist(u, v):
    if u < 8 or u > 92 or abs(v - 55) > 22: return 99.0
    lo, hi = max(0, int((u - 20) / 0.05)), min(1440, int((u - 8) / 0.05) + 1)
    return min(math.hypot(u - a, v - b) for a, b in PTS[lo:hi + 1]) if hi >= lo else 99.0
rows = []
for y in range(N):
    row = bytearray([0])
    for x in range(N):
        px, py = x + 0.5, y + 0.5
        a_body = clamp(0.5 - rr_dist(px, py))
        if a_body <= 0:
            row += b"\0\0\0\0"; continue
        t = py / N
        col = mix((26, 22, 40), (9, 9, 14), t)
        u, v = (px - CX) / U + 50, (py - CY) / U + 50
        d = math.hypot(u - 50, v - 50)
        a_c = clamp((46 - d) * U + 0.5)
        if a_c > 0:
            g = clamp(((u - 4) + (v - 4)) / 184)
            circ = mix((167, 139, 250), (34, 211, 238), g)
            hl = clamp(1 - math.hypot(u - 36, v - 30) / 40) * 0.18
            circ = mix(circ, (255, 255, 255), hl)
            a_w = clamp((4.2 - wave_dist(u, v)) * U + 0.5) * a_c
            circ = mix(circ, (255, 255, 255), a_w)
            col = mix(col, circ, a_c)
        else:
            glow = clamp(1 - (d - 46) / 30) ** 2 * 0.22
            col = mix(col, (124, 92, 255), glow)
        row += bytes((int(col[0]), int(col[1]), int(col[2]), int(255 * a_body)))
    rows.append(bytes(row))
def chunk(t, d): c = struct.pack(">I", len(d)) + t + d; return c + struct.pack(">I", zlib.crc32(t + d) & 0xffffffff)
png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", N, N, 8, 6, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(b"".join(rows), 9)) + chunk(b"IEND", b"")
open(sys.argv[1] if len(sys.argv) > 1 else "scripts/icon.png", "wb").write(png)
