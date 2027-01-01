# Setup, permissions and privacy

## Compatibility

The main app and Speak once helper target macOS 14 or later. The secondary Apple speech helper and Apple Intelligence answers require macOS 26 or later. Apple Intelligence also needs supported hardware, a supported language and a ready model. The launch preview was built and unit-tested on an Apple silicon Mac running macOS 27.3.1. Older systems, Intel Macs and microphone behavior on a fresh install still need live testing.

## Local

Type a command without signing in. Speak once requests Speech Recognition and Microphone access on demand and records up to six seconds after permission is granted. It requires on-device recognition for the selected language. Some languages or installations may only support typing. Local supports a limited set of phrases. This is not a full Dutch translation of Assistant.

- **Open Notes** or **Open Notities** starts an installed app. Set up to six exact app names in Details for a work session.
- **Where is the Share button?** uses Accessibility to find a uniquely named control in the front window. Try typing at the logo with Control + Shift + Space while the other app is active.
- **Wait 15 seconds** starts an interruptible wait. Press Stop or type **stop**.
- **Sort a folder** moves files as soon as you choose the folder. Test with copies first. Undo applies to the most recent recorded batch, which may be from an earlier session. Files that have changed or disappeared may not be recoverable.
- **Apple Intelligence answers** sends an unmatched request to Apple's on-device model for a text answer only. Local does not start Claude Code, Codex or Dive’s continuous microphone service.

## Assistant

Choose Assistant in Details, quit and reopen Dive. Install the CLI for your provider and sign in using the account controls or run `claude auth login` or `codex login`. Provider terms, costs and usage limits apply. Use demo files and close sensitive windows before trying computer control.

For continuous English voice, install FFmpeg and whisper.cpp, for example with `brew install ffmpeg whisper-cpp`. Put a compatible Whisper model such as `ggml-small.en.bin` in `~/Library/Application Support/Dive/models/`. Optional Cohere mode needs a build with CrispASR and `cohere-transcribe-2-q5_k.gguf` in the same folder. Models and provider tools are separate downloads. Start with typing if they are missing.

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

Update checks are manual by default. Enabling checks on launch contacts GitHub for the latest release tag. The app does not download or install executables automatically. Reports stay on your Mac unless you share them.
