<div align="center">
  <img src="scripts/icon.png" width="96" alt="">
  <h1>Dive</h1>
  <p><strong>A voice and text assistant for your computer.</strong></p>
  <p>Open your work apps, find a button or sort a folder. Start with a typed command in English or Dutch.</p>
  <p><a href="#install-on-macos"><strong>Install on macOS</strong></a> · <a href="docs/PRIVACY.md">Setup and privacy</a> · <a href="CONTRIBUTING.md">Feedback and contributions</a></p>
</div>

## Install on macOS

**Apple silicon developer preview.** The app targets macOS 14 or later. First launch on older versions of macOS still needs testing.

1. Sign in to GitHub and open the [macOS builds for main](https://github.com/T3mplate01/Dive/actions/workflows/macos.yml?query=branch%3Amain+is%3Asuccess). Open the latest successful run and download **Dive-macOS-Preview-arm64** under **Artifacts**.
2. Unzip the download, open the DMG and drag **Dive** to **Applications**.
3. Open Dive and type **Open Calculator** or **Hoe laat is het?** Local mode works without an account or microphone.

The preview is ad-hoc signed and includes the local CrispASR runtime for Assistant speech. If Gatekeeper blocks it, the artifact has expired or you need an Intel build, [build Dive locally](CONTRIBUTING.md#build-a-local-preview). Check [GitHub Releases](https://github.com/T3mplate01/Dive/releases) for a notarized installer.

<div align="center">
  <img src="docs/media/local.png" width="760" alt="Dive in Local mode with examples of commands you can type">
  <p><sub>Interface preview with sample data · <a href="docs/media/setup.png">First launch</a> · <a href="docs/media/settings.png">Settings</a></sub></p>
</div>

## Choose how Dive works

| | Local | Assistant |
| --- | --- | --- |
| Best for | Single commands, app routines and reversible file moves | Multi-step tasks, dictation, reminders and screen assistance |
| Voice | One short request in English or Dutch, where supported | Continuous English input with an optional wake phrase |
| AI | Optional Apple Intelligence text answers on supported Macs | Claude Code or Codex with your own account |
| Context | Chat stays in the window | Prompts, past conversations, files and screen or camera images may reach the provider |

New profiles start in **Local**. To switch, choose **Details → Mode**, then quit and reopen Dive. Assistant mode needs a provider CLI and sign-in.

For continuous voice, open **Details → Hearing**. New Assistant voice profiles use **Medium** (Cohere Transcribe 2, about 1.52 GB), downloaded automatically when voice is enabled. Choose **Light** (Cohere Nano, about 339 MB) for a smaller optional download, or **Fast fallback** to use the existing recognizers. Downloads are verified and speech recognition runs on-device. High (Musci ASR Q8_0, 2.51 GB) and Extra High (ARK-ASR 3B Q4_K, 3.52 GB) are optional experimental downloads. They need substantially more compute; neither is proven better than Medium for Dive. In a GitHub-hosted M1 virtual-machine test, Musci's median was 50.5 seconds per synthetic command versus Medium's 2.5 seconds. ARK also exceeded the interactive budget. A timed-out experimental model falls back to Fast rather than restarting repeatedly; select it again to retry on faster hardware. Local mode and typed-only Assistant don't download these weights automatically. See [setup and privacy](docs/PRIVACY.md) for the other voice dependencies and permission details.

**Windows:** Experimental source and CI build support is available, but a packaged installer and hands-on microphone/performance verification are not yet available. See [Contributing](CONTRIBUTING.md) to build from source.

## Try a command

| Command | What it does |
| --- | --- |
| **Start my work session** | Opens the apps you chose in **Details** |
| **Where is the Share button?** | Points to a named control in the front window with Accessibility access |
| **Sort a folder** | Moves loose files into subfolders by kind. **Undo file move** uses the most recent recorded batch |

Use **Stop**, **⌘ ⇧ .** or **Esc twice** in the main window to interrupt a request. In Assistant mode, **Microphone → Off** closes input. **Mute** still listens for an unmute request. Review recipients, amounts and affected files before confirming a sensitive action.

## Project links

[Changelog](CHANGELOG.md) · [Contributing](CONTRIBUTING.md) · [Security reports](SECURITY.md) · [Dive Free Use License](LICENSE)

Dive is an independent Rust and Swift project. It is unaffiliated with Apple, Anthropic and OpenAI. © 2026–2027 T3mplate01.
