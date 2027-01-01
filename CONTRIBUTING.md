# Working on Dive

Start with a [bug report or idea](https://github.com/T3mplate01/Dive/issues/new/choose). For a focused patch, fork on GitHub, create a branch, and open a pull request against main. Read the [license](LICENSE) first. Only submit work you have permission to contribute. By submitting a patch you permit the maintainer to use, modify and distribute it as part of Dive.

## Build a local preview

Use a Mac with a recent stable Rust toolchain, the macOS 26 SDK or newer, Swift 6.2 or newer and FFmpeg for the media tests. The main executable targets macOS 14. The secondary SpeechAnalyzer helper targets macOS 26.

```sh
git clone --branch launch-preview https://github.com/T3mplate01/Dive.git
cd Dive
DIVE_COHERE=0 zsh scripts/dmg.sh --preview
```

Open the DMG in `dist/` or run the built `dist/Dive.app`. A preview is ad-hoc signed. Use your own trusted build for testing. Do not distribute preview images as official releases. Optional Cohere support requires CMake and a network connection to build the pinned CrispASR source. Omit `DIVE_COHERE=0` to include it.

## Test without using your desktop

```sh
(
  export DIVE_DIR="$(mktemp -d /tmp/dive-tests.XXXXXX)"
  export DIVE_DRY_RUN=1
  cargo test --locked
)
```

Keep **both** variables together. The dry-run flag alone does not isolate the installed app's communication socket. Use temporary files for file tests. Dry-run mode does not virtualize the filesystem. Keep ignored tests separate. Some require models, provider accounts or a live Mac. The scripts in `scripts/test/` include desktop automation. Read each script before using it.

For UI work, check the guide at 760 × 560 and 1100 × 760. For local commands, test an unknown phrase, cancellation, Dutch input and a repeat request. For changes to sensitive actions, include a refusal and a stale or repeated confirmation in the tests.
