"""Mixes the sounds of the blades from CC0 recordings (swishes, wet impacts, splatters) and a few made parts.

    python3 vr/scripts/cuts.py <folder with the unpacked recordings>

Writes src/sound/cuts.ogg: half-second slots in the order of SLOTS in src/sound/cuts.ts. A blade through a
cube bites 80 ms into its slot, everything else starts at once.
"""

import subprocess
import sys
from pathlib import Path

import numpy as np

RATE = 48000
SLOT = RATE // 2
BITE = 0.08
FOLDER = Path(sys.argv[1])
T = np.arange(SLOT) / RATE
luck = np.random.default_rng(7)


def read(name, start=0.0, seconds=0.5, speed=1.0):
    path = next(FOLDER.rglob(name))
    raw = subprocess.run(
        ["ffmpeg", "-v", "error", "-i", path, "-ac", "1", "-ar", str(RATE), "-f", "f32le", "-"],
        capture_output=True,
        check=True,
    ).stdout
    sound = np.frombuffer(raw, np.float32)[int(start * RATE) :][: int(seconds * speed * RATE)]
    return np.interp(np.arange(0, len(sound), speed), np.arange(len(sound)), sound)


def band(sound, low, high):
    spectrum = np.fft.rfft(sound, 2 * SLOT)
    f = np.fft.rfftfreq(2 * SLOT, 1 / RATE) + 1e-9
    spectrum *= 1 / np.sqrt(1 + (low / f) ** 4) / np.sqrt(1 + (f / high) ** 4)
    return np.fft.irfft(spectrum)[: len(sound)]


def unit(sound):
    return sound / np.abs(sound).max()


def noise(low, high, fall):
    return unit(band(luck.normal(size=SLOT), low, high) * np.exp(-T * fall))


def thump(start, end, fall):
    return np.sin(2 * np.pi * (end * T + (start - end) / 40 * (1 - np.exp(-40 * T)))) * np.exp(-T * fall)


def modes(notes, falls):
    parts = zip(notes, falls)
    return unit(sum(np.sin(2 * np.pi * f * T + i) * np.exp(-T * d) for i, (f, d) in enumerate(parts)))


def lay(*parts):
    """(sound, seconds in, level) on one slot, softly limited, with clean ends."""
    out = np.zeros(SLOT)
    for sound, at, level in parts:
        i = int(at * RATE)
        size = min(len(sound), SLOT - i)
        out[i : i + size] += sound[:size] * level
    out = np.tanh(out * 1.2)
    ends = np.minimum(1, np.minimum(T / 0.0008, (0.5 - T) / 0.03))
    return unit(out * ends) * 0.9


def wet(name, start, fall, speed=1.0):
    piece = read(name, start, 0.4, speed)
    return unit(piece * np.exp(-np.arange(len(piece)) / RATE * fall))


def cube(k):
    """The swing comes, light cracks open, and there is weight behind it. No pitch that could fight a song."""
    speed = [1.5, 1.7, 1.35, 1.6][k % 4]
    air = unit(band(read(f"swish-{[3, 9, 4, 8, 1, 5, 6, 7][k]}.wav", speed=speed), 350, 9000))
    lead = max(0, BITE - np.abs(air).argmax() / RATE - 0.012)
    high = 1 + 0.05 * (k - 3.5)
    return lay(
        (air, lead, 0.55),
        (noise(2600, 9500, 210), BITE, 0.85),
        (modes([1190 * high, 1873 * high, 2790 * high, 4130 * high], [60, 75, 95, 130]), BITE, 0.6),
        (noise(4500, 12000, 26), BITE, 0.28),
        (thump(200, 66, 22), BITE, 0.8),
    )


def soft(k):
    name, start = [("impactsplat03.mp3.flac", 0.12), ("impactsplat05.mp3.flac", 0.12), ("impactsplat04.mp3.flac", 0.2)][k]
    bright = wet("impactsplat01.mp3.flac", 0.09 + 0.12 * k, 20)
    return lay((wet(name, start, 9), 0, 0.9), (bright, 0.004, 0.45), (thump(180, 60, 20), 0, 0.75), (noise(3000, 9000, 160), 0, 0.3))


def crisp(k):
    name, start = [("impactsplat07.mp3.flac", 0.215), ("impactsplat08.mp3.flac", 0.355), ("impactsplat06.mp3.flac", 0.055)][k]
    return lay((wet(name, start, 13, 1.1), 0, 0.95), (noise(2200, 9000, 120), 0, 0.7), (thump(260, 95, 32), 0, 0.55))


def shell(k):
    crack = wet(["crack11.mp3.flac", "crack12.mp3.flac", "crack11.mp3.flac"][k], [0.17, 0.16, 0.33][k], 15)
    knock = modes([(410 + 35 * k), (930 + 70 * k), 1710 + 90 * k], [32, 40, 60])
    return lay((knock, 0, 0.6), (crack, 0.002, 0.9), (wet("impactsplat02.mp3.flac", 0.24, 14), 0.03, 0.5), (thump(170, 58, 20), 0, 0.7))


def splat(k):
    name, start = [("impactsplat06.mp3.flac", 0.06), ("impactsplat02.mp3.flac", 0.23), ("impactsplat01.mp3.flac", 0.28)][k]
    return lay((wet(name, start, 22, 1.15), 0, 1.0), (thump(150, 70, 45), 0, 0.35))


slots = [cube(k) for k in range(8)] + [make(k) for make in (soft, crisp, shell, splat) for k in range(3)]
subprocess.run(
    ["ffmpeg", "-v", "error", "-y", "-f", "f32le", "-ar", str(RATE), "-ac", "1", "-i", "-"]
    + ["-c:a", "libopus", "-b:a", "112k", "-map_metadata", "-1", str(Path(__file__).parent.parent / "src/sound/cuts.ogg")],
    input=np.concatenate(slots).astype(np.float32).tobytes(),
    check=True,
)
