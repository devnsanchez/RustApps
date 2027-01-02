# <img src="assets/suite/rustapps.png" width="40" height="40" alt="" align="absmiddle"> RustApps

[Français](README.md) · [Official site](https://devnsanchez.github.io/RustApps/en/#RustApps) · [Discussions](https://github.com/devnsanchez/RustApps/discussions) · [Report a bug](https://github.com/devnsanchez/RustApps/issues/new?template=bug.md) · [Contribute](CONTRIBUTING.md)

RustApps brings ten Windows apps into one library. See which ones are installed, find a running session and check for updates.

> **Microsoft Defender notice** — Defender reported installed files on versions 1.2.33 and 1.2.34. If a security alert appears or a component is missing, stop the update, keep protection enabled and leave quarantined files in place. [Read the incident guidance in French](docs/INSTALLATION.md#alerte-microsoft-defender).

> **Windows x64** · [Release notes and installers](https://github.com/devnsanchez/RustApps/releases/latest)
>
> The installer described in the French guide is unsigned. Check the release notes and SHA-256 checksum before running it. A matching checksum alone does not establish publisher identity. If Windows warns you, stop and keep protection enabled.

![Sample library with six apps installed and three running. The other three have an Install button.](docs/apercus/bibliotheque.png)

## Install RustApps

If you use 1.2.39 or earlier, run the [official 1.2.41 MSI](https://github.com/devnsanchez/RustApps/releases/tag/windows-c858f382c0c3d77ec6f25da62cf227fe5162445f) once. The previous updater can reject its own temporary copy. Your profile is preserved.

Starting with 1.2.40, interrupted downloads can resume. Windows installers run one at a time. If progress reporting stops, select **Actualiser le suivi** to check it again without restarting the installation.

1. On the [official release page](https://github.com/devnsanchez/RustApps/releases/latest), find the Windows x64 MSI under **Assets**. Check the release notes for upgrade instructions.
2. Before opening the installer, run `Get-FileHash -Algorithm SHA256 -LiteralPath 'path-to-your-downloaded-msi'` in PowerShell, replacing the example path with the file you saved. Compare all 64 characters with the published SHA-256 digest. Stop if the digest is missing, differs or Windows raises an alert. If the updater reports an earlier detection in the installation folder, check Windows Security’s protection history before proceeding.
3. Once all checks pass and any security alerts are resolved, finish active operations and exit RustApps normally. Run the verified MSI under the same Windows account and open RustApps from the Start menu. Review the [two demos](https://devnsanchez.github.io/RustApps/en/#demos) to find installed apps and check for updates.

## Close an app or create a shortcut

Choose **Arrêter** on a running app and confirm after saving your work. RustPilot checks the session and requests a normal exit. Finish captures and close RustRecord from its notification area icon.

Open **… → Raccourcis Windows** to create a desktop shortcut. For taskbar or Start pins, right-click the selected shortcut in File Explorer and choose the matching Windows command. The Start option also adds a shortcut to the list of programs. The same choices appear in the advanced details view for supported apps.

## Choose when updates run

In 1.2.41, open an app’s **…** menu. **Sur demande** keeps updates manual. Choose **À ma fermeture** to start a download yourself and install after you exit the client. **Automatique** also checks for eligible updates when RustApps starts and waits for you to quit the client. Discord, Steam and Spotify updates are separate actions.

Use **Sélectionner** to combine new installs and updates. You can pause a transfer, limit its speed and retry network failures. For missing files, see the [repair and recovery guide in French](docs/MISES-A-JOUR.md).

## Read the update queue

RustApps starts RustPilot in the background to check which apps are running. If a component is missing, you can still browse the library. RustApps checks again when you return to **Mes applications** and every 30 seconds while the page is visible.

If Windows explicitly reports an antivirus block, RustApps suspends calls to RustPilot until RustApps exits completely. Leave flagged files in quarantine and follow the [Defender guidance](docs/INSTALLATION.md#alerte-microsoft-defender) before trying again.

1. In **Mes applications** (My apps), choose **Ouvertes** (Open) to see which sessions are running.
2. Select **Vérifier les mises à jour** (Check for updates). Checking the catalogue alone leaves your software unchanged.
3. Review each proposed update. An active transfer can delay an update. Let it finish before closing the app.

Use RustApps 1.2.39 or later to update to **RustFlix 1.7.3**. If you have 1.2.37 or 1.2.38, follow the [manual MSI instructions](#install-rustapps) and stop if Windows reports an alert. Finish playback in RustFlix before updating it, even when using the mini player.

Starting with **RustApps 1.2.39**, a [signed release catalogue](docs/approvals-v1/README.md) lets the nine apps receive routine updates independently. After upgrading RustApps, select **Mes applications → Vérifier les mises à jour** to check for updates.

Since version 1.2.37, choosing **Mettre à jour** or **Tout mettre à jour** checks each selected app against its latest stable GitHub release. If the offer or the installed file changed, review the new offer and confirm again. Other updates can continue.

![Sample queue with RustFlix downloading, RustSteam waiting for a transfer and RustChrome showing a connection error](docs/apercus/mises-a-jour.png)

In this example, **En attente** means RustSteam is waiting. **Échec** means the RustChrome check or update failed. Check the connection before retrying.

## Requirements and limits

[RustRecord 0.4.1](https://github.com/devnsanchez/RustRecord#readme) records video, keeps up to five minutes of instant replay and resumes replay after temporary interruptions. Install FFmpeg and FFprobe separately and make both commands available on the Windows PATH. Finish recording and quit RustRecord from the system tray before updating it.

The library uses Microsoft Edge WebView2. If you already use the library, update RustApps first, then check the other apps. Older versions of RustPilot may reject newer installer formats. For RustCord, RustSteam and RustIfy, see each project’s guide for service restrictions. The [installation guide in French](docs/INSTALLATION.md) covers manual upgrades and file checks.

## Give feedback without installing

In the [sample queue](docs/apercus/mises-a-jour.png), how can you tell a delayed update from a failed one? [Share your answer in RustApps Discussions](https://github.com/devnsanchez/RustApps/discussions) and mention **RustApps**. English and French are both welcome.

Check the version in the release notes before testing an upgrade. For a code change, see the [build instructions in French](README.md#recompiler-et-tester) and the [contribution guide](CONTRIBUTING.md).

[Privacy](PRIVACY.md) · [Report a security issue privately](SECURITY.md) · [License](LICENSE)
