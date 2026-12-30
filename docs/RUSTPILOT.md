# RustApps et le pilote RustPilot

Commencez par `rustpilot status`, `rustpilot list rustapps`, puis par exemple `rustpilot rustapps apps.list rust=true`. Le pilote recherche la paire d’exécutables dans le dossier installé. Seuls les tests avec `RUSTAPPS_DATA` peuvent utiliser `dist` ou `target\release`. Un processus MCP démarré avant la mise à jour conserve son ancien catalogue jusqu’à sa prochaine ouverture. L’intégration distincte `rustapps-cli.exe mcp` fonctionne aussi sans le pilote des autres applications.

## Réparer une installation incomplète

Si `installed=false` et `online=true`, la CLI peut encore répondre alors que `RustApps.exe` manque. Vérifiez le dossier installé et l’historique de protection Windows. Conservez les fichiers signalés en quarantaine. Le raccourci Démarrer doit cibler `%LOCALAPPDATA%\Programs\RustApps\RustApps.exe` sans argument.

La CLI de développement du sous-dossier `pilot` peut réparer une inscription MSI existante avec un MSI local de version strictement supérieure. Elle requiert le chemin absolu du dossier de Python dans `pilot/local/python-dir.txt`. Ce mode reste hors du serveur MCP et du pilote distribué.

1. Vérifiez le [MSI et les sept fichiers extraits](INSTALLATION.md#vérifier-la-distribution). Ne poursuivez pas en cas d’alerte.
2. Utilisez `rustpilot update rustapps --plan-repair-msi <MSI> <SHA256>` avec la CLI de développement. Vérifiez le produit, les deux versions, le chemin, l’empreinte et la fermeture de RustApps.
3. Après accord sur ce plan, utilisez `rustpilot update rustapps --repair-msi <MSI> <SHA256> <confirmation>` avec le champ `confirm` du plan. Toute modification du plan invalide cette confirmation. Le reçu indique `source=local-msi`.
4. Relisez `rustpilot status rustapps`, `rustpilot list rustapps state` et `rustpilot rustapps state`. Contrôlez les fichiers et les raccourcis. Le profil reste en place et la réparation ne rouvre aucune application.

Pour une installation complète, utilisez `rustpilot update rustapps --plan-update-msi <MSI> <SHA256>` avec cette même CLI de développement. Le plan est consultable quand la bibliothèque est ouverte. Une fois le plan approuvé et la session fermée naturellement, `rustpilot update rustapps --update-msi <MSI> <SHA256> <confirmation>` vérifie de nouveau le paquet, les versions et les sept fichiers locaux. Le pilote refuse une installation modifiée ou en cours d’utilisation.

## Compatibilité avec l’ancien pilote à cinq applications

Le script `tools\Build-RustPilot.ps1` est destiné à la version à cinq applications. Si RustApps est déjà intégré au pilote de la machine, ce script vérifie sa présence et laisse la version actuelle en place.

La variante locale facultative réside dans `dist\pilot\rustpilot.exe`. Elle fonctionne à côté de la CLI et du serveur existants. La construction ne remplace ni `%USERPROFILE%\.cargo\bin\rustpilot.exe` ni la configuration de Codex. Le serveur déjà chargé par Codex conserve son propre catalogue.

Cette variante conserve six intégrations et utilise les exécutables RustApps du même paquet. Pour accéder aussi à RustCord et à RustCore Chroma, utilise le pilote commun à huit intégrations. Vérifie son catalogue avec `rustpilot status` puis `rustpilot list dorion` ou `rustpilot list chroma`.

## Utiliser le pilote sans ouvrir la bibliothèque

Depuis la racine du projet RustApps, exécute ces commandes dans PowerShell.

```powershell
$pilot = '.\dist\pilot\rustpilot.exe'
& $pilot status
& $pilot list rustapps
& $pilot list rustapps apps.list
& $pilot rustapps apps.list rust=true
& $pilot rustapps updates.plan
& $pilot rustapps benchmarks.get
```

Le résultat de `status rustapps` distingue la disponibilité de la CLI (`online`) et la présence du processus graphique (`running`). Les commandes de lecture fonctionnent quand la fenêtre est fermée. Seule la commande explicite `start rustapps` demande l’ouverture de la bibliothèque.

Pour un filtre composé, envoie les arguments JSON par l’entrée standard. Les secrets ne doivent jamais figurer sur une ligne de commande.

```powershell
'{"query":"RustFlix","rust":true}' | & $pilot rustapps apps.list -
```

Les actions acceptées et leurs types sont définis dans `manifests\rustpilot.json`. Le pilote refuse une action si la CLI locale annonce des paramètres ou une autorisation différents du catalogue embarqué. Une opération sur un paquet reste soumise au plan exact et à l’accord explicite de l’utilisateur. Le mode de compilation d’un dépôt est réservé à l’interface de RustApps.

## MCP local

Le mode groupé se lance avec `dist\pilot\rustpilot.exe mcp`. Le mode `mcp --full` crée un outil typé par action. Ces commandes démarrent un serveur local qui attend des messages MCP sur son entrée standard. Elles ne configurent aucun client.

Pour cette variante, commence par `rustpilot_status` puis `rustpilot_catalog` avec l’application `rustapps`. Utilise ensuite `rustapps_read` ou `rustapps_write`. Les arguments d’une recherche en lecture seule ont la forme suivante.

```json
{"action":"apps.list","args":{"rust":true}}
```

RustMeeter, RustFlix, RustChrome, RustSynapse et RustSteam restent accessibles exclusivement par leurs interfaces RustPilot. Leur état et leurs lectures réutilisent le client natif d’origine avec ses chemins et sa vérification des sauvegardes. Les modifications passent par `connectors.write`, qui applique les verrouillages locaux de RustApps puis appelle la CLI RustPilot installée. Les réponses aux modifications peuvent contenir `response`, `state` et une indication de suivi. Après une opération asynchrone, relis l’état ou la file avant de conclure. Les verrouillages de RustApps ne modifient pas les autres clients qui appellent le pilote d’origine directement.

## Reconstruire et vérifier

Cette variante concerne le poste de développement disposant du projet voisin `..\CLI MCP RUST`. Les chemins privés de ses installations sont conservés à la compilation. Le pilote facultatif n’est pas destiné à une diffusion générique. L’installateur standard de RustApps et son MCP autonome ne requièrent pas ces sources.

1. Construis RustApps en Release avec ses deux exécutables.
2. Exécute `.\tools\Build-RustPilot.ps1` sous PowerShell 7 après un changement de catalogue ou de pilote. Le script travaille sur une copie minimale dans `target\rustpilot-plus`. Il vérifie les points de modification et s’arrête si les sources ont changé de manière incompatible.
3. Le script lance les tests Rust du pilote, puis vérifie les six catalogues, le statut et les deux modes MCP dans un répertoire de données isolé. Il privilégie les exécutables de `dist` et utilise ceux de `target\release` si la distribution n’est pas encore assemblée. Le SHA-256 du pilote déjà installé doit rester identique.
4. Conserve la disposition `dist\RustApps.exe`, `dist\rustapps-cli.exe` et `dist\pilot\rustpilot.exe`. Ne copie pas cette variante à la place du pilote déjà installé.
