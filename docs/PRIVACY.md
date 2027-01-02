# Setup, permissions and privacy

## Compatibility

The main app and Speak once helper target macOS 14 or later. The secondary Apple speech helper and Apple Intelligence answers require macOS 26 or later. Apple Intelligence also needs supported hardware, a supported language and a ready model. The launch preview was built and unit-tested on an Apple silicon Mac running macOS 27.3.1. Older systems, Intel Macs and microphone behavior on a fresh install still need live testing. Windows source builds are experimental; a packaged Windows installer and hands-on hardware validation are not yet available.

## Local

Type a command without signing in. Speak once requests Speech Recognition and Microphone access on demand and records up to six seconds after permission is granted. It requires on-device recognition for the selected language. Some languages or installations may only support typing. Local supports a limited set of phrases. This is not a full Dutch translation of Assistant.

- **Open Notes** or **Open Notities** starts an installed app. Set up to six exact app names in Details for a work session.
- **Where is the Share button?** uses Accessibility to find a uniquely named control in the front window. Try typing at the logo with Control + Shift + Space while the other app is active.
- **Wait 15 seconds** starts an interruptible wait. Press Stop or type **stop**.
- **Sort a folder** moves files as soon as you choose the folder. Test with copies first. Undo applies to the most recent recorded batch, which may be from an earlier session. Files that have changed or disappeared may not be recoverable.
- **Apple Intelligence answers** sends an unmatched request to Apple's on-device model for a text answer only. Local does not start Claude Code, Codex or Dive’s continuous microphone service.

## Assistant

Choose Assistant in Details, quit and reopen Dive. Install the CLI for your provider and sign in using the account controls or run `claude auth login` or `codex login`. Provider terms, costs and usage limits apply. Use demo files and close sensitive windows before trying computer control.

For continuous English voice, install FFmpeg and whisper.cpp, for example with `brew install ffmpeg whisper-cpp`. Put a compatible Whisper model such as `ggml-small.en.bin` in `~/Library/Application Support/Dive/models/`. The Hearing → Speech model control in Assistant mode offers:

| Level | Local speech model | Download |
| --- | --- | --- |
| Light | Cohere Transcribe 2 Nano (Q5_K) | Optional, about 339 MB |
| Medium | Cohere Transcribe 2 (Q5_K) | Default for new voice-enabled Assistant profiles, about 1.52 GB |
| High (experimental) | Musci ASR (Q8_0) | Optional, 2.51 GB |
| Extra High (experimental) | ARK-ASR 3B (Q4_K) | Optional, 3.52 GB |
| Fast fallback | Existing quick recognizers | No Cohere download |

Medium downloads automatically when a new Assistant profile enables voice and the CrispASR runtime is available. Model selections from existing profiles are preserved. Use Download Light or Download Medium to start a download or retry. When it finishes, select the installed level. Cancel download, switch to Fast fallback, or turn the microphone off to stop a download. Cancelling the automatic Medium download selects Fast fallback until you choose Medium again. You can continue typing while a download runs or if one fails. Local mode and typed-only Assistant do not download these models automatically.

Dive downloads fixed GGUF weight files from Hugging Face and verifies their SHA-256 checksums before making them available. This sends a download request to Hugging Face, not microphone audio or transcripts. Speech recognition itself is local. For manual installation, the models folder is `~/Library/Application Support/Dive/models/` on macOS and `%LOCALAPPDATA%\Dive\models` on Windows. The [full model](https://huggingface.co/cstr/cohere-transcribe-2.0-GGUF) and [Nano model](https://huggingface.co/cstr/cohere-transcribe-2.0-nano-GGUF) are Apache 2.0 licensed. The optional [Musci-ASR](https://huggingface.co/cstr/musci-asr-qwen-1019-GGUF) and [ARK-ASR](https://huggingface.co/cstr/ark-asr-3b-GGUF) GGUF conversions follow their Apache 2.0 base model licenses.

The macOS preview includes the pinned CrispASR runtime. Windows source builds need a compatible `crispasr.exe` alongside Dive; the app reports when that prerequisite is missing. A runtime is not downloaded or installed automatically. The provider CLI and Whisper/FFmpeg prerequisites are separate. High and Extra High are explicitly experimental, can consume more memory and may be slower or less accurate. The existing quick recognizers remain the fallback on a runtime failure or timeout.

For development, the ignored `engine::tests::listen_bench` test can replay identical 16 kHz mono WAV clips with `DIVE_HEARING=fast`, `nano`, `cohere`, `musci`, or `ark` and `DIVE_CLIPS` set to a newline-separated list of clip paths. Keep the same hardware, audio, language and reference transcripts for each model, warm the recognizers first, and compare the emitted HEARD results (transcription and post-speech milliseconds). Record exact-command accuracy, word error rate, median and 95th-percentile latency and peak device memory. Before promoting a heavier experimental level as an accuracy upgrade, require at least a two-percentage-point lower WER against Medium on the same Dive command set, with no material latency regression; test the actual target GPU before claiming hardware performance.

| Access | What it enables |
| --- | --- |
| Microphone | Continuous audio input in Assistant when enabled. Mute keeps wake detection active. Off closes input. |
| Screen Recording | Screenshots and streams of visible apps, including during tasks. Screen context can go to the provider. |
| Accessibility | Reading UI labels, pointing at controls and, in Assistant, clicking and typing. |
| Camera | Looking at what you show Dive when requested. Images can go to the provider. |
| Automation | Sending Apple events to other apps. |

Use **Details → Control** to review access and **System Settings → Privacy & Security** to revoke it. An app restart may be needed. Private-app masking is a precaution. Keep sensitive content out of view. The indicators show activity, not a complete audit of network traffic. Assistant can use shell commands, web tools and other apps. Its confirmation checks recognize particular actions and cannot guarantee that every sensitive operation is detected.

## Data on disk

Dive stores settings, activity logs, reports, file move records and Assistant conversation history under `~/Library/Application Support/Dive/`. Paths, prompts, tool output and account context can be sensitive. Local chat is not added to Assistant conversation history. Switching modes does not delete older files. Use the retention settings or **Forget our conversations** for Assistant history. This does not erase every local log, move record or provider copy.

Update checks are manual by default. Enabling checks on launch contacts GitHub for the latest release tag. The app does not download or install executables automatically. Speech weight downloads are separate from app updates. Reports stay on your Mac unless you share them.
