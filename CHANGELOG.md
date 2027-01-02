# Changelog

## Unreleased

- New profiles start in Local mode with a three-step guide. Existing profiles keep Assistant mode unless the user chooses Local.
- Added one-request on-device speech in English and Dutch, configurable app groups, local screen hints, file sorting and undo controls, and optional Apple Intelligence text answers.
- Added indicators for screen feeds, provider submissions and actions. Recognized sensitive actions require a separate confirmation. Removed automatic approval of microphone prompts.
- Added optional GitHub release checks, an ad-hoc-signed Apple silicon preview DMG with checksum in successful main CI builds, and a Developer ID signing and notarization path.
- Added a recorded walkthrough, project-site source, Mac CI, contribution and security reporting instructions, and issue templates.
- Added the local speech-model effort picker: Light (Cohere Transcribe 2 Nano), Medium (Cohere Transcribe 2), and the existing Fast fallback.
- Added optional downloadable High (Musci ASR Q8_0) and Extra High (ARK-ASR 3B Q4_K) experimental models, using pinned weight revisions, checksum verification and the existing local runtime. They are heavier, not proven accuracy upgrades; failed or timed-out experimental models fall back without repeated restarts.
- Added selectable, integrity-checked model downloads with progress, retry and cancellation. New voice-enabled Assistant profiles default to Medium; Local mode and existing model choices are preserved.
- Included the pinned CrispASR runtime in standard macOS preview builds. Runtime and model weights are separate; weights download on the device when needed.
- Added experimental Windows source/build support and cross-platform regression coverage. Restored regular Windows CI for branch changes and pull requests.
- Fixed standalone “why” requests taking an extra-long voice pause; added regression tests.
- Added a reusable local speech smoke benchmark. Nano and the full model produced identical transcripts on 30 synthetic English commands on an Apple silicon virtual runner; Nano had 2.85× faster median warmed transcription. Real microphone and Windows hardware performance still need testing.

- Redesigned the main window, conversation, quick actions, settings, setup dialogs, floating controls and browser chrome with a cohesive palette and responsive motion. Added settings section navigation and reduced-motion behavior while preserving existing actions and Classic mode.
- Added a browser-based UI smoke workflow with mock IPC, compact-window tests and preview screenshots.
