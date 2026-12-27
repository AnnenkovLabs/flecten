# Voice Input

Clicking the microphone button in the composer records up to 90 seconds of speech. Clicking again stops capture and inserts the transcribed text into the composer draft without auto-sending. Pressing `Escape` or **Cancel** aborts capture and transcription immediately. A recording goes on when the chat starts working by itself. Its words reach the draft as usual. A recording with no sound above -50 dBFS is not sent for recognition.

Both modes send 16 kHz mono WAV, so a provider needs no WebM support.

## Recognition Modes

Configure under **Settings > General > Voice Input > Speech Recognition**:

| Mode | What it needs | Where speech is processed |
| --- | --- | --- |
| Via provider | A provider with an `/audio/transcriptions` endpoint, or a ChatGPT sign-in | Remote server of the selected `voice.provider` |
| On this computer | One download of a model, 0.5 to 2.4 GB | This computer, offline |

## Speech Recognition on This Computer

1. Choose **On this computer** and click **Pick a model**. Flecten downloads the recognition engine, [transcribe.cpp](https://github.com/handy-computer/transcribe.cpp) 0.6.0 (2 to 23 MB depending on the system), which reports the graphics card and its memory. Python is not needed.
2. Flecten marks one model as recommended. Click **Download** next to it, or next to any other that fits, then **Save**. A canceled or interrupted download continues from the same place.

### Models

Errors are the share of wrong words on the public FLEURS recordings (wrong characters for Japanese), measured by transcribe.cpp on the same files Flecten downloads. **Live talk** is the share on private conversations in English from the [Open ASR Leaderboard](https://hf-audio-open-asr-leaderboard.hf.space/), December 2026. Lower is better; `no` means the model does not know the language.

| Model | Size | Languages | English | Russian | Ukrainian | Spanish | Japanese | Live talk | License |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| [NVIDIA Parakeet Ultra](https://huggingface.co/moondream/parakeet-ultra) | 740 MB | 25 | 4.3 | 5.6 | 5.7 | 3.1 | no | 13.0 | CC-BY-4.0 |
| [Cohere Transcribe 2 Nano](https://huggingface.co/CohereLabs/cohere-transcribe-2.0-nano) | 528 MB | 14 | 4.0 | no | no | 3.3 | 4.6 | 12.3 | Apache-2.0 |
| [Cohere Transcribe 2](https://huggingface.co/CohereLabs/cohere-transcribe-2.0) | 2.4 GB | 14 | 3.3 | no | no | 2.9 | 3.1 | 11.6 | Apache-2.0 |
| [Qwen3-ASR 1.7B](https://huggingface.co/Qwen/Qwen3-ASR-1.7B) | 2.2 GB | 30 | 3.2 | 6.2 | no | 3.3 | 5.3 | 12.3 | Apache-2.0 |
| [Whisper Large v3](https://huggingface.co/openai/whisper-large-v3) | 1.7 GB | 100 | 4.0 | 5.0 | 6.3 | 2.7 | 4.8 | 15.7 | Apache-2.0 |

All of them are full multilingual models. Versions distilled or tuned for a single language are left out on purpose: they lose slang and words borrowed from other languages. Parakeet Ultra is NVIDIA's Parakeet TDT 0.6B v3 trained further by Moondream.

### How the Recommendation Works

- **Languages.** With **Speech language** set to **Auto**, Flecten reads the languages of the system and of the keyboard layouts. If you choose one language, only that one counts.
- **Computer.** Models that do not fit in memory are left out, and models that answer slowly on this computer are used only when no faster one knows the languages.
- **Quality.** Of the models that know the most of your languages, the one with the lowest sum of errors in them and in live talk wins. Within 0.3 points the faster one wins.

Keyboard layouts are read from Hyprland, GNOME, KDE Plasma and X11 on Linux, from the language list on Windows, and from the input sources on macOS. If they cannot be read, the system languages are used.

With **Auto**, a computer with one language passes it to the model; with several, the model hears the language itself, so you can switch languages between recordings.

### Speed

Models run on the graphics card through Vulkan (Linux, Windows) or Metal (Apple silicon). Without a card that holds the model, or when it fails because a game took its memory, they run on the processor. The first run on a graphics card can take a minute or more while the driver prepares it, so Flecten does this right after the download; a driver update can make it happen once more. The model is loaded when you press the microphone button and leaves memory after the recording is transcribed.

### Words While You Talk

The words appear in gray at the caret while you talk. The model recognizes the last seconds again and again, so they may change until you stop; then the whole recording is recognized once more and the final text replaces them. This works with every model that Flecten does not mark as slow on this computer, and needs no second download. It is not available through a provider, where every pass would be a paid request.

Audio never leaves the computer in this mode, and an error is shown instead of falling back to a cloud API.

## Spoken Answers

Off by default. **Settings > General > Spoken answers** turns them on for conversations in the VR headset: on this computer or through a provider.

- **On this computer.** Supertonic 3 speaks on the processor. **Download** creates an isolated Python environment and downloads the engine with its voices, about 400 MB; it needs Python `3.9+` with `venv` and `pip`, reachable as `python3` (`python` on Windows). Another executable goes to `voice.speech.python` in the config file. After that no text leaves the computer.
- **Via provider.** The text goes to `/audio/speech` of the selected OpenAI-compatible provider; the default model is `tts-1`. A ChatGPT sign-in has no speech synthesis.

The model stays loaded for ten minutes after the last answer. `voice.warm` loads both local models before a conversation starts.

## Cache Layout and Cleanup

The engine and the models are shared across workspaces:

- **Linux**: `$XDG_CACHE_HOME/flecten/voice` or `~/.cache/flecten/voice`
- **macOS**: `~/Library/Caches/flecten/voice`
- **Windows**: `%LOCALAPPDATA%/flecten/voice`

The engine lives in `runtimes/transcribe-0.6.0` and the models in `models/transcribe`; spoken answers use `runtimes/supertonic` and `models/supertonic`. No recordings are ever written here; `FLECTEN_VOICE_HOME` overrides the folder in tests. Quit Flecten before deleting a model.

Before 0.2.12 this mode used Python with `faster-whisper` or `Vosk`. Flecten no longer uses `runtimes/faster-whisper`, `runtimes/vosk`, `models/faster-whisper` and `models/vosk` and does not delete them; you can. After the update choose a model once in the settings.

## Live Engine Smoke Tests

Standard test runs never download the engine or models. With a populated folder and a mono 16 kHz PCM16 recording, this test plays the recording into the microphone of the window, runs the real engine and checks the text in the composer:

```bash
FLECTEN_VOICE_HOME=/path/to/voice \
FLECTEN_VOICE_SMOKE_AUDIO=/path/to/speech.wav \
node node_modules/@playwright/test/cli.js test tests/e2e/local-voice.spec.ts
```
