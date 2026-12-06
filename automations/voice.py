import json
import os
import sys
from pathlib import Path


def find_model():
    configured = os.environ.get("VOSK_MODEL_PATH")
    candidates = [
        configured,
        str(Path.home() / ".local/share/tipo-jarvis/vosk-model"),
        "/opt/tipo-jarvis/vosk-model",
    ]
    for candidate in candidates:
        if candidate and Path(candidate).is_dir():
            return candidate
    return None


try:
    import sounddevice as sd
    from vosk import KaldiRecognizer, Model
except ImportError as error:
    print(
        f"Linux voice dependencies missing: {error}. Install vosk and sounddevice.",
        file=sys.stderr,
    )
    raise SystemExit(2)


model_path = find_model()
if not model_path:
    print(
        "Vosk model not found. Set VOSK_MODEL_PATH or install a Portuguese model.",
        file=sys.stderr,
    )
    raise SystemExit(3)

model = Model(model_path)
recognizer = KaldiRecognizer(model, 16000)

try:
    with sd.RawInputStream(
        samplerate=16000,
        blocksize=8000,
        dtype="int16",
        channels=1,
    ) as stream:
        while True:
            data, _ = stream.read(8000)
            if recognizer.AcceptWaveform(bytes(data)):
                result = json.loads(recognizer.Result())
                text = result.get("text", "").strip()
                if text:
                    print(text, flush=True)
except KeyboardInterrupt:
    pass
except Exception as error:
    print(f"Linux voice capture failed: {error}", file=sys.stderr)
    raise SystemExit(4)
