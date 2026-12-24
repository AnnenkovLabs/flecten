"""Optional local speech engines. Embedded in the sidecar, executed without a shell."""
import argparse
import ctypes
import importlib.util
import io
import json
import os
from pathlib import Path
import shutil
import sys
import sysconfig
import tempfile
import urllib.request
import wave
import zipfile

VOSK_MODELS = {
    "vosk-model-small-ru-0.22": "ru",
    "vosk-model-small-en-us-0.15": "en",
    "vosk-model-small-uk-v3-nano": "uk",
}
SUPER_TONIC_MODEL = "supertonic-3"
WHISPER_MODELS = {"tiny", "base", "small", "medium", "large-v3", "large-v3-turbo"}


def model_path(args):
    return Path(args.home) / "models" / args.engine / args.model


def check(args):
    package = {"faster-whisper": "faster_whisper", "vosk": "vosk", "supertonic": "supertonic"}[args.engine]
    if importlib.util.find_spec(package) is None:
        return {"ready": False, "message": 'Engine not installed. Click "Install engine and model".'}
    model = model_path(args)
    if args.engine == "supertonic":
        from supertonic.loader import has_all_onnx_modules
        if not has_all_onnx_modules(model) or not all((model / name).is_file() for name in (
            "onnx/tts.json", "onnx/unicode_indexer.json",
            "voice_styles/" + Path(args.voice).name + ".json",
        )):
            return {"ready": False, "message": 'Model not downloaded. Click "Install engine and model".'}
        return {"ready": True, "message": "Engine and model ready. Speech synthesis runs offline."}
    files = ["model.bin", "config.json", "tokenizer.json"] if args.engine == "faster-whisper" else ["am/final.mdl", "conf/model.conf"]
    if not all((model / name).is_file() for name in files):
        return {"ready": False, "message": 'Model not downloaded. Click "Install engine and model".'}
    return {"ready": True, "message": "Engine and model ready. Dictation runs offline."}


def prepare(args):
    if args.engine == "supertonic":
        result = check(args)
        if result["ready"]:
            return result
        from supertonic.loader import download_model
        download_model(model_path(args), model_name=args.model)
        return check(args)
    destination = model_path(args)
    destination.parent.mkdir(parents=True, exist_ok=True)
    if args.engine == "faster-whisper":
        dll_paths = preload_cuda() if args.device == "cuda" else []
        from faster_whisper.utils import download_model
        download_model(args.model, output_dir=str(destination))
    elif not check(args)["ready"]:
        # Only catalogued model URLs are accepted. Extract into a private staging directory.
        url = "https://alphacephei.com/vosk/models/" + args.model + ".zip"
        with tempfile.TemporaryDirectory(dir=destination.parent) as temporary:
            temporary = Path(temporary)
            archive_path = temporary / "model.zip"
            total = 0
            with urllib.request.urlopen(url, timeout=60) as response, archive_path.open("wb") as output:
                while True:
                    chunk = response.read(1024 * 1024)
                    if not chunk:
                        break
                    total += len(chunk)
                    if total > 250 * 1024 * 1024:
                        raise ValueError("Model archive exceeds 250 MB.")
                    output.write(chunk)
            with zipfile.ZipFile(archive_path) as archive:
                if sum(member.file_size for member in archive.infolist()) > 500 * 1024 * 1024:
                    raise ValueError("Extracted model exceeds 500 MB.")
                for member in archive.infolist():
                    target = (temporary / member.filename).resolve()
                    if not target.is_relative_to(temporary.resolve()) or (member.external_attr >> 16) & 0o170000 == 0o120000:
                        raise ValueError("Unsafe path in model archive.")
                archive.extractall(temporary)
            if destination.exists():
                raise ValueError("Model directory already exists and is incomplete: " + str(destination))
            shutil.move(str(temporary / args.model), destination)
    result = check(args)
    if not result["ready"]:
        raise ValueError(result["message"])
    return result


def preload_cuda():
    root = Path(sysconfig.get_path("purelib")) / "nvidia"
    if sys.platform == "win32":
        handles = []
        for package in ("cublas", "cudnn"):
            directory = root / package / "bin"
            if directory.is_dir():
                handles.append(os.add_dll_directory(str(directory)))
        for package, name in (("cublas", "cublasLt64_12.dll"), ("cublas", "cublas64_12.dll"),
                              ("cudnn", "cudnn64_9.dll")):
            library = root / package / "bin" / name
            if library.is_file():
                ctypes.WinDLL(str(library))
        return handles
    for package, name in (
        ("cublas", "libcublasLt.so.12"), ("cublas", "libcublas.so.12"),
        ("cudnn", "libcudnn.so.9"), ("cudnn", "libcudnn_graph.so.9"),
        ("cudnn", "libcudnn_ops.so.9"), ("cudnn", "libcudnn_cnn.so.9"),
        ("cudnn", "libcudnn_adv.so.9"), ("cudnn", "libcudnn_heuristic.so.9"),
        ("cudnn", "libcudnn_engines_precompiled.so.9"), ("cudnn", "libcudnn_engines_runtime_compiled.so.9"),
    ):
        library = root / package / "lib" / name
        if library.is_file():
            ctypes.CDLL(str(library), mode=ctypes.RTLD_GLOBAL)
    return []


