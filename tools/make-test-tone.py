"""Writes a 120 BPM test track (a kick-like click every 0.5 s over a quiet
440 Hz tone), 40 seconds by default. Mixxx detects 120 BPM and key A minor,
so beat grid and status announcements have known answers.

    python tools/make-test-tone.py [output.wav] [seconds]
    (default: %TEMP%\\MixxxAccessTestTone.wav, 40 seconds)
"""
import math
import os
import struct
import sys
import wave

RATE = 44100
DEFAULT_SECONDS = 40


def main():
    path = sys.argv[1] if len(sys.argv) > 1 else os.path.join(
        os.environ.get("TEMP", "."), "MixxxAccessTestTone.wav")
    seconds = int(sys.argv[2]) if len(sys.argv) > 2 else DEFAULT_SECONDS
    frames = bytearray()
    for i in range(RATE * seconds):
        t = i / RATE
        kick = math.exp(-((t % 0.5) * 40)) * math.sin(2 * math.pi * 60 * t)
        sample = int(12000 * kick + 2000 * math.sin(2 * math.pi * 440 * t))
        frames += struct.pack("<hh", sample, sample)
    with wave.open(path, "wb") as out:
        out.setnchannels(2)
        out.setsampwidth(2)
        out.setframerate(RATE)
        out.writeframes(bytes(frames))
    print(path)


if __name__ == "__main__":
    main()
