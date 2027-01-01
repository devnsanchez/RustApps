# Code signing policy

RustApps is a Windows x64 application library. Its [source code](https://github.com/devnsanchez/RustApps), [Windows downloads](https://github.com/devnsanchez/RustApps/releases) and [build workflow](.github/workflows/windows-update.yml) are public. The original source is available under the [MIT license](LICENSE). See [third-party notices](THIRD_PARTY.md) and the [privacy policy](PRIVACY.md).

## Status

RustApps currently distributes an unsigned Windows installer. No existing release carries a SignPath Foundation signature. Check the [release notes](https://github.com/devnsanchez/RustApps/releases/latest) and the [installation guide](README.en.md#install-rustapps) before installing. The certificate requirements below apply to the signed release channel.

## People and responsibilities

- **Author and maintainer** — [devnsanchez](https://github.com/devnsanchez) maintains the source, dependencies, packaging scripts and workflow.
- **Reviewer** — [devnsanchez](https://github.com/devnsanchez) reviews proposed contributions before merging them into the release branch.
- **Release approver** — [devnsanchez](https://github.com/devnsanchez) is responsible for manually authorizing each production signing request. RustApps currently has a single maintainer.

Multi-factor authentication is required on the source hosting and signing accounts. Contributors must never commit credentials, private signing keys, application profiles, local logs or customer files.

## Production signing and release

1. Build on a GitHub-hosted Windows runner from a reviewed commit on `main`. Keep source, dependency versions and the build definition available for review. Check all product names and version numbers before signing.
2. Submit only the project's own files. The two embedded components, `rustpilot.exe` and `RustApps-Update.exe`, must be signed before their hashes are compiled into RustApps. Sign `RustApps.exe`, `rustapps-cli.exe` and `self-update.ps1`, then build and sign the final Windows Installer package. The Microsoft WebView2 prerequisite and applications in the catalog are outside the signing scope.
3. For the proposed SignPath integration, the maintainer must review the source revision, build origin, file list and signing request before approval. Do not send local builds to the Foundation for signing.
4. Verify Authenticode, trusted timestamps and the expected publisher certificate. Compare the SHA-256 digest of the draft download with the build output. Scan the MSI and its extracted contents with Microsoft Defender and test the upgrade on an isolated Windows runner. Only publish the exact verified package. Stop if checks are incomplete or a file is flagged.
5. Withdraw affected packages, investigate reports and document corrective action. Versions 1.2.2, 1.2.3, 1.2.4 and 1.2.7 were withdrawn after Defender detections and are blocked in the updater. They are excluded from any signing request.

Installed files on versions 1.2.33 and 1.2.34 were flagged by Microsoft Defender. Their identity has yet to be confirmed. RustApps 1.2.37 blocks both update targets by version and MSI digest. Do not sign or use them as upgrade fixtures. Keep distribution on hold pending investigation. A valid signature authenticates the publisher and does not resolve a malware detection.

The [unsigned 1.2.38 release](https://github.com/devnsanchez/RustApps/releases/tag/windows-26c59d33a358f5ed2f866fe3a52c71db665b138c) was published with separate approval for this MSI after Defender scans and [21 Windows installation and upgrade checks](https://github.com/devnsanchez/RustApps/actions/runs/53174086684). This approval is limited to that file. The scans do not establish the cause of the earlier detections. Upgrading from 1.2.37 requires manual installation of the verified MSI.

For a suspected issue, use [GitHub's private security reporting channel](https://github.com/devnsanchez/RustApps/security/advisories/new) if available. Otherwise, request a private contact through [the repository](https://github.com/devnsanchez/RustApps/issues) without posting sensitive details, private files or credentials.
