# Working on Dive

If GitHub Issues is enabled, start with a [bug report or idea](https://github.com/T3mplate01/Dive/issues/new/choose). If Issues is disabled, use an existing maintainer-provided feedback channel. For a focused patch, fork on GitHub, create a branch, and open a pull request against main. Read the [license](LICENSE) first. Only submit work you have permission to contribute. By submitting a patch you permit the maintainer to use, modify and distribute it as part of Dive.

## Build a local preview

Use a Mac with a recent stable Rust toolchain, Git and the macOS 26 SDK (Swift 6.2 or newer). `xcrun --show-sdk-version` shows the installed SDK. Install the latest compatible Xcode or Command Line Tools if needed.

```sh
git clone --depth 1 https://github.com/T3mplate01/Dive.git
cd Dive
zsh scripts/package.sh
open dist/Dive.app
```

This builds and opens an ad-hoc signed app in `dist/`. To install it, drag **Dive.app** into **Applications**. Quit any open copy of Dive first. The main app targets macOS 14. The secondary Apple speech helper requires macOS 26.

To build a DMG and checksum, run `zsh scripts/dmg.sh --preview` in the same checkout. Preview DMGs include the pinned CrispASR runtime by default. Building it requires CMake and network access. Set `DIVE_COHERE=0` for an explicitly speech-runtime-free development build. See the [release checklist](docs/RELEASING.md) for signing and notarization.

## Windows source build (experimental)

Use a Windows machine with a recent stable Rust toolchain, Git and the WebView2 runtime. From the checkout, run `cargo build --release --locked` and launch `target\release\dive.exe`. Continuous voice requires FFmpeg, compatible Whisper tools and weights; Cohere requires a compatible `crispasr.exe` alongside Dive. There is not yet a packaged Windows installer. Windows CI validates builds and unit tests, not actual microphone performance.

## Test without using your desktop

Install FFmpeg if you plan to run the media tests.

```sh
(
  export DIVE_DIR="$(mktemp -d /tmp/dive-tests.XXXXXX)"
  export DIVE_DRY_RUN=1
  cargo test --locked
)
```

Keep **both** variables together. The dry-run flag alone does not isolate the installed app's communication socket. Use temporary files for file tests. Dry-run mode does not virtualize the filesystem. Keep ignored tests separate. Some require models, provider accounts or a live Mac. The scripts in `scripts/test/` include desktop automation. Read each script before using it.

For UI work, check the guide at 760 × 560 and 1100 × 760. For local commands, test an unknown phrase, cancellation, Dutch input and a repeat request. For changes to sensitive actions, include a refusal and a stale or repeated confirmation in the tests.

To run the local model smoke benchmark, use the [manual GitHub Actions workflow](https://github.com/T3mplate01/Dive/actions/workflows/speech-model-smoke.yml) or the script in `scripts/test/speech-model-smoke.py`. The synthetic English clips are intended as a repeatable smoke test, not a substitute for live microphone, human speech, or GPU testing.

The [UI smoke workflow](https://github.com/T3mplate01/Dive/actions/workflows/ui-smoke.yml) uses the actual embedded HTML, Chromium and a mocked IPC backend. It exercises chat, compact layout, settings navigation, model download controls, onboarding, reduced motion and the floating surfaces without running desktop actions. Each run publishes sample-data screenshots. Native WebView and physical microphone validation remain separate.
