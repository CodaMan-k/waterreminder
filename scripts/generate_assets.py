#!/usr/bin/env python3
"""Generate anti-aliased Retina tray icons, macOS icon.icns, and WAV chimes."""
import math
import os
import shutil
import struct
import subprocess
import wave
import zlib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TRAY_DIR = os.path.join(ROOT, "assets", "tray")
SOUNDS_DIR = os.path.join(ROOT, "assets", "sounds")
ASSETS_DIR = os.path.join(ROOT, "assets")


def write_png(path: str, width: int, height: int, rgba_rows: list[bytes]) -> None:
    def chunk(tag: bytes, data: bytes) -> bytes:
        crc = zlib.crc32(tag + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)

    raw = b"".join(b"\x00" + row for row in rgba_rows)
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    idat = zlib.compress(raw, level=9)
    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", idat) + chunk(b"IEND", b"")
    with open(path, "wb") as f:
        f.write(png)


def droplet_sdf(nx: float, ny: float) -> float:
    """Signed-ish coverage for a clean teardrop centered around (0, 0).
    nx, ny in [-1, 1], with ny = -1 at top, +1 at bottom.
    """
    # Tip at (0, -0.78), round belly centered at (0, 0.18) with radius 0.54
    cy = 0.20
    r = 0.54
    tip_y = -0.78

    if ny >= cy:
        # Bottom semicircle
        dist = math.hypot(nx, ny - cy) - r
        return dist
    else:
        # Smooth teardrop taper from belly tangent up to tip
        # t goes 0 at tip_y -> 1 at cy
        t = (ny - tip_y) / (cy - tip_y)
        if t <= 0.0:
            return math.hypot(nx, ny - tip_y)
        # Smooth cubic/power profile matching circle slope at t=1
        half_w = r * (t ** 0.72) * (1.0 + 0.14 * (1.0 - t) * t)
        return abs(nx) - half_w


def render_tray_icon(size: int) -> list[bytes]:
    rows = []
    samples = 4
    for y in range(size):
        row = bytearray()
        for x in range(size):
            cov = 0.0
            for sy in range(samples):
                for sx in range(samples):
                    px = (x + (sx + 0.5) / samples) / size * 2.0 - 1.0
                    py = (y + (sy + 0.5) / samples) / size * 2.0 - 1.0
                    # Scale slightly for crisp padding
                    d = droplet_sdf(px * 1.18, py * 1.12)
                    if d <= 0.0:
                        cov += 1.0
            alpha = int(round((cov / (samples * samples)) * 255))
            # Template icon uses black RGB + alpha
            row.extend((0, 0, 0, alpha))
        rows.append(bytes(row))
    return rows


def render_app_icon(size: int) -> list[bytes]:
    rows = []
    samples = 3 if size <= 256 else 2
    # macOS squircle-like rounded rect inset
    pad = 0.10
    radius = 0.42
    limit = 1.0 - pad - radius

    for y in range(size):
        row = bytearray()
        for x in range(size):
            r_acc = g_acc = b_acc = a_acc = 0.0
            for sy in range(samples):
                for sx in range(samples):
                    px = (x + (sx + 0.5) / samples) / size * 2.0 - 1.0
                    py = (y + (sy + 0.5) / samples) / size * 2.0 - 1.0

                    # Rounded-square SDF
                    qx = max(abs(px) - limit, 0.0)
                    qy = max(abs(py) - limit, 0.0)
                    # Superellipse blend for macOS Big Sur+ feel
                    bg_dist = math.hypot(qx, qy) - radius

                    if bg_dist <= 0.0:
                        # Sky blue gradient: #38bdf8 (top) -> #0284c7 (bottom)
                        t = (py + 1.0) * 0.5
                        bg_r = 56 * (1.0 - t) + 2 * t
                        bg_g = 189 * (1.0 - t) + 132 * t
                        bg_b = 248 * (1.0 - t) + 199 * t

                        # White water droplet inside icon
                        d = droplet_sdf(px * 1.48, py * 1.42)
                        if d <= 0.0:
                            # Subtle specular highlight on upper-left of belly
                            hl_dist = math.hypot((px + 0.11) * 1.48, (py - 0.06) * 1.42)
                            if hl_dist < 0.16 and px < 0.0:
                                r_acc += 255.0
                                g_acc += 255.0
                                b_acc += 255.0
                            else:
                                # Slight soft blue tint on bottom edge of droplet
                                dt = max(0.0, min(1.0, (py + 0.5) / 1.1))
                                r_acc += 255.0 * (1.0 - 0.08 * dt)
                                g_acc += 255.0 * (1.0 - 0.03 * dt)
                                b_acc += 255.0
                        else:
                            r_acc += bg_r
                            g_acc += bg_g
                            b_acc += bg_b
                        a_acc += 255.0
            n = samples * samples
            if a_acc > 0:
                # Un-premultiply RGB by coverage count if partially transparent
                cov_n = a_acc / 255.0
                rr = int(round(min(255.0, r_acc / cov_n)))
                gg = int(round(min(255.0, g_acc / cov_n)))
                bb = int(round(min(255.0, b_acc / cov_n)))
                aa = int(round(a_acc / n))
                row.extend((rr, gg, bb, aa))
            else:
                row.extend((0, 0, 0, 0))
        rows.append(bytes(row))
    return rows


