# Installer et mettre à niveau RustApps

## Utiliser le paquet Windows

Ouvrez **RustApps-1.2.9-x64.msi** sous votre session Windows 64 bits. Lancez ensuite **RustApps** depuis le menu Démarrer. Les deux exécutables sont placés dans `%LOCALAPPDATA%\Programs\RustApps`. L’interface utilise le runtime Microsoft Edge WebView2, installé à la première ouverture si nécessaire avec le programme Microsoft signé. Une connexion internet est requise. Le paquet ne contient aucun dépôt personnel, identifiant, profil ni configuration Codex.

La commande de l’interface en ligne de commande est `%LOCALAPPDATA%\Programs\RustApps\rustapps-cli.exe`. Le MSI ne modifie ni le PATH ni un pilote RustPilot existant.

Pour désinstaller, fermez RustApps et ses processus CLI normalement, puis passez par **Paramètres → Applications → Applications installées → RustApps → Désinstaller**. Le MSI supprime ses propres fichiers et le raccourci. Il laisse les données utilisateur de `%LOCALAPPDATA%\RustApps`, y compris la base SQLite, ainsi que les applications gérées. Si une tâche de vérification périodique a été activée, désactivez-la dans les paramètres avant la désinstallation.

## Vérifier et appliquer une mise à jour de RustApps

Dans la bibliothèque, choisissez **Mettre à jour** sur la carte de RustApps pour utiliser RustPilot. Le MSI inclut RustPilot, les catalogues et l’assistant autonome. Aucun environnement de développement requis. La procédure manuelle ci-dessous reste disponible avec un MSI vérifié.

L’utilitaire indépendant `self-update.ps1` est installé à côté de RustApps. Obtenez le nouveau MSI et son empreinte SHA-256 de référence par un canal de confiance distinct. Le fichier adjacent `.sha256` permet de détecter une erreur de transfert. Il ne prouve pas l’identité de l’éditeur si le paquet et le fichier de contrôle proviennent tous deux d’une source compromise.

Dans PowerShell, rendez-vous dans le dossier contenant le nouveau MSI. Remplacez le nom d’exemple et saisissez l’empreinte à la demande.

```powershell
$outil = Join-Path $env:LOCALAPPDATA 'Programs\RustApps\self-update.ps1'
$paquet = '.\RustApps-1.2.9-x64.msi'
$empreinte = Read-Host "Empreinte SHA-256 de référence"
& $outil -Package $paquet -Sha256 $empreinte
```

Cette première commande affiche les versions installée et proposée ainsi que le nombre de processus actifs. Elle valide l’empreinte, la famille MSI et la progression de version sans modifier l’installation.

Fermez normalement la fenêtre de RustApps et les sessions CLI ou MCP RustApps. Puis exécutez la commande suivante et confirmez la mise à niveau.

```powershell
& $outil -Package $paquet -Sha256 $empreinte -Apply
```

L’utilitaire refuse de poursuivre si un processus RustApps ou rustapps-cli est actif. Il laisse Windows Installer remplacer l’ancienne version, sans redémarrage forcé, puis contrôle la version enregistrée. Un redémarrage éventuellement requis est indiqué dans le résultat. Ce mécanisme porte sur le MSI installé. Il ne remplace jamais une copie portable en cours d’exécution. Aucune adresse de distribution publique ni signature d’éditeur n’est incorporée à cette version. Si la politique PowerShell locale bloque le script, utilisez le MSI vérifié directement après fermeture de l’application.

## En cas d’interruption

Le panneau de mise à jour et le suivi d’un lot indiquent le produit, le code de l’installateur et la marche à suivre. L’assistant écarte les versions 7.1.5 et 7.1.6 de RustCord qui échouent à cause d’un conflit entre deux bibliothèques System.dll. Recherchez la version 7.1.7 ou une version plus récente.

Quand Windows Installer est occupé (1618), l’assistant réessaie après 2, 5 et 10 secondes. Il vérifie de nouveau le paquet, l’inscription Windows, la copie locale et l’absence de session active. Si Windows demande un redémarrage (3010), l’assistant contrôle la version et les fichiers avant de confirmer l’installation. Il ne redémarre jamais le PC.

## Vérifier la distribution

La fabrication Windows prépare un brouillon. Une compilation réussie ne suffit pas pour publier. Les versions 1.2.2, 1.2.3 et 1.2.4 ont été retirées après des détections Microsoft Defender. La version 1.2.7 et son MSI sont également bloqués par les nouveaux contrôles après une mise en quarantaine de RustApps.exe. Ne restaurez pas leur exécutable et ne créez pas d’exclusion antivirus. Si Windows a conservé l’inscription MSI sans le programme, installez une version vérifiée strictement supérieure. Les profils et les applications gérées restent en place.

1. Relevez l’empreinte SHA-256 de la fabrication, comparez-la à celle du brouillon et du MSI téléchargé. Extrayez le cabinet et ses sept fichiers avec 7-Zip, hors installation. Conservez les noms internes WiX et examinez les données de confidentialité, y compris les conteneurs imbriqués.
2. Lancez `tools/Test-Release.ps1 -Msi $msi -Version $version -Sha256 $empreinte -Extracted $dossier` depuis PowerShell 7 sur un poste Windows protégé par Defender. Le dossier contient uniquement les sept fichiers extraits. Le script contrôle le MSI, la signature du programme Microsoft, les empreintes des fichiers et les événements de chaque analyse. Conservez les empreintes du MSI et de RustApps.exe avec la version des signatures Defender. Refaites le contrôle avant publication et après une mise à jour des signatures.
3. En cas de succès, lancez le workflow **Paquet Windows** sur la même révision avec `verified_sha256` égal à l’empreinte vérifiée. Le poste jetable contrôle la mise à niveau depuis la 1.2.1, le maintien du profil, le chargement de l’accueil et la détection des trois dépôts renommés.
4. Une alerte ou une vérification incomplète bloque la diffusion. Contrôlez de nouveau la révision, le contenu et l’empreinte du brouillon juste avant de publier le même MSI. Toute autre fabrication nécessite un nouveau contrôle.

## Recréer le MSI

Utilisez PowerShell 7, Rust avec la cible Windows x64 MSVC et WiX Toolset 5. Depuis la racine du dépôt, exécutez la fabrication complète dans un répertoire de sortie vide.

```powershell
.\tools\Build-Update.ps1
```

Le script vérifie la signature de l’installateur Microsoft WebView2 et intègre son SHA-256 dans RustApps. Si le runtime manque au premier démarrage, RustApps vérifie ce fichier et le verrouille en lecture pendant son utilisation. Une compilation de développement sans empreinte exige que WebView2 soit déjà installé. Le MSI se trouve dans `update-out`. Incrémentez l’un des trois premiers champs de version MSI à chaque publication. Conservez l’UpgradeCode et les GUID des composants pour les mises à niveau.
