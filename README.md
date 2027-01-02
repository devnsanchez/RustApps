# <img src="assets/suite/rustapps.png" width="40" height="40" alt="" align="absmiddle"> RustApps

<!-- rustapps-community -->
[English](README.en.md) · [Site officiel](https://devnsanchez.github.io/RustApps/#RustApps) · [Discussions](https://github.com/devnsanchez/RustApps/discussions) · [Signaler un bug](https://github.com/devnsanchez/RustApps/issues/new?template=bug.md) · [Contribuer](CONTRIBUTING.md)
<!-- /rustapps-community -->

RustApps réunit **dix applications Windows** dans une bibliothèque. Depuis **Mes applications**, vous pouvez installer un logiciel, le lancer ou vérifier sa version. Le filtre **Ouvertes** vous montre les sessions déjà en cours.

[Découvrir la suite](#les-dix-applications) · [Démarrer](#démarrer) · [Mises à jour](#mettre-à-jour-une-application-rust) · [Guide hors ligne](docs/index.html)

> **Alerte Microsoft Defender** — Des détections ont concerné des fichiers installés sur les versions 1.2.33 et 1.2.34. Si votre PC affiche une alerte ou si un fichier manque, interrompez la mise à jour et laissez la quarantaine en place. [Consulter les consignes et les versions concernées](docs/INSTALLATION.md#alerte-microsoft-defender).

![Accueil de RustApps avec les neuf applications, leurs versions et les boutons Installer ou Lancer](docs/apercus/bibliotheque.png)

*Bibliothèque de démonstration. Six applications sont installées et trois sont ouvertes. Le bouton **Lancer** apparaît sur les fiches des applications installées qui sont fermées.*

**[RustApps pour Windows x64](https://github.com/devnsanchez/RustApps/releases/latest)** permet de mettre à jour les applications depuis la bibliothèque. Son MSI est fourni sans signature Windows. Depuis la 1.2.39 ou une version antérieure, [utilisez le MSI officiel de la 1.2.41](docs/INSTALLATION.md#rustapps-1241-pour-windows-x64). Votre profil est conservé.

[Signaler un problème de sécurité](SECURITY.md) · [Licence MIT](LICENSE) · [Code signing policy](CODE_SIGNING.md) · [Confidentialité](PRIVACY.md) · [Composants tiers](THIRD_PARTY.md)

## Les dix applications

Commencez par mettre à jour RustApps, puis relancez **Vérifier les mises à jour**. La [liste des installateurs reconnus](docs/INSTALLATION.md#paquets-admis-temporairement) précise les versions vérifiées. Les fiches **Services tiers** indiquent les restrictions applicables aux clients indépendants RustCord, RustSteam et RustIfy.

| Application | À quoi sert-elle ? |
| --- | --- |
| <img src="assets/suite/rustapps.png" width="24" height="24" alt="" align="absmiddle"> [RustApps](#démarrer) | Installer et mettre à jour les applications de la suite. |
| <img src="assets/suite/rustchrome.png" width="24" height="24" alt="" align="absmiddle"> [RustChrome](https://github.com/devnsanchez/RustChrome#readme) | Retrouver les fenêtres et les onglets d’un projet. |
| <img src="assets/suite/rustcord.png" width="24" height="24" alt="" align="absmiddle"> [RustCord](https://github.com/devnsanchez/RustCord#readme) | Utiliser Discord Web et choisir les réglages du partage d’écran. |
| <img src="assets/suite/rustcorechroma.png" width="24" height="24" alt="" align="absmiddle"> [RustCore Chroma](https://github.com/devnsanchez/RustCore-Chroma#readme) | Préparer l’éclairage du PC et surveiller les températures. |
| <img src="assets/suite/rustflix.png" width="24" height="24" alt="" align="absmiddle"> [RustFlix](https://github.com/devnsanchez/RustFlix#readme) | Parcourir un serveur Plex et reprendre une série. |
| <img src="assets/suite/rustify.png" width="24" height="24" alt="" align="absmiddle"> [RustIfy](https://github.com/devnsanchez/RustIfy#readme) | Écouter des playlists Spotify et préparer les prochains titres. |
| <img src="assets/suite/rustmeeter.png" width="24" height="24" alt="" align="absmiddle"> [RustMeeter](https://github.com/devnsanchez/RustMeeter#readme) | Régler le son de chaque application et choisir ses sorties. |
| <img src="assets/suite/rustrecord.png" width="24" height="24" alt="" align="absmiddle"> [RustRecord](https://github.com/devnsanchez/RustRecord#readme) | Enregistrer une fenêtre ou un écran et sauvegarder les dernières minutes en MP4. |
| <img src="assets/suite/ruststeam.png" width="24" height="24" alt="" align="absmiddle"> [RustSteam](https://github.com/devnsanchez/RustSteam#readme) | Gérer plusieurs comptes Steam et leurs téléchargements. |
| <img src="assets/suite/rustsynapse.png" width="24" height="24" alt="" align="absmiddle"> [RustSynapse](https://github.com/devnsanchez/RustSynapse#readme) | Configurer les périphériques Razer compatibles. |

## Installation et confidentialité

Les [essais Windows de la 1.2.14](https://github.com/devnsanchez/RustApps/actions/runs/52737742655) ont validé une installation neuve et la mise à niveau depuis les versions publiques 1.2.1 et 1.2.9 sur Windows Server 2025 x64.

Les applications dotées d’un connecteur RustPilot proposent aussi le lancement et le suivi de la session. La détection locale et les [icônes intégrées](assets/suite/README.md) fonctionnent hors ligne. La bibliothèque est enregistrée dans `%LOCALAPPDATA%\RustApps`.

Le code original de [devnsanchez](https://github.com/devnsanchez) est publié sous [licence MIT](LICENSE). Aucune version actuelle ne porte la signature de [SignPath Foundation](https://signpath.org/). Consultez la [Code signing policy](CODE_SIGNING.md) avant de télécharger un MSI.

### Noms et icônes

L’accueil s’affiche d’abord avec les ressources locales. RustApps consulte ensuite le [catalogue public](docs/suite-identities-v2.json) sur GitHub en arrière-plan, puis toutes les 30 minutes pendant l’utilisation. **Vérifier les mises à jour** force une nouvelle lecture. Une actualisation du catalogue ne lance et n’installe aucun logiciel. La version reste celle détectée sur le PC.

La requête télécharge le même fichier pour tout le monde, sans joindre l’inventaire ni les profils. GitHub reçoit les informations réseau habituelles, dont l’adresse IP. RustApps contrôle les neuf identifiants du catalogue v2, les noms et le contenu des images PNG avant de remplacer son cache local. Le nom et l’icône de RustRecord sont intégrés directement à RustApps. Si le réseau est indisponible ou le fichier invalide, les dernières données valides restent utilisables. Au premier lancement hors ligne, les ressources intégrées prennent le relais.

## Démarrer

RustApps lance automatiquement RustPilot en arrière-plan pour repérer les applications ouvertes. Si un composant manque, la bibliothèque reste consultable. À votre retour dans **Mes applications**, puis toutes les 30 secondes tant que la page reste visible, RustApps vérifie si le pilote est de nouveau disponible.

Si Windows signale explicitement un blocage antivirus, RustApps suspend les appels à RustPilot jusqu’à la fermeture complète de RustApps. Laissez les fichiers signalés en quarantaine et consultez les [consignes en cas d’alerte](docs/INSTALLATION.md#alerte-microsoft-defender) avant toute nouvelle tentative.

La fenêtre et l’assistant partagent le fond graphite et les commandes bleues de la suite. La bibliothèque vérifie sa version à l’ouverture puis toutes les six heures, même dans la zone de notification. Pour une même version stable de GitHub, RustPilot espace ses alertes automatiques de 24 heures. La vérification manuelle reste disponible. Le verrouillage et votre choix de mise à jour automatique restent prioritaires.

- Installez le MSI Windows x64 de la [dernière version publiée](https://github.com/devnsanchez/RustApps/releases/latest) pour retrouver RustApps dans Démarrer. WebView2 est installé au premier lancement si nécessaire. Python, Git et Rust ne sont pas requis sur ce PC. Le mode avancé utilise aussi Windows PowerShell. Consultez le [guide du MSI](docs/INSTALLATION.md).
- **Lancer** ouvre la version configurée par RustPilot, même si la vérification des mises à jour n’est pas finie. **En cours** indique une session déjà ouverte. Le filtre **Ouvertes** permet de les retrouver. RustApps ne crée pas de deuxième instance et ne déplace pas les fenêtres.
- **Arrêter** demande une fermeture normale de la session choisie après confirmation. Enregistrez votre travail avant de confirmer, en particulier les formulaires de RustChrome. Si la session a changé ou si le pilote signale une activité incompatible, RustApps interrompt la demande. Pour RustRecord, terminez la capture et quittez depuis la zone de notification.
- Dans le menu **…** d’une application installée, **Raccourcis Windows** permet de créer un raccourci sur le Bureau sans écraser un fichier existant. Pour épingler une application à la barre des tâches ou à Démarrer, faites un clic droit sur le raccourci sélectionné dans l’Explorateur et choisissez la commande d’épinglage. L’option Démarrer ajoute aussi l’application à la liste des programmes. En mode avancé, ces commandes figurent sur les fiches qui disposent d’une cible de lancement vérifiée.
- Les fiches [RustFlix](https://github.com/devnsanchez/RustFlix), [RustChrome](https://github.com/devnsanchez/RustChrome) et [RustCore Chroma](https://github.com/devnsanchez/RustCore-Chroma) utilisent leurs nouveaux dépôts pour les mises à jour. Leurs identifiants RustPilot restent respectivement `luma`, `sillage` et `chroma`. RustApps reconnaît aussi les anciennes installations et leurs dossiers.
- **À vérifier** regroupe les applications dont la version n’a pas pu être confirmée. Ouvrez ce filtre pour consulter les erreurs, puis relancez la vérification une fois la connexion rétablie.
- **RustCord** installe le client, le partage et les menus en français ensemble. Sa fiche indique la version du client.
- **RustIfy** utilise le [canal de publication du lecteur](https://github.com/devnsanchez/RustIfy). Une configuration Spotify personnelle est requise pour le service.
- **RustRecord 0.4.1** conserve jusqu’à cinq minutes de replay et reprend automatiquement après une interruption temporaire. Il nécessite FFmpeg et FFprobe dans le PATH de Windows. [Consultez le guide de RustRecord](https://github.com/devnsanchez/RustRecord#readme) pour les installer. Avant de mettre à jour RustRecord, terminez les prises en cours et quittez-le depuis son icône près de l’horloge.
- **Installer** installe la version Windows vérifiée. En cas de migration, l’assistant vous propose de confirmer la transition.
- **… → Mettre à jour** ouvre la vérification manuelle de chaque application, y compris RustApps. RustCord, RustSteam et RustIfy proposent aussi de mettre à jour respectivement Discord, Steam et Spotify via WinGet. À partir de la 1.2.41, choisissez séparément **Mettre à jour Discord**, **Mettre à jour Steam** ou **Mettre à jour Spotify** dans le menu **…**. Seule une installation existante reconnue et fermée est éligible. Si WinGet ne propose rien, le client officiel conserve son propre système de mise à jour.
- **Mettre à jour** et **Tout mettre à jour** s’appliquent aux versions proposées par RustPilot. Les téléchargements peuvent reprendre après une coupure. Les installateurs passent un par un et RustApps attend les autres mises à jour avant de remplacer son assistant. En cas de suivi interrompu, **Actualiser le suivi** relit la progression sans relancer les installations. À partir de la 1.2.41, **Sélectionner** permet de combiner premières installations et mises à jour. Les migrations restent individuelles. **Vérifier les mises à jour** relit les installations et les publications.
- Depuis la 1.2.37, au clic sur **Mettre à jour**, RustApps relit la dernière publication stable sur GitHub pour chaque application choisie. Si l’offre ou le fichier installé a changé, vérifiez la nouvelle proposition et confirmez à nouveau. Les autres applications du lot peuvent continuer.
- Le menu **…** de chaque fiche regroupe le projet GitHub, les suggestions de remplacement et les options de désinstallation. Une copie de développement ne remplace jamais une installation trouvée dans le dossier Programs.

### Préserver une session ouverte

À partir de la 1.2.41, ouvrez le menu **…** du client et choisissez **À ma fermeture**. Lancez le téléchargement et quittez le client à votre rythme. Pour télécharger dès le démarrage de RustApps, choisissez **Automatique** sur les seuls clients concernés. Le mode initial reste **Sur demande**.

Le [guide des mises à jour](docs/MISES-A-JOUR.md) explique comment reprendre un transfert, limiter le débit et vérifier les fichiers d’un client avant de le réparer.

### Ajouter WinRust

Dans **Mode avancé → Ajouter une application**, ajoutez le dépôt [HuhDept/WinRust](https://github.com/HuhDept/WinRust). Une fiche **WinRust** apparaît dans **Mes applications** et dans le filtre **Mes apps Rust**. Son bouton **Paramètres** ouvre WinRust Settings si ce composant est installé. Le menu **…** distingue la version locale de la dernière publication connue.

**Vérifier les mises à jour** actualise les informations du dépôt. WinRust gère lui-même ses mises à jour et reste en dehors de **Tout mettre à jour**. Pour masquer la fiche, utilisez **Retirer de la bibliothèque** en mode avancé.

## Démarrage et fermeture de RustApps

Sélectionnez la roue dentée près de **Mode avancé**, ou **Paramètres → Démarrage et fermeture de RustApps** en mode avancé. Les deux choix sont indépendants et désactivés par défaut.

- **Démarrer avec Windows** ouvre la bibliothèque à la connexion de votre compte Windows. Désactivez ce choix avant de déplacer une version portable.
- **Fermer dans la zone de notification** masque la bibliothèque avec la croix. Cliquez sur son icône près de l’horloge pour la rouvrir. Un clic droit donne accès à **Quitter RustApps**. La tâche de vérification des mises à jour dispose de son propre réglage.

## Remplacer un logiciel

La bibliothèque vérifie les noms exacts d’applications désinstallables enregistrées dans Windows. Une fiche installée peut proposer de retirer un ancien logiciel, par exemple Voicemeeter pour RustMeeter. Vérifiez le fonctionnement de la nouvelle application et sauvegardez vos réglages. **Conserver** ferme la proposition. **Ouvrir les paramètres Windows** vous laisse choisir le produit et confirmer son retrait. RustApps n’exécute aucune commande de désinstallation du registre.

Les suggestions distinguent les logiciels de leurs dépendances. Conservez Steam pour les jeux lancés par RustSteam, Plex Media Server, les pilotes, les composants Windows et les services de contrôle matériel encore nécessaires. Les noms admis dans [le catalogue](manifests/alternatives.json) pour une comparaison sont plus larges que ceux autorisés pour proposer un retrait.

## Mode avancé

Sélectionnez **Mode avancé** en haut à droite pour accéder aux autres fonctions. **Mes applications** ramène à la bibliothèque personnelle. Chaque démarrage revient à l’accueil et conserve les réglages avancés.

Le bouton **Lancer** est disponible pour les programmes locaux dont la cible est connue. Pour le Microsoft Store, RustApps utilise l’identifiant du menu Démarrer confirmé par le manifeste Windows. Avec un inventaire créé par une ancienne version, choisissez **Analyser ce PC** pour actualiser ces identifiants et les icônes. Les composants, installateurs et entrées sans cible reconnue gardent leur fiche **Détails**. Les lancements de la suite passent par RustPilot, y compris RustIfy.

- L’analyse initiale affiche d’abord les entrées de registre et les projets locaux. Elle les enrichit ensuite avec les paquets Store, les raccourcis et les correspondances WinGet ou Rustyard disponibles sur le poste. Utilisez l’icône d’actualisation pour relire les changements récents. Les paramètres précisent les sources consultées et permettent d’ajouter des dossiers portables.
- Cherchez une application avec **Ctrl K**, choisissez une ligne et utilisez l’étoile pour la conserver en tête du tri « Priorité Rust ». La fiche distingue la version installée, le projet local et, quand le canal répond, la version en cours. Les composants et dépendances sont masqués par défaut.
- Sélectionnez **Ajouter une application** pour rattacher un EXE, importer un paquet ou un manifeste, ou suivre un dépôt. Un EXE portable doit être autonome. Un installateur EXE classique doit être exécuté par son propre mécanisme de distribution. Le mode dossier propose les EXE présents à sa racine.
- **Retirer de la bibliothèque** masque l’entrée. **Désinstaller du PC** requiert une confirmation sur la version précise du paquet géré. Les applications tierces déjà installées se désinstallent via les paramètres Windows. **Réafficher** restaure les entrées et suggestions masquées.

## Mettre à jour une application Rust

<details>
<summary>Voir le suivi des téléchargements et les opérations en attente</summary>

![Suivi des mises à jour avec téléchargement en cours, transfert en attente et échec de connexion](docs/apercus/mises-a-jour.png)

*Versions et états fictifs. RustFlix est à 30 % du téléchargement. RustSteam attend la fin d’un transfert et RustChrome signale une perte de connexion.*

</details>

RustApps contrôle sa propre version au démarrage. Il ouvre l’assistant uniquement si une mise à jour est disponible. Les autres offres apparaissent dans la bibliothèque. Sans RustPilot, la bibliothèque reste consultable en lecture seule. Si la vérification en ligne échoue, elle conserve les versions installées sans annoncer une ancienne archive comme dernière publication. Les raccourcis des anciennes copies n’installent aucune nouvelle archive.

Sélectionnez **Mettre à jour** sur une fiche ou **Tout mettre à jour** pour le lot affiché. Après vérification du paquet, RustPilot demande à l’application concernée de quitter dès qu’elle est au repos. Il réessaie si une lecture, un transfert, un mix ou une modification la retient. Après installation, il vérifie la version et tente de rouvrir l’application qu’il a fermée.

Pour mettre à jour **RustFlix vers la 1.7.3**, utilisez RustApps 1.2.39 ou une version ultérieure. Depuis la 1.2.37 ou la 1.2.38, passez directement à la [1.2.41 avec le MSI officiel](docs/INSTALLATION.md#rustapps-1241-pour-windows-x64). En cas d’alerte, suspendez l’installation et consultez [l’historique de protection](docs/INSTALLATION.md#alerte-microsoft-defender). Terminez votre lecture dans RustFlix avant de le mettre à jour, même si le lecteur est réduit.

À partir de **RustApps 1.2.39**, le [catalogue signé](docs/approvals-v1/README.md) permet aux neuf logiciels de recevoir leurs mises à jour ordinaires sans réinstaller RustApps à chaque fois. Après la migration, ouvrez **Mes applications → Vérifier les mises à jour**.

RustPilot reconnaît les [installateurs historiques](docs/INSTALLATION.md#paquets-admis-temporairement) à leur empreinte SHA-256 exacte. Chaque nouvelle version sans signature Authenticode nécessite une autorisation signée propre au fichier. Pour RustApps lui-même, le MSI doit aussi correspondre au [registre de contrôle](docs/rustapps-msi-v1.txt) de la branche principale. Les contrôles Microsoft Defender restent obligatoires pour les mises à jour de RustApps.

Si une session a changé ou si RustPilot ne peut pas vérifier son activité, l’installation attend. Le panneau précise quand quitter le navigateur, le client RustCord, un lecteur ou un aperçu. Les paquets tiers du mode avancé conservent leurs propres règles. Une action verrouillée peut être réactivée dans **Mode avancé → Pilotage Codex**.

La progression indique les octets reçus et le pourcentage lorsqu’ils sont disponibles. La vérification et l’installation n’ont pas de durée fixe. L’état d’attente, les erreurs et la confirmation de la version sont distincts.

Ce parcours utilise `%LOCALAPPDATA%\Programs\RustApps\RustPilot\rustpilot.exe update <application>`. Les dossiers de travail ne sont jamais mis à niveau par un `git pull` automatique de RustApps.

## Sources et mises à jour

Confirmez le propriétaire et l’adresse du projet avant de l’associer. Sur une fiche GitHub tierce confirmée, **Rechercher un paquet Windows** propose les variantes portables identifiables avec empreinte et architecture compatibles. Sélectionnez la variante, contrôlez son empreinte et confirmez la copie séparée. Les publications GitHub sans paquet vérifiable et les versions GitLab restent consultables. Un dossier Git sans dépôt distant apparaît comme local. Aucun dépôt de développement ne reçoit de `git pull` automatique.

Pour les dépôts privés GitHub.com et GitLab.com, vous pouvez activer la lecture des métadonnées des publications dans la fiche. Créez dans le Gestionnaire d’identifiants Windows un identifiant générique portant le nom exact affiché dans **Dépôt privé**. Utilisez un jeton de lecture limité au dépôt comme mot de passe. Aucun secret ne doit figurer dans l’URL. Les paquets privés peuvent être importés depuis une copie locale du manifeste et de ses fichiers. Le téléchargement direct des publications privées n’est pas intégré.

Les versions peuvent être suivies par notification, téléchargées en avance, installées automatiquement au repos ou épinglées. L’installation automatique exige une chaîne de manifestes Ed25519 approuvée. Pour un paquet GitHub public, la confirmation manuelle reste requise. L’activité d’un programme peut différer son remplacement. Une restauration réussie épingle la version retrouvée. Les fichiers d’une installation gérée restent distincts des originaux. Vérifiez le comportement de sauvegarde d’un MSI tiers avant de le lancer.

Par défaut la vérification s’effectue toutes les douze heures lorsque la fenêtre est ouverte. **Vérifier même si la fenêtre est fermée** inscrit une tâche Windows limitée à la session courante. Elle contrôle l’échéance chaque heure, puis se termine. La désactiver avant de déplacer une copie portable ou de désinstaller le logiciel. La vérification manuelle ne déclenche pas d’installation automatique.

## Comparer sur son PC

Cherchez le logiciel dans **Alternatives Rust**, puis cliquez sur **Comparer**. Consultez les fonctions manquantes avant de choisir un portage. Si plusieurs logiciels sont compatibles, choisissez le logiciel d’origine dans la fiche. Les correspondances de noms sont des suggestions que vous pouvez ignorer. Des suggestions de base sont embarquées et le catalogue local Rustyard les complète. Une mesure réelle dépend des versions et des conditions d’essai.

Ouvrez les deux applications et préparez la même tâche. Sélectionnez les processus principaux. En mode guidé, gardez la charge comparable pendant trois passages alternés. Pour deux applications qui se disputent un périphérique, préférez des observations séparées sans calcul d’économie. RustApps n’envoie ni touches ni clics aux logiciels. Le dernier exemple C# et Rust est une recette de laboratoire, à part de l’historique personnel.

Les nouveaux exports CSV et JSON ne contiennent que les mesures et leurs paramètres numériques, le mode et les indications de comparabilité. Les noms, chemins, scénarios, identifiants et détails de la machine restent dans l’historique local. Les exports plus anciens peuvent contenir des chemins privés. Régénérez-les avant partage. La consommation d’énergie, le GPU et le réseau ne sont pas estimés à partir du CPU. Les E/S logiques ne correspondent pas forcément au trafic physique d’un disque.

## Piloter depuis Codex

Le serveur RustPilot du poste reconnaît le catalogue `manifests\rustpilot.json`. Si une session Codex conserve l’ancien catalogue, ouvrez une nouvelle session. Dans l’intervalle, la CLI reste utilisable. Ne remplacez pas le pilote existant. Les commandes ci-dessous fonctionnent fenêtre de RustApps fermée.

```powershell
rustpilot status
rustpilot list rustapps
rustpilot rustapps apps.list rust=true
rustpilot rustapps updates.plan
rustpilot rustapps benchmarks.get
```

Essayez « Liste mes applications Rust et leurs versions », « Prépare uniquement les mises à jour des paquets inactifs » ou « Retrouve la dernière comparaison ». Pour une écriture sensible, vérifiez l’identité de l’application et le plan, présentez l’effet à la personne puis soumettez le champ `confirm` du plan approuvé. Relisez le résultat. Les verrouillages du panneau Pilotage Codex concernent les commandes transmises par RustApps. Ils ne modifient pas les autres clients du pilote. Le mode développeur reste réservé à l’interface.

Sur une autre machine, la commande `rustapps-cli.exe mcp` permet d’enregistrer un serveur MCP local par entrée et sortie standard avec les outils `rustapps_catalog`, `rustapps_read` et `rustapps_write`. Les demandes standard sont des objets `{"action":"apps.list","args":{"rust":true}}`. Le serveur autonome ne remplace aucun pilote externe. La commande `rustapps-cli.exe list rustapps` décrit les 30 actions.

## Guides et vérifications

- [Installation, désinstallation et mise à jour autonome](docs/INSTALLATION.md)
- [Paquets, publication signée et catalogue](docs/CATALOGUE.md)
- [Comparateur et conditions de mesure](docs/MESURES.md)
- [Connecteur RustPilot](docs/RUSTPILOT.md)
- [Ajouter une intégration](docs/CONNECTEUR.md)
- [Compiler une révision locale](docs/DEVELOPPEUR.md)
- [Mesures natives](evidence/natif.json) et [exemple de comparaison](evidence/benchmark.json)
- [Temps de lecture et de recherche de la version 1.1](evidence/v1.1.md)
- [Mesures de la recherche, de l’inventaire et des échanges avec l’interface](evidence/optimisations-1.2.5.md)

## Recompiler et tester

La chaîne de fabrication signée utilise une [signature Authenticode publique et horodatée](docs/SIGNATURE.md). GitHub Actions et `./tools/Build-Update.ps1` vérifient les signatures et les empreintes des fichiers dans ce mode. Les tests et la compilation de développement restent disponibles sans certificat.

L’interface, l’icône et les pictogrammes sont fournis avec les sources. Le poste de développement requiert la chaîne Rust MSVC et les outils de compilation Windows. L’installateur utilise WiX 5. Node.js sert uniquement à reconstruire les ressources et aux tests de l’interface. Les tests Node des mises à jour emploient des données synthétiques en mémoire. Le test de mise en page utilise un DOM isolé sans fenêtre.

```powershell
npm ci
node tools/assets.mjs
cargo fmt --all -- --check
cargo clippy --locked --release --all-targets -- -D warnings
cargo test --locked --release
cargo build --locked --release --bins --example ui_bridge
node tests/simple.mjs
node --test tests/suite-home.mjs tests/suite-updates.mjs tests/suite-identity.mjs tests/desktop.mjs tests/package-plan.mjs
node tests/performance.mjs
node tests/native-library.mjs
node tests/mcp.mjs target/release/rustapps-cli.exe --pilot
.\tools\Mesurer.ps1
```

Les autres essais facultatifs concernent les sondes de mesure et Microsoft Edit. Les pictogrammes sont distribués sous les [licences Lucide](assets/LUCIDE-LICENSE.txt).
