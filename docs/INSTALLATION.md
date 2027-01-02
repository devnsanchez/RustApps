# Installer et mettre à niveau RustApps

[Code signing policy](../CODE_SIGNING.md) · [Licence MIT](../LICENSE) · [Confidentialité](../PRIVACY.md)

## Alerte Microsoft Defender

Des détections `Trojan:Win32/Bearfoos.A!ml` ont concerné `RustApps.exe` puis `RustPilot\rustpilot.exe` sur des installations 1.2.33 et 1.2.34. Le journal ne donne pas les empreintes des fichiers signalés. La cause reste à confirmer. N’installez pas ces deux versions.

Si un composant manque ou si Windows vous avertit, arrêtez la mise à jour et consultez **Sécurité Windows → Protection contre les virus et menaces → Historique de protection**. Gardez les protections actives et les fichiers en quarantaine. N’ajoutez aucune exclusion. Attendez la résolution de l’alerte et un paquet vérifié avant de réinstaller. Ces consignes priment sur les étapes ci-dessous.

Depuis la 1.2.37, RustApps bloque ces deux destinations par version et par empreinte. Les assistants 1.2.37 et 1.2.38 refusent les MSI non signés de RustApps plus récents que leur propre version. Le registre de contrôle doit désigner le fichier exact. L’assistant contrôle aussi l’historique des détections dans le dossier de destination avant l’installation. Une ancienne alerte sur ce dossier peut bloquer la mise à jour même si le nouveau fichier a passé l’analyse. Dans ce cas, suspendez la mise à jour et consultez l’historique de protection.

Avant de rouvrir RustApps, l’assistant vérifie les sept fichiers installés, leurs empreintes et le journal Defender. Un contrôle incomplet empêche la réouverture automatique. Ces contrôles s’appliquent aux mises à jour gérées par cet assistant. Le lancement direct d’un MSI ne passe pas par lui.

