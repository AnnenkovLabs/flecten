"""Optional local speech synthesis. Embedded in the sidecar, executed without a shell."""
import argparse
import importlib.util
import io
import json
import os
from pathlib import Path
import sys

MODEL = "supertonic-3"
MAX_REQUEST_BYTES = 64_000


def model_path(args):
    return Path(args.home) / "models" / "supertonic" / MODEL


def check(args):
    if importlib.util.find_spec("supertonic") is None:
        return {"ready": False, "message": "The speech engine is not installed."}
    from supertonic.loader import has_all_onnx_modules
    model = model_path(args)
    if not has_all_onnx_modules(model) or not all((model / name).is_file() for name in (
        "onnx/tts.json", "onnx/unicode_indexer.json",
        "voice_styles/" + Path(args.voice).name + ".json",
    )):
        return {"ready": False, "message": "The speech model is not downloaded."}
    return {"ready": True, "message": "Engine and model ready. Speech synthesis runs offline."}


def prepare(args):
    result = check(args)
    if result["ready"]:
        return result
    from supertonic.loader import download_model
    download_model(model_path(args), model_name=MODEL)
    return check(args)


def speak(model, request):
    from supertonic import AVAILABLE_LANGUAGES
    import soundfile as sf
    language = request["language"]
    voice = request["voice"]
    if Path(voice).name != voice:
        raise ValueError("Invalid Supertonic voice.")
    audio, _ = model.synthesize(
        request["text"], voice_style=model.get_voice_style(voice),
        lang=language if language in AVAILABLE_LANGUAGES else "na", speed=request["speed"],
    )
    output = io.BytesIO()
    sf.write(output, audio.reshape(-1), model.sample_rate, format="WAV", subtype="PCM_16")
    return output.getvalue()


def send(header, audio=b""):
    output = sys.stdout.buffer
    output.write((json.dumps(header, ensure_ascii=False) + "\n").encode("utf-8"))
    output.write(audio)
    output.flush()


def serve(args):
    from supertonic import TTS
    model = TTS(model=MODEL, model_dir=str(model_path(args)), auto_download=False)
    while line := sys.stdin.buffer.readline(MAX_REQUEST_BYTES):
        request = json.loads(line)
        try:
            if request["type"] == "warm":
                send({"ready": True})
            elif request["type"] == "speak":
                wav = speak(model, request)
                if len(wav) > request["maxBytes"]:
                    raise ValueError("Synthesized speech exceeds the audio size limit.")
                send({"bytes": len(wav)}, wav)
        except Exception as error:
            send({"error": str(error)[:8192]})


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("action", choices=["check", "prepare", "serve"])
    parser.add_argument("--home", required=True)
    parser.add_argument("--voice", default="F1")
    args = parser.parse_args()
    if args.action != "prepare":
        os.environ.update(HF_HUB_OFFLINE="1", TRANSFORMERS_OFFLINE="1")
    os.environ["HF_HUB_DISABLE_TELEMETRY"] = "1"
    if args.action == "serve":
        serve(args)
        return None
    return {"check": check, "prepare": prepare}[args.action](args)


if __name__ == "__main__":
    try:
        result = main()
        if result is not None:
            send(result)
    except Exception as error:
        send({"error": str(error)[:8192]})
        sys.exit(1)