def write_wav(path: str, samples_l: list[float], samples_r: list[float], sr: int = 44100) -> None:
    with wave.open(path, "wb") as wf:
        wf.setnchannels(2)
        wf.setsampwidth(2)
        wf.setframerate(sr)
        frames = bytearray()
        for l, r in zip(samples_l, samples_r):
            li = max(-32767, min(32767, int(l * 32767.0)))
            ri = max(-32767, min(32767, int(r * 32767.0)))
            frames.extend(struct.pack("<hh", li, ri))
        wf.writeframes(bytes(frames))


def generate_sounds() -> None:
    sr = 44100

    # 1. drop.wav: realistic water-droplet upward chirp + soft second ripple
    dur = 0.45
    n = int(sr * dur)
    l_buf = []
    r_buf = []
    phase1 = 0.0
    phase2 = 0.0
    for i in range(n):
        t = i / sr
        # Primary droplet plop (0.0 -> 0.25s)
        env1 = math.exp(-t * 18.0) * min(1.0, t / 0.004)
        freq1 = 360.0 + 780.0 * (1.0 - math.exp(-t * 28.0))
        phase1 += 2.0 * math.pi * freq1 / sr
        s1 = math.sin(phase1) * env1 * 0.65

        # Soft echo ripple starting at 0.10s
        s2 = 0.0
        if t > 0.10:
            t2 = t - 0.10
            env2 = math.exp(-t2 * 22.0) * min(1.0, t2 / 0.004)
            freq2 = 520.0 + 700.0 * (1.0 - math.exp(-t2 * 30.0))
            phase2 += 2.0 * math.pi * freq2 / sr
            s2 = math.sin(phase2) * env2 * 0.28

        val = s1 + s2
        l_buf.append(val)
        r_buf.append(val * 0.96)
    write_wav(os.path.join(SOUNDS_DIR, "drop.wav"), l_buf, r_buf, sr)

    # 2. chime.wav: warm C5-E5-G5 soft harmonic chime
    dur = 0.90
    n = int(sr * dur)
    l_buf = []
    r_buf = []
    notes = [(523.25, 0.0, 0.35), (659.25, 0.07, 0.30), (783.99, 0.14, 0.28)]
    for i in range(n):
        t = i / sr
        val_l = 0.0
        val_r = 0.0
        for idx, (freq, start, amp) in enumerate(notes):
            if t >= start:
                dt = t - start
                env = math.exp(-dt * 4.8) * min(1.0, dt / 0.008)
                sig = (math.sin(2 * math.pi * freq * dt) + 0.18 * math.sin(4 * math.pi * freq * dt) * math.exp(-dt * 8.0)) * env * amp
                pan = 0.45 + idx * 0.05
                val_l += sig * (1.0 - pan * 0.2)
                val_r += sig * (0.8 + pan * 0.2)
        l_buf.append(val_l)
        r_buf.append(val_r)
    write_wav(os.path.join(SOUNDS_DIR, "chime.wav"), l_buf, r_buf, sr)

    # 3. gentle.wav: soft single marimba-like tone (A4 + soft octave)
    dur = 0.65
    n = int(sr * dur)
    l_buf = []
    r_buf = []
    for i in range(n):
        t = i / sr
        env = math.exp(-t * 6.5) * min(1.0, t / 0.006)
        sig = (math.sin(2 * math.pi * 440.0 * t) * 0.55 + math.sin(2 * math.pi * 880.0 * t) * 0.15 * math.exp(-t * 10.0)) * env
        l_buf.append(sig)
        r_buf.append(sig)
    write_wav(os.path.join(SOUNDS_DIR, "gentle.wav"), l_buf, r_buf, sr)


def main() -> None:
    os.makedirs(TRAY_DIR, exist_ok=True)
    os.makedirs(SOUNDS_DIR, exist_ok=True)

    # Tray icons
    write_png(os.path.join(TRAY_DIR, "tray-iconTemplate.png"), 16, 16, render_tray_icon(16))
    write_png(os.path.join(TRAY_DIR, "tray-iconTemplate@2x.png"), 32, 32, render_tray_icon(32))

    # App .iconset -> icon.icns
    iconset_dir = os.path.join(ASSETS_DIR, "AppIcon.iconset")
    if os.path.exists(iconset_dir):
        shutil.rmtree(iconset_dir)
    os.makedirs(iconset_dir)

    icon_specs = [
        ("icon_16x16.png", 16),
        ("icon_16x16@2x.png", 32),
        ("icon_32x32.png", 32),
        ("icon_32x32@2x.png", 64),
        ("icon_128x128.png", 128),
        ("icon_128x128@2x.png", 256),
        ("icon_256x256.png", 256),
        ("icon_256x256@2x.png", 512),
        ("icon_512x512.png", 512),
        ("icon_512x512@2x.png", 1024),
    ]
    cache: dict[int, list[bytes]] = {}
    for fname, px in icon_specs:
        if px not in cache:
            cache[px] = render_app_icon(px)
        write_png(os.path.join(iconset_dir, fname), px, px, cache[px])

    icns_path = os.path.join(ASSETS_DIR, "icon.icns")
    subprocess.run(["iconutil", "-c", "icns", iconset_dir, "-o", icns_path], check=True)
    shutil.rmtree(iconset_dir)

    generate_sounds()
    print("Generated tray PNGs, icon.icns, and WAV sounds successfully.")


if __name__ == "__main__":
    main()
