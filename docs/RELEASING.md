# Release checklist

1. Bump the numeric version in Cargo.toml and update Cargo.lock. Move the relevant changelog entries into a dated section.
2. Run the isolated tests in CONTRIBUTING.md. Build on each architecture you intend to ship. Verify startup, permissions, microphone closure, speech-model download/progress/cancellation/retry, switching installed models, file undo, cancellation, provider login and upgrades on clean Macs. Record the OS versions and chips that passed.
3. Review the license and third-party notices for the actual binaries. Set up a Developer ID Application identity and a notarytool keychain profile on the release Mac. Keep signing keys and credentials outside the repository.
4. Set `DIVE_SIGN_ID` to the full Developer ID Application identity and `DIVE_NOTARY_PROFILE` to the profile name. Run `zsh scripts/dmg.sh --release`. A failed submission, staple or Gatekeeper assessment must stop publication.
5. On a clean Mac, download a quarantined copy, verify the checksum and Gatekeeper behavior, then test installation and first launch. Tag the matching commit with a numeric tag such as `v0.1.0`. Attach the release DMG and its SHA-256 file to a GitHub Release. Include prerequisites and known issues. Point the website and README at that verified asset.
6. Enable private security reporting, select GitHub Pages from main /docs, and set repository topics to `macos`, `ai-assistant`, `voice-control`, `rust` and `computer-use`. Verify public links before inviting testers.

The app can check GitHub for a newer version. Installation remains manual. Never put signing secrets in a pull request workflow.

The macOS workflow publishes an ad-hoc signed Apple silicon DMG and checksum under **Artifacts** on successful `main` runs. The preview includes the pinned CrispASR runtime, but not model weights; verify default Medium and optional Light, High and Extra High downloads on a clean compatible Mac. Keep an explicit runtime-free build separate, and do not claim a Windows installer or real hardware parity before testing. The notarized release procedure above is required for a public installer.