Depuis la 1.2.37, RustApps attend une réponse de RustPilot avant de rechercher les mises à jour avec lui. Un fichier manquant ne prouve pas une détection. Si Windows renvoie une [erreur antivirus 225 ou 226](https://learn.microsoft.com/windows/win32/debug/system-error-codes--0-499-) lors du contrôle des composants ou du démarrage, RustApps suspend les appels au pilote pour toute la durée du processus. Réduire la fenêtre dans la zone de notification conserve cette suspension.

Le test de migration vérifie sur un poste Windows isolé que RustApps obtient les états des dix applications par son pilote intégré au démarrage puis après rechargement. Il vérifie de nouveau le profil et les sept fichiers installés. Ce test fonctionnel complète les analyses Defender. Il ne prédit pas la décision antivirus sur un autre PC.

## Mises à jour indépendantes des logiciels

Depuis la 1.2.39, RustApps peut valider les nouvelles versions des neuf logiciels grâce à un [catalogue signé par logiciel](approvals-v1/README.md). Après la première migration, leurs mises à jour ordinaires ne nécessitent plus de réinstaller RustApps. Un changement de format d’installation ou de protocole peut encore nécessiter une nouvelle version de l’assistant.

Si une autorisation du catalogue manque ou a expiré, relancez la recherche après sa publication. Si le message signale une menace autorisée ou une détection sur le dossier RustApps, suspendez l’installation et vérifiez les informations de Sécurité Windows. L’assistant ne modifie aucun réglage antivirus.

<a id="rustapps-1239-pour-windows-x64"></a>

<a id="rustapps-1240-pour-windows-x64"></a>

## RustApps 1.2.41 pour Windows x64

Avec la 1.2.40, ouvrez **Mes applications → Vérifier les mises à jour** puis consultez la fiche RustApps. La bibliothèque se met à jour en dernier.

Si vous utilisez la 1.2.39 ou une version antérieure, installez directement le MSI de la 1.2.41 une fois toute alerte de sécurité résolue. La 1.2.39 peut refuser sa propre copie temporaire. Aucune désinstallation préalable n’est nécessaire. Le MSI est fourni sans signature Authenticode.

1. Téléchargez `RustApps-1.2.41-x64.msi` depuis la [publication officielle](https://github.com/devnsanchez/RustApps/releases/tag/windows-c858f382c0c3d77ec6f25da62cf227fe5162445f). Si cette version ou une version plus récente est installée, conservez-la.
2. Dans le dossier du téléchargement, exécutez `Get-FileHash .\RustApps-1.2.41-x64.msi -Algorithm SHA256` dans PowerShell. Comparez les 64 caractères à l’empreinte de la publication officielle et analysez le fichier avec Microsoft Defender.
   - Taille attendue du MSI en octets — `20074496`
   - SHA-256 attendu — `5b422eec72b667bef4e8eb51d80c76fa23c0650063286c9696df35d9822267b5`
3. En cas d’écart ou d’alerte, arrêtez l’installation et laissez les protections Windows actives. Si votre poste exige un éditeur vérifié, attendez un MSI signé.
4. Attendez la fin des opérations, quittez RustApps normalement, puis ouvrez le MSI sous le même compte Windows. Conservez votre installation et votre profil.

Après l’installation, ouvrez RustApps. Dans **Mes applications**, choisissez **Vérifier les mises à jour**, puis **Mettre à jour** sur une fiche ou **Tout mettre à jour**. Pour une première installation, utilisez **Installer** sur la fiche concernée.

Pour regrouper plusieurs installations ou attendre la fermeture d’un client, consultez le [guide des mises à jour](MISES-A-JOUR.md). Le mode **Sur demande** est sélectionné par défaut.

### Suivre plusieurs mises à jour

- **Téléchargement interrompu** — L’assistant tente deux reprises en cas de coupure passagère. Si le serveur ne permet pas la reprise, il recommence le transfert. Il contrôle la taille et l’empreinte du fichier complet avant toute installation.
- **En attente** — Les installations de la suite passent une par une. Laissez celle en cours se terminer. Lorsqu’une application reste occupée, terminez votre activité et suivez le message de sa fiche. RustApps attend les autres mises à jour avant de remplacer son assistant.
- **Suivi interrompu** — Sélectionnez **Actualiser le suivi**. Cette commande relit le dernier état local sans renvoyer la demande d’installation. Si le résultat reste inconnu, vérifiez la version installée avant de réessayer.

### Paquets admis temporairement

Le MSI de **RustSteam 1.0.12** est reconnu à partir de RustApps 1.2.39 grâce au [catalogue signé](approvals-v1/aurora.txt). Cette version met à jour la bibliothèque de lecture des archives ZIP. Terminez les parties et les transferts avant la mise à jour.

L’EXE de **RustMeeter 1.2.2** est reconnu via le [catalogue signé](approvals-v1/rustmeeter.txt) depuis RustApps 1.2.39. Terminez votre mix avant de quitter RustMeeter depuis la zone de notification. La mise à jour conserve la session et les affectations MIDI.

L’EXE de **RustCore Chroma 1.1.4** est reconnu à partir de RustApps 1.2.39 grâce au [catalogue signé](approvals-v1/chroma.txt). Cette version réserve les commandes à la page intégrée et limite les scripts autorisés. Après la mise à jour, activez votre profil dans Chroma. Sur la B550-F AR42 en mode Gen1, le maintien de la couleur du ruban continue dans la zone de notification et s’arrête quand vous quittez Chroma.

Le MSI de **RustRecord 0.4.1** utilise le [catalogue signé](approvals-v1/rustrecord.txt) pris en charge depuis RustApps 1.2.39. Terminez les prises et quittez RustRecord depuis son icône près de l’horloge. Dans RustApps, cliquez sur **Vérifier les mises à jour**, puis sur **Mettre à jour** pour RustRecord. Conservez FFmpeg et FFprobe dans le PATH de Windows.

Le MSI de **RustFlix 1.7.3** est admis par le [catalogue signé](approvals-v1/luma.txt) à partir de RustApps 1.2.39. Les versions 1.2.37 et 1.2.38 peuvent afficher cette mise à jour sans pouvoir valider son fichier. Après la mise à niveau de RustApps, relancez **Vérifier les mises à jour**. Terminez votre lecture avant de mettre à jour RustFlix, y compris si le lecteur est réduit. Si le fichier diffère de la référence à version identique, interrompez l’installation.

L’EXE de **RustCord 7.1.15** est reconnu à partir de RustApps 1.2.39 grâce au [catalogue signé](approvals-v1/dorion.txt). Terminez votre appel ou votre partage, puis quittez RustCord depuis son icône près de l’horloge avant la mise à jour. Le [guide du partage](https://github.com/devnsanchez/RustCord#réglages-vidéo-pendant-un-partage) décrit les profils vidéo et les options audio.

Pour vérifier ces références avant une livraison, exécutez `$env:RUSTAPPS_CHECK_GITHUB='1'` puis `python -B -m unittest discover -s pilot/tests -p test_github_releases.py` dans une session PowerShell dédiée à la racine du dépôt. Le test compare les dernières publications stables des neuf clients aux références relues, sans télécharger ni lancer les installateurs. Il vérifie aussi le fichier d’empreintes de RustIfy. La signature de l’éditeur et les contrôles du MSI de RustApps restent distincts.

RustPilot intégré à RustApps 1.2.39 reconnaît les installateurs Windows non signés ci-dessous lorsque le SHA-256 du fichier correspond exactement à l’empreinte intégrée à l’assistant.

| Applications | Version admise |
| --- | --- |
| RustChrome | 1.0.6 |
| RustCore Chroma | 1.1.1 (EXE) et 1.0.0 (ancien MSI) |
| RustFlix | 1.7.0 |
| RustMeeter | 1.2.1 |
| RustSynapse | 1.2.0 |
| RustCord | 7.1.14 |
| RustSteam | 1.0.11 |
| RustRecord | 0.3.0 |
| RustIfy | 1.1.1 |

Quittez RustCore Chroma normalement avant sa mise à niveau. Son nouvel installateur demande les droits administrateur pour le service de lecture des sondes. Pour RustCord, RustSteam et RustIfy, consultez les [conditions des services tiers](index.html) avant toute connexion. Les essais de migration utilisent des profils fictifs. Un autre fichier portant le même nom ou le même numéro de version ne bénéficie pas de l’exception. Le contrôle par empreinte identifie les octets attendus sans authentifier l’éditeur. Les autres contrôles restent actifs. Cette liste ne couvre ni les logiciels tiers ni les versions futures.

RustApps dispose d’un contrôle distinct. Pour les mises à jour ultérieures de RustApps sans signature Authenticode, l’assistant vérifie depuis la 1.2.40 sa copie temporaire et exige une autorisation signée du catalogue ainsi qu’une installation intacte et un script de maintenance reconnu. La version, la révision Git, la taille et l’empreinte doivent correspondre à la [référence publiée sur la branche principale](https://github.com/devnsanchez/RustApps/blob/main/docs/rustapps-msi-v1.txt). Les contrôles des sept fichiers et l’analyse Microsoft Defender restent obligatoires. Cette référence et les publications dépendent du même compte GitHub. Elles ne remplacent pas une signature de l’éditeur.

Les icônes du catalogue peuvent changer avant la mise à niveau des applications. Les [essais Windows de RustApps 1.2.14](https://github.com/devnsanchez/RustApps/actions/runs/52737742655) concernent uniquement cette version antérieure.

## Diagnostiquer une application sans outil de développement

Dans **Mes applications**, ouvrez le menu **…** de la fiche puis **Diagnostic et réparation**. Copiez le bilan affiché seulement après relecture. **Revérifier les installations et mises à jour** actualise les informations sans demander d’installation. Si une mise à jour est proposée, enregistrez votre travail puis utilisez **Mettre à jour**. Gardez les applications occupées ouvertes jusqu’à la fin de leurs opérations. Sur un PC sans réseau, la vérification distante peut échouer.

Si RustApps lui-même ne démarre plus, conservez vos profils. Contrôlez les alertes Windows et les prérequis, puis utilisez uniquement un MSI de remplacement signé, analysé et plus récent. Si une de ces conditions manque, suspendez la réparation. Ne désactivez aucune protection et ne supprimez aucun profil.

## Utiliser le paquet Windows

RustApps réunit dix applications dans une bibliothèque Windows et permet d’en vérifier les versions, de les installer et de les mettre à jour. La candidature à [SignPath Foundation](https://signpath.org/) concerne les futures versions. Aucun MSI existant ne porte de signature de cette fondation.

Ouvrez le MSI x64 de la [dernière version publiée](https://github.com/devnsanchez/RustApps/releases/latest) sous votre session Windows 64 bits. Lancez ensuite **RustApps** depuis le menu Démarrer. Les deux exécutables principaux sont placés dans `%LOCALAPPDATA%\Programs\RustApps`. Le paquet ne contient aucun dépôt personnel, identifiant, profil ni configuration Codex.

L’interface utilise le runtime Microsoft Edge WebView2. À partir de la 1.2.11, si ce composant manque, RustApps propose de télécharger et d’installer le programme vérifié de Microsoft à la première ouverture. Une connexion internet est alors requise. Si le téléchargement n’est plus disponible, installez le [runtime Evergreen officiel](https://developer.microsoft.com/microsoft-edge/webview2/) avant de relancer RustApps.

La commande de l’interface en ligne de commande est `%LOCALAPPDATA%\Programs\RustApps\rustapps-cli.exe`. Le MSI ne modifie ni le PATH ni un pilote RustPilot existant.

Pour désinstaller, fermez RustApps et ses processus CLI normalement, puis passez par **Paramètres → Applications → Applications installées → RustApps → Désinstaller**. Le MSI supprime ses propres fichiers et le raccourci. Il laisse les données utilisateur de `%LOCALAPPDATA%\RustApps`, y compris la base SQLite, ainsi que les applications gérées. Si une tâche de vérification périodique a été activée, désactivez-la dans les paramètres avant la désinstallation.

## Vérifier et appliquer une mise à jour de RustApps

Pour passer de la 1.2.10 à la première version signée, utilisez le MSI officiel après vérification de sa signature, de son empreinte et de son analyse Defender. Le lecteur de la 1.2.10 refuse les flux Authenticode du MSI. À partir de la 1.2.11, le nouveau lecteur accepte ces flux et vérifie la signature des mises à jour de RustApps.

Si votre assistant accepte la version proposée, choisissez **Mettre à jour** sur la carte de RustApps pour utiliser RustPilot. Pour passer de la 1.2.39 ou d’une version antérieure à la 1.2.41, suivez les [étapes de mise à niveau manuelle](#rustapps-1241-pour-windows-x64). Le MSI inclut RustPilot, les catalogues et l’assistant autonome. Aucun environnement de développement requis. Le script de maintenance ci-dessous reste réservé aux MSI signés compatibles.

À partir de la version 1.2.10, l’assistant demande à Microsoft Defender d’analyser le MSI et ses sept fichiers extraits dans un dossier temporaire. Si RustApps est ouvert, ce contrôle précède toute demande de fermeture. L’assistant vérifie ensuite le journal des alertes pendant l’attente et renouvelle l’analyse avant l’installation, y compris si Windows Installer était occupé. Il compare les empreintes des fichiers installés avant de confirmer la mise à jour et de rouvrir RustApps.

Une détection, une protection indisponible ou une analyse incomplète suspend la mise à jour. Consultez **Sécurité Windows → Protection contre les virus et menaces → Historique de protection**. Laissez un fichier signalé en quarantaine. Le contrôle porte sur les mises à jour de RustApps lancées depuis l’assistant ou avec le script fourni. L’ouverture directe d’un MSI dans Windows reste indépendante. Une analyse réussie ne garantit pas les décisions ultérieures de Defender.

L’utilitaire indépendant `self-update.ps1` est installé à côté de RustApps. Obtenez le nouveau MSI et son empreinte SHA-256 de référence par un canal de confiance distinct. Le fichier adjacent `.sha256` permet de détecter une erreur de transfert. Il ne prouve pas l’identité de l’éditeur si le paquet et le fichier de contrôle proviennent tous deux d’une source compromise.

Dans PowerShell, rendez-vous dans le dossier contenant le nouveau MSI. Remplacez le nom d’exemple et saisissez l’empreinte à la demande.

```powershell
$outil = Join-Path $env:LOCALAPPDATA 'Programs\RustApps\self-update.ps1'
$paquet = '.\RustApps-1.2.11-x64.msi'
$empreinte = Read-Host "Empreinte SHA-256 de référence"
& $outil -Package $paquet -Sha256 $empreinte
```

Cette première commande affiche les versions installée et proposée ainsi que le nombre de processus actifs. Elle valide l’empreinte, la famille MSI et la progression de version sans modifier l’installation.

Fermez normalement la fenêtre de RustApps et les sessions CLI ou MCP RustApps. Puis exécutez la commande suivante et confirmez la mise à niveau.

```powershell
& $outil -Package $paquet -Sha256 $empreinte -Apply
```

L’utilitaire refuse de poursuivre si un processus RustApps ou rustapps-cli est actif. Il laisse Windows Installer remplacer l’ancienne version, sans redémarrage forcé, puis contrôle la version enregistrée. Un redémarrage éventuellement requis est indiqué dans le résultat. Ce mécanisme porte sur le MSI installé. Il ne remplace jamais une copie portable en cours d’exécution. La version 1.2.11 et les versions suivantes exigent une signature Authenticode horodatée du même éditeur que le script installé. Si la politique PowerShell locale bloque le script, utilisez le MSI vérifié directement après fermeture de l’application.

## Vérifier la distribution

Pour fabriquer une version signée, configurez la [signature publique](SIGNATURE.md) et son empreinte de référence avant de lancer les contrôles suivants. La fabrication Windows prépare un brouillon. Une compilation réussie ne suffit pas pour publier. Les versions 1.2.2, 1.2.3 et 1.2.4 ont été retirées après des détections Microsoft Defender. La version 1.2.7 et son MSI sont également bloqués par les nouveaux contrôles après une mise en quarantaine de RustApps.exe. Ne restaurez pas leur exécutable et ne créez pas d’exclusion antivirus. Si Windows a conservé l’inscription MSI sans le programme, installez une version vérifiée strictement supérieure. Les profils et les applications gérées restent en place.

1. Relevez l’empreinte SHA-256 de la fabrication, comparez-la à celle du brouillon et du MSI téléchargé. Extrayez le cabinet et ses sept fichiers avec 7-Zip, hors installation. Conservez les noms internes WiX et examinez les données de confidentialité, y compris les conteneurs imbriqués.
2. Lancez `tools/Test-Release.ps1 -Msi $msi -Version $version -Sha256 $empreinte -Extracted $dossier` depuis PowerShell 7 sur un poste Windows protégé par Defender. Le dossier contient uniquement les sept fichiers extraits. Le script contrôle les signatures du MSI et de ses composants, le texte de la licence, les empreintes des fichiers et les événements de chaque analyse. Conservez les empreintes du MSI et de RustApps.exe avec la version des signatures Defender. Refaites le contrôle avant publication et après une mise à jour des signatures.
3. En cas de succès, lancez le workflow **Paquet Windows** sur la même révision avec `verified_sha256` égal à l’empreinte vérifiée. Quatre postes jetables contrôlent séparément une installation neuve et les mises à niveau depuis les versions publiques 1.2.1, 1.2.9 et 1.2.36. Les contrôles portent sur les fichiers installés, le profil, le chargement de l’accueil et la détection des dépôts. Le MSI 1.2.10 est un cas de test local distinct. Ne le téléversez pas pour ces essais.
4. Une alerte ou une vérification incomplète bloque la diffusion. Contrôlez de nouveau la révision, le contenu et l’empreinte du brouillon juste avant de publier le même MSI. Toute autre fabrication nécessite un nouveau contrôle.

## Recréer le MSI

Utilisez PowerShell 7, Rust avec la cible Windows x64 MSVC et WiX Toolset 5. Depuis la racine du dépôt, exécutez la fabrication complète dans un répertoire de sortie vide.

```powershell
.\tools\Build-Update.ps1
```

Le script vérifie la signature de l’installateur Microsoft WebView2 puis intègre son URL HTTPS Microsoft et son SHA-256 dans RustApps. Seuls les octets vérifiés à la fabrication peuvent être exécutés. Le fichier est verrouillé en lecture pendant son utilisation. Une compilation de développement sans empreinte exige que WebView2 soit déjà installé. Le MSI se trouve dans `update-out`. Incrémentez l’un des trois premiers champs de version MSI à chaque publication. Conservez l’UpgradeCode et les GUID des composants pour les mises à niveau.
