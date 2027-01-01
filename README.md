<div align="center">
  <img src="scripts/icon.png" width="100" alt="">
  <h1>Dive</h1>
  <strong>Your Mac. Your voice. Your AI.</strong>
  <p>Open your work apps, find a button or sort a folder. Start with a typed command, without an account or a microphone.</p>
  <p><a href="docs/media/dive.mp4"><strong>Watch Dive in 15 seconds</strong></a> · <a href="#try-dive">Try Dive</a> · <a href="https://github.com/T3mplate01/Dive/releases">Releases</a> · <a href="https://github.com/T3mplate01/Dive/issues/new/choose">Feedback</a></p>
  <a href="docs/media/dive.mp4"><img src="docs/media/cover.jpg" alt="Play the animated Dive overview with music" width="760"></a>
  <p><sub>Animated overview with music · <a href="docs/DEMO.md">Read the feature list</a> · <a href="docs/media/walkthrough.mp4">Watch the 30-second test walkthrough</a></sub></p>
</div>

## Try Dive

**Developer preview for macOS.** A notarized public installer is still pending. [GitHub Releases](https://github.com/T3mplate01/Dive/releases) is the place to check for downloads. You can also [build a preview DMG](CONTRIBUTING.md#build-a-local-preview) with Rust and the macOS 26 SDK.

1. Open Dive. New profiles start in **Local** mode. Existing profiles keep their settings.
2. Type **Open Calculator** or **Hoe laat is het?** Both work without a cloud model.
3. In **Details**, set the apps in your work session. Try **Start my work session** or **Start mijn werksessie**.
4. To try voice, choose English or Nederlands, then click **Speak once**. On-device speech availability varies by Mac and language.

[First-run guide](docs/media/setup.png) · [Local mode](docs/media/local.png) · [Settings screenshot](docs/media/settings.png) · [Compatibility and privacy](docs/PRIVACY.md)

## Two ways to use Dive

| | Local | Assistant |
| --- | --- | --- |
| Best for | Single commands, app routines and reversible file moves | Multi-step tasks, dictation, reminders and screen assistance |
| Voice | One short request in English or Dutch | Continuous English input with optional wake phrase |
| AI | Optional Apple Intelligence text answers on supported Macs | Claude Code or Codex with your own account |
| Context | No Claude or ChatGPT workers. Chat stays in the window. | Prompts, past conversations, files and screen or camera images may reach the provider. |

Switch in **Details → Mode**, then quit and reopen Dive. Assistant needs a provider CLI and sign-in. Continuous voice also needs FFmpeg, whisper.cpp and a speech model. See [setup details](docs/PRIVACY.md).

## Keep control

- **Stop** interrupts a running request. Press **⌘ ⇧ .** in Dive or **Esc twice** in its main window. Completed actions may still need reversing.
- **Sort a folder** moves loose files into subfolders by kind. Check the selected folder before confirming. **Undo file move** uses Dive’s last recorded batch of moves.
- **Microphone → Off** closes Assistant input. **Mute** still listens for an unmute request.
- Dive asks for a separate yes before a detected send, payment, permanent deletion or permission approval. Detection has limits. Review the recipient, amount and affected files yourself.

## Feedback and license

[Report a bug or suggest an improvement](https://github.com/T3mplate01/Dive/issues/new/choose) · [Report a security issue](SECURITY.md) · [Contribute](CONTRIBUTING.md) · [Changelog](CHANGELOG.md)

© 2026–2027 T3mplate01. Dive is free to build and use under the [Dive Free Use License](LICENSE). Redistribution, rebranding and reuse of Dive code or assets in other products require permission. Third-party components retain their own licenses.

Dive is an independent Rust and Swift project. It is unaffiliated with Apple, Anthropic and OpenAI.
