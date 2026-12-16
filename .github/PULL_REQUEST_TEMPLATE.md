## Summary

<!-- Describe what this PR changes and why. -->

## Type of Change

- [ ] Bug fix
- [ ] New feature / diagnostic rule
- [ ] Game graphics settings profile (`config/game_settings_db.json`)
- [ ] Documentation / CI improvement

## Verification Checklist

- [ ] `cargo fmt --all -- --check` passed
- [ ] `cargo clippy --workspace --exclude framemd-launcher --all-targets -- -D warnings` passed
- [ ] `cargo test --workspace --exclude framemd-launcher` passed (including doc/threshold sync)
- [ ] `cd app && npm run check && npm run build` passed
- [ ] Zero forbidden PE imports (`ReadProcessMemory`, `SetWindowsHookEx`, `WinRing0`, etc.)
- [ ] Zero PII / local paths / binary artifacts staged
