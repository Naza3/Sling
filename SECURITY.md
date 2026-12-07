# Security Policy

## Supported Versions

Security fixes are provided for the latest release and the `main` branch.

| Version | Supported |
| --- | --- |
| `main` / latest `0.1.x` | Yes |

---

## Security Architecture & Boundaries

Because Sling interacts with local executables, the Windows Registry, Recycle Bin, UAC elevation, and optional AI endpoints, the following invariants are enforced and tested continuously:

- **Read-Only Binary Inspection**: `sling-portable` inspects only bounded PE header/resource slices and never executes scanned binaries during discovery.
- **Path Traversal & Symlink Defense**: Portable metadata parsers (`appinfo.ini`, `manifest.json`, `.sling.toml`) reject absolute paths, `..` traversal, and symlink escapes.
- **Scoped Portable Deletion**: Moving portable apps to the Recycle Bin (`SHFileOperationW(FO_DELETE, FOF_ALLOWUNDO | FOF_WANTNUKEWARNING)`) is strictly restricted to a single top-level app subdirectory inside an explicitly configured portable root, validates reparse points/junctions, and always prompts with Windows' native confirmation dialog.
- **Encrypted Secrets (DPAPI)**: Optional AI API keys are stored encrypted at rest using Windows DPAPI (`CryptProtectData`) with atomic NTFS file replacement.
- **Privacy-First HTTP Client**: `WinHttpClient` defaults to a loopback-only lock (`127.0.0.1` / `localhost` / `[::1]`), bypasses system proxies for loopback requests, disables HTTP redirects (`WINHTTP_OPTION_REDIRECT_POLICY_NEVER`), and rejects CRLF header injection.
- **Isolated `unsafe` Code**: All `unsafe` Win32/COM calls are confined to `crates/sling-win/src/` with mandatory `// SAFETY:` invariants (`undocumented_unsafe_blocks = "deny"`).

---

## Reporting a Vulnerability

Please **do not** report security vulnerabilities through public GitHub issues.

Instead, report them privately using GitHub's **Security Advisories** ("Report a vulnerability" under the repository's **Security** tab), including:

1. Affected component (`sling-win`, `sling-portable`, `sling-engine`, etc.) and commit/release version.
2. Clear reproduction steps or a minimal proof of concept.
3. Expected security impact.

We will acknowledge receipt promptly, work on a verified fix with regression tests, and coordinate disclosure once a patched release is available.
