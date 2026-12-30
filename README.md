
# Dive

### Your Mac. Your voice. Your AI.

Dive is a native, voice-controlled AI assistant for macOS, built in Rust and inspired by OpenAI's Skydive.

It doesn't just answer questions. It sees your screen, controls your Mac, understands your surroundings, and performs tasks through natural conversation.

Powered by Claude or ChatGPT.

---

## Meet Dive

Talk to your Mac as naturally as you would talk to another person.

> "Hey Dive, open Spotify."
>
> "Organize my Downloads folder."
>
> "Show me where that setting is."
>
> "Write an email, but don't send it."
>
> "Remind me in ten minutes."
>
> "Make everything except this window darker."

No complicated commands. No switching between applications. Just ask.

## Features

| Feature | Description |
|---|---|
| Voice Control | Interact naturally using your microphone. |
| Computer Control | Open applications, click, type, scroll, and perform tasks. |
| Screen Understanding | Understand and interact with what's on your screen. |
| Live Vision | Observe your screen or camera when requested. |
| Instant Actions | Execute everyday commands without waiting for an AI model. |
| Live Instructions | Redirect or interrupt Dive while it is working. |
| Memory | Remember your preferences, instructions, and previous conversations. |
| Automation | Schedule reminders, recurring tasks, and conditional actions. |
| Dictation | Speak directly into applications. |
| File Management | Organize, rename, find, convert, and manage files. |
| Screen Overlays | Highlight, draw, recolor, and annotate your screen. |
| Customization | Personalize Dive's appearance and behavior. |

## Designed to Feel Native

Dive lives at the top of your screen.

Its minimal interface stays out of your way, displaying concise, animated responses without interrupting your workflow.

- Live transcription
- Animated responses
- Dedicated AI cursor
- Activity indicators
- Customizable appearance
- Global keyboard shortcuts
- Voice and text interaction

Dive works alongside you rather than replacing your desktop experience.

## Built for Speed

Not every request needs artificial intelligence.

Dive handles straightforward commands directly on your Mac, avoiding unnecessary requests to language models.

For more complex tasks, Dive uses Claude or ChatGPT to understand your intentions and determine the appropriate actions.

Dive can also begin certain simple actions while you're still speaking.

## You Stay in Control

Interrupt Dive whenever you want.

Say:

- "Stop"
- "Wait"
- "Go on"
- "Don't send it"
- "Stop listening"

Dive includes programmatic safeguards for sensitive actions such as sending messages, making payments, and permanently deleting files.

These safeguards are implemented in code rather than relying exclusively on instructions given to the AI. They have limitations and should not be considered a guarantee against unintended actions.

## AI Providers

Choose the AI provider that works for you.

### Claude

Authenticate using Claude Code:

```bash
claude auth login
```

### ChatGPT

Authenticate using Codex:

```bash
codex login
```

Model selection, reasoning effort, and response length can be configured within Dive.

Applicable provider accounts, usage limits, and authentication requirements still apply.

## Installation

Clone the repository:

```bash
git clone https://github.com/T3mplate01/Dive.git
cd Dive
```

Create a local signing certificate:

```bash
scripts/certificate.sh
```

Build and install Dive:

```bash
scripts/package.sh --install
```

Open Dive and configure your preferred AI provider.

Enable the necessary macOS permissions under **Details → Control**.

Depending on which features you use, Dive may require:

- Microphone access
- Screen Recording
- Accessibility access
- Camera access

A source build requires the relevant development tools and dependencies.

## Keyboard Shortcuts

| Shortcut | Action |
|---|---|
| Control + Space | Activate or stop Dive |
| Control + Shift + Space | Open text input |
| Escape twice | Interrupt the current task |
| Command + Q | Quit Dive |

Supported shortcuts can be customized in settings.

## Speech Recognition

Dive uses local speech recognition with two available hearing modes:

- **Fast** — Prioritizes responsiveness.
- **Cohere Transcribe 2** — Prioritizes recognition accuracy.

Dive currently focuses on English voice interaction.

## Privacy and Data

Speech recognition takes place locally on your Mac.

Requests and relevant context may be transmitted to your selected AI provider when needed to complete a task.

Dive stores its local application data in:

```
~/Library/Application Support/Dive/
```

The camera is activated when requested.

Dive also provides controls for conversation retention, microphone behavior, and persistent memory.

Because Dive can interact with your computer, review its permissions and configuration before using it with sensitive information.

## Technology

Dive is built using:

- Rust
- Swift
- Tao
- Wry
- Whisper
- CrispASR
- CoreGraphics
- ScreenCaptureKit
- AVFoundation
- macOS Accessibility APIs
- Model Context Protocol (MCP)

The goal is to combine native computer interaction, responsive speech recognition, and modern AI models in a lightweight desktop experience.

## Contributing

Feedback, bug reports, and contributions are welcome.

If you encounter a problem or have an idea for improving Dive, open an issue on GitHub.

If you'd like to contribute code, fork the repository and submit a pull request.

## Project

Dive is an independently developed project inspired by the possibilities of natural, real-time human-computer interaction.

It is not affiliated with OpenAI or Anthropic.

---

### Your computer should understand you.

**Just Dive.**

If you find Dive interesting, consider giving this repository a star.
