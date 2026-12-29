# Code signing policy

RustApps is a Windows x64 application library. Its [source code](https://github.com/devnsanchez/RustApps), [Windows downloads](https://github.com/devnsanchez/RustApps/releases) and [build workflow](.github/workflows/windows-update.yml) are public. The original source is available under the [MIT license](LICENSE). See [third-party notices](THIRD_PARTY.md) and the [privacy policy](PRIVACY.md).

## Status

RustApps is preparing an application to the SignPath Foundation program. No existing release carries a SignPath Foundation signature. The repository blocks production packaging without a configured publisher certificate. The proposed attribution, applicable only to future releases signed under the program, is “Free code signing provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).”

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

For a suspected issue, use [GitHub's private security reporting channel](https://github.com/devnsanchez/RustApps/security/advisories/new) if available. Otherwise, request a private contact through [the repository](https://github.com/devnsanchez/RustApps/issues) without posting sensitive details, private files or credentials.