def load(args):
    result = check(args) if args.engine != "supertonic" else {"ready": True}
    if not result["ready"]:
        raise ValueError(result["message"])
    path = str(model_path(args))
    if args.engine == "faster-whisper":
        dll_paths = preload_cuda() if args.device == "cuda" else []
        from faster_whisper import WhisperModel
        return WhisperModel(path, device=args.device,
                            compute_type="int8" if args.device == "cpu" else "float16",
                            local_files_only=True), dll_paths
    if args.engine == "vosk":
        from vosk import Model, SetLogLevel
        SetLogLevel(-1)
        return Model(path), []
    from supertonic import TTS
    return TTS(model=args.model, model_dir=path, auto_download=False), []


def transcribe(args, model, request, audio):
    source = io.BytesIO(audio)
    with wave.open(source, "rb") as recording:
        if recording.getnchannels() != 1 or recording.getsampwidth() != 2 or recording.getframerate() != 16000:
            raise ValueError("Local speech recognition requires 16 kHz mono PCM16 WAV.")
        if recording.getnframes() > 90 * 16000:
            raise ValueError("Recording exceeds 90 seconds.")
        frames = recording.readframes(recording.getnframes())
    if args.engine == "faster-whisper":
        import numpy as np
        samples = np.frombuffer(frames, dtype="<i2").astype(np.float32) / 32768.0
        language = request["language"]
        options = {"beam_size": 5, "vad_filter": True}
        if request.get("live"):
            options.update(beam_size=1, vad_filter=False, condition_on_previous_text=False)
        if request.get("terms"):
            options["hotwords"] = ", ".join(request["terms"])
        segments, _ = model.transcribe(samples, language=None if language == "auto" else language,
                                       **options)
        text = " ".join(segment.text.strip() for segment in segments).strip()
    else:
        from vosk import KaldiRecognizer
        recognizer = KaldiRecognizer(model, 16000)
        parts = []
        for offset in range(0, len(frames), 8000):
            if recognizer.AcceptWaveform(frames[offset:offset + 8000]):
                parts.append(json.loads(recognizer.Result()).get("text", ""))
        parts.append(json.loads(recognizer.FinalResult()).get("text", ""))
        text = " ".join(part for part in parts if part).strip()
    return {"text": text}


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
    model, cuda_dll_paths = load(args)
    for line in sys.stdin.buffer:
        request = json.loads(line)
        size = request["bytes"]
        if not 0 <= size <= 2_900_044:
            raise ValueError("Recording exceeds 90 seconds.")
        audio = sys.stdin.buffer.read(size)
        if len(audio) != size:
            raise ValueError("Incomplete audio from client.")
        try:
            if request["type"] == "warm":
                send({"ready": True})
            elif request["type"] == "transcribe":
                send(transcribe(args, model, request, audio))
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
    parser.add_argument("--engine", required=True, choices=["faster-whisper", "vosk", "supertonic"])
    parser.add_argument("--model", required=True)
    parser.add_argument("--home", required=True)
    parser.add_argument("--device", choices=["cpu", "cuda"], default="cpu")
    parser.add_argument("--voice", default="F1")
    args = parser.parse_args()
    allowed = {"faster-whisper": WHISPER_MODELS, "vosk": VOSK_MODELS, "supertonic": {SUPER_TONIC_MODEL}}[args.engine]
    if args.model not in allowed:
        raise ValueError("Unknown local speech model.")
    if args.action != "prepare":
        os.environ.update(HF_HUB_OFFLINE="1", TRANSFORMERS_OFFLINE="1")
    os.environ["HF_HUB_DISABLE_TELEMETRY"] = "1"
    if args.action == "serve":
        serve(args)
        return None
    return {"check": check, "prepare": prepare}[args.action](args)


if __name__ == "__main__":
    for stream, err_mode in ((sys.stdout, "strict"), (sys.stderr, "replace")):
        if hasattr(stream, "reconfigure"):
            try:
                stream.reconfigure(encoding="utf-8", errors=err_mode)
            except Exception:
                pass
    try:
        result = main()
        if result is not None:
            send(result)
    except Exception as error:
        send({"error": str(error)[:8192]})
        sys.exit(1)
