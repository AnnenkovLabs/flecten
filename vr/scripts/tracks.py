"""Cuts the recorded tracks to the length of a round on their own beat grid and writes what is heard in them.

    python3 vr/scripts/tracks.py <folder with the original files>

Per track: src/games/tracks/<id>.ogg, whose first sample is the first beat, and <id>.json with one digit per
quarter beat for the kick, the snare and the tune (0 nothing, 9 the hardest hit) and one per beat for loudness.
"""

import json
import subprocess
import sys
from pathlib import Path

import numpy as np

RATE = 48000
OUT = Path(__file__).parent.parent / "src/games/tracks"
LOUDNESS = -13.0
TAIL = 8

# bpm and the time of beat 0 were measured on the files. `cuts` are the beats kept; the last piece runs out.
TRACKS = {
    "elevate": dict(file="elevate.ogg", bpm=174.004, first=0.0036, cuts=[(88, 424 + TAIL)]),
    "another-step-back": dict(
        file="another-step-back.mp3", bpm=169.004, first=0.0037, cuts=[(32, 384), (448, 448 + TAIL)]
    ),
    "furious-freak": dict(
        file="furious-freak.mp3", bpm=126.98, first=0.4627, cuts=[(63, 159), (223, 383 + TAIL)]
    ),
    "neon-laser-horizon": dict(
        file="neon-laser-horizon.mp3",
        bpm=160.0,
        first=0.0234,
        cuts=[(0, 128), (160, 320), (408, 424 + TAIL)],
    ),
}


def decode(path):
    raw = subprocess.run(
        ["ffmpeg", "-v", "error", "-i", path, "-ac", "2", "-ar", str(RATE), "-f", "f32le", "-"],
        capture_output=True,
        check=True,
    ).stdout
    return np.frombuffer(raw, np.float32).reshape(-1, 2)


def loudness(sound):
    text = subprocess.run(
        ["ffmpeg", "-f", "f32le", "-ar", str(RATE), "-ac", "2", "-i", "-"]
        + ["-af", "ebur128", "-f", "null", "-"],
        input=sound.tobytes(),
        capture_output=True,
        check=True,
    ).stderr.decode()
    return float(text.rsplit("I:", 1)[1].split("LUFS")[0])


def splice(sound, track):
    beat = 60 / track["bpm"]
    soft = int(0.006 * RATE)
    out = np.zeros((0, 2), np.float32)
    for start, end in track["cuts"]:
        a, b = (int(round((track["first"] + k * beat) * RATE)) for k in (start, end))
        # Each piece begins a breath early, so the seam lies before the hit and not on it.
        lead = min(a, soft) if len(out) else 0
        piece = sound[a - lead : b].copy()
        if lead:
            ramp = np.linspace(0, 1, lead, dtype=np.float32)[:, None]
            out[-lead:] = out[-lead:] * (1 - ramp) + piece[:lead] * ramp
            piece = piece[lead:]
        out = np.concatenate([out, piece])
    fade = int(TAIL * beat * RATE)
    out[-fade:] *= (np.linspace(1, 0, fade, dtype=np.float32) ** 1.5)[:, None]
    return out * 10 ** ((LOUDNESS - loudness(out)) / 20)


def hear(sound, bpm):
    size, hop = 2048, 256
    mono = np.pad(sound.mean(1), (size // 2, size))
    count = len(sound) // hop
    window = np.hanning(size)
    bands = {"kick": (30, 130), "snare": (1500, 6000), "tune": (250, 1500)}
    bins = np.arange(size // 2 + 1) * RATE / size
    level = np.empty((count, len(bins)), np.float32)
    for i in range(0, count, 1024):
        at = np.arange(i, min(count, i + 1024))
        level[at] = np.abs(np.fft.rfft(mono[at[:, None] * hop + np.arange(size)] * window, axis=1))
    level = np.log1p(level)
    rise = np.maximum(0, level[4:] - level[:-4])
    step = 60 / bpm / 4
    steps = int(round(len(sound) / RATE / step))
    result = {}
    for name, (low, high) in bands.items():
        flux = np.r_[np.zeros(2), rise[:, (bins >= low) & (bins < high)].mean(1), np.zeros(8)]
        near = int(0.03 * RATE / hop)
        peaks = [flux[max(0, int(i * step * RATE / hop) - near) :][: 2 * near + 1].max() for i in range(steps)]
        floor, top = np.percentile(peaks, 35), np.percentile(peaks, 97)
        digits = np.clip((np.array(peaks) - floor) / (top - floor) * 9, 0, 9)
        result[name] = "".join(str(int(round(d))) for d in digits)
    beats = steps // 4
    power = [np.sqrt((sound[int(b * 4 * step * RATE) : int((b + 1) * 4 * step * RATE)] ** 2).mean()) for b in range(beats)]
    decibel = 20 * np.log10(np.array(power) + 1e-6)
    result["loud"] = "".join(str(int(round(d))) for d in np.clip((decibel - decibel.max() + 24) / 24 * 9, 0, 9))
    return result


for name, track in TRACKS.items():
    found = next(Path(sys.argv[1]).rglob(track["file"]))
    sound = splice(decode(found), track)
    subprocess.run(
        ["ffmpeg", "-v", "error", "-y", "-f", "f32le", "-ar", str(RATE), "-ac", "2", "-i", "-"]
        + ["-c:a", "libopus", "-b:a", "128k", "-map_metadata", "-1", str(OUT / f"{name}.ogg")],
        input=sound.astype(np.float32).tobytes(),
        check=True,
    )
    (OUT / f"{name}.json").write_text(json.dumps({"bpm": track["bpm"], **hear(sound, track["bpm"])}, indent=2) + "\n")
    print(name, f"{len(sound) / RATE:.1f} s, {sum(b - a for a, b in track['cuts']) - TAIL} beats")
