"""Cria uma música curta para o teste completo: test-song.py <saída.wav>"""

import math
import struct
import sys
import wave

RATE, BEAT, SECONDS = 44100, 0.5, 24
CHORDS = [(261.6, 329.6, 392.0), (196.0, 246.9, 293.7), (220.0, 261.6, 329.6), (174.6, 220.0, 261.6)]


def sample(index):
    time = index / RATE
    beat, bar = time % BEAT, int(time / BEAT / 4) % 4
    kick = math.sin(2 * math.pi * 60 * beat) * math.exp(-beat * 20) * 0.5
    chord = sum(math.sin(2 * math.pi * note * time) for note in CHORDS[bar]) * 0.1
    return int(32767 * (kick + chord))


with wave.open(sys.argv[1], "wb") as file:
    file.setnchannels(1)
    file.setsampwidth(2)
    file.setframerate(RATE)
    file.writeframes(b"".join(struct.pack("<h", sample(i)) for i in range(RATE * SECONDS)))
