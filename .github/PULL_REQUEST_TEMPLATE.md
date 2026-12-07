## Summary

<!-- Briefly describe what this PR changes and why. -->

## Type of Change

- [ ] Bug fix (`fix`)
- [ ] New feature (`feat`)
- [ ] Performance / build improvement (`perf` / `build` / `ci`)
- [ ] Refactor (`refactor`)
- [ ] Documentation (`docs`)

## Verification Checklist

- [ ] `pwsh -File scripts/check-guardrails.ps1` passes locally
- [ ] `cargo test --workspace` passes locally (including regression tests for this change)
- [ ] All `unsafe` blocks remain isolated in `crates/sling-win/src/` with `// SAFETY:` comments
- [ ] Updated bilingual docs (`docs/*.md` & `docs/*.zh-CN.md`) if architecture or roadmap changed
