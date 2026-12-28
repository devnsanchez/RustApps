# Paquets et alternatives RustApps

## Utiliser le catalogue local

Si le fichier `%LOCALAPPDATA%\rustyard\index.json` existe, RustApps peut proposer des alternatives tierces en complément des portages personnels. Cet index facultatif reste sur le poste. Une installation sans Rustyard conserve les fonctions principales de RustApps.

La recherche rapproche les noms et alias normalisés du catalogue des logiciels présents. Elle ignore les composants système, dépendances, logiciels déjà identifiés comme Rust et entrées sans support Windows x64 détecté. Le catalogue doit signaler du Rust dans le dépôt, à hauteur d’au moins 15 % du code mesuré. Ce filtre permet d’inclure des interfaces multilangages. Il ne garantit ni la qualité du logiciel ni son équivalence fonctionnelle.

Le bouton d’essai exige une publication portable identifiée sans ambiguïté, avec une taille et une empreinte SHA-256. Les installateurs tiers classiques et les paquets ambigus restent consultables sur leur dépôt. La comparaison et la migration restent séparées. Aucun remplacement automatique du logiciel d’origine n’est effectué.

Lors de la préparation, RustApps contacte GitHub pour le seul projet choisi. Il vérifie l’identité numérique du propriétaire et du dépôt, la présence de Rust, la publication stable, le nom, l’URL, la taille et l’empreinte du fichier. Le téléchargement va dans le cache local. RustApps calcule son empreinte et, pour un ZIP, identifie son exécutable sans l’ouvrir. Le manifeste attendu par l’assistant est ensuite généré dans le sous-dossier `catalogue` du profil RustApps. La préparation n’exécute aucun fichier téléchargé.

Une publication retirée, un catalogue périmé, une limite de requêtes GitHub ou une divergence d’identité peut empêcher cette vérification. Vérifiez le dépôt et les notes de publication. Les informations de GitHub ne constituent pas une signature de l’éditeur. Un manifeste produit depuis Rustyard correspond à la publication vérifiée à cet instant. Il ne permet pas de mise à jour automatique sans une source signée.

## Suivre directement un dépôt GitHub public

Choisissez le dépôt officiel, puis la variante Windows dans la publication stable. Le catalogue peut contenir plusieurs éditions. RustApps ne propose que les fichiers dont le nom désigne Windows x64, avec une taille et une empreinte SHA-256 publiées par GitHub. Les EXE doivent être marqués portables ou autonomes. Un ZIP doit contenir un seul exécutable sans installateur. La vérification du contenu du ZIP intervient après sélection et téléchargement dans le cache.

Le gestionnaire mémorise les identifiants numériques du dépôt et du propriétaire ainsi que la variante choisie. Seule la partie du nom qui correspond exactement au numéro de version peut changer. Une publication ambiguë, une autre édition, un changement de structure du ZIP ou une identité différente suspend le traitement. Les contrôles périodiques lisent les métadonnées publiques de GitHub et s’appliquent aux versions stables SemVer. Ils peuvent être temporairement limités par GitHub.

Les mises à jour GitHub directes restent soumises à confirmation. L’empreinte publique vérifie le contenu téléchargé et ne remplace pas une signature de l’éditeur. Pour une installation entièrement automatique, utilisez le manifeste signé ci-dessous.

## Distribuer une application portable

Les gabarits [EXE](../manifests/example-exe.json) et [ZIP](../manifests/example-zip.json) illustrent le [schéma JSON](../manifests/package.schema.json). Leur taille, leurs empreintes et le domaine réservé `example.invalid` sont des repères de démonstration. Ne les importez pas tels quels.

1. Copiez le gabarit adapté. Donnez à votre application un identifiant stable en minuscules, un nom, un éditeur et une version SemVer telle que `1.4.0`.
2. Précisez l’architecture, le type et le chemin relatif du point d’entrée. L’EXE doit fonctionner de façon portable. Pour un ZIP, indiquez le chemin exact de l’EXE interne. Une archive peut contenir plusieurs exécutables si son manifeste désigne explicitement le principal.
3. Renseignez les noms de détection, les fonctionnalités, les remplacements possibles et les scénarios utiles. Le nom de connecteur est descriptif. Il n’autorise pas des actions RustPilot.
4. Pour une distribution locale, placez le manifeste à côté du paquet. Pour une distribution distante, utilisez une adresse HTTPS sans secret, sans paramètres et sans fragment. Un manifeste distant ne peut référencer qu’un paquet HTTPS.
5. Générez les métadonnées à partir du fichier final. L’outil de préparation requiert Node.js sur le poste de publication. Le poste client peut s’en passer.

```powershell
node .\scripts\package-manifest.mjs .\notes-modele.json .\Notes.exe .\notes.json
```

Le script calcule la taille et l’empreinte, conserve les liens HTTPS du modèle et refuse d’écraser un manifeste existant. Si la variable d’environnement `RUSTAPPS_SIGNING_KEY_FILE` désigne un fichier privé Ed25519 PEM protégé réservé au poste de publication, le manifeste est signé. Ne distribuez jamais ce fichier et ne placez aucune clé dans les commandes, les journaux ou le dépôt.

Le contenu signé est l’objet JSON sans `signature`, avec clés triées récursivement et encodage UTF-8 compact. La clé publique brute et la signature utilisent le Base64 standard. Vérifiez la clé publique par une source indépendante avant la première inscription. L’application mémorise cette clé. Tout changement de clé, de dépôt, d’éditeur, de nom, d’architecture ou d’identité bloque le renouvellement. Seule une version SemVer strictement supérieure peut être proposée.

## Cycle de vie et récupération

Le sous-dossier `packages` du profil contient les index, le cache associé aux empreintes et les générations installées. L’application prépare et contrôle chaque nouvelle version dans un dossier isolé. L’index ne bascule qu’après vérification du point d’entrée. Une erreur de préparation conserve donc la version courante. L’action de restauration réutilise le paquet de la génération précédente et son empreinte. Préservez le cache pour permettre une restauration hors connexion.

L’installation initiale, la restauration et la désinstallation exigent un plan confirmé. Une modification du plan annule la confirmation. Seules les mises à jour portables signées peuvent être appliquées automatiquement. Le moteur reporte une opération si un processus porte le nom de l’un des exécutables portables. Il peut aussi la différer pour un logiciel homonyme. Il ne ferme aucun processus.

RustApps archive les fichiers ajoutés ou modifiés dans `packages\profiles-pkg-<id>`. Lors d’un renouvellement, les formats courants de configuration sont recopiés dans la nouvelle génération. Les autres fichiers modifiés restent dans l’archive. Les données externes du profil Windows restent en place. Pour un logiciel dont le format de profil évolue entre versions, contrôlez la compatibilité des données avant restauration.

Le mode MSI concerne les fichiers locaux dont la signature Authenticode est valide. Windows Installer conserve son interface et peut demander une élévation. Les règles de conservation des données appartiennent à l’éditeur du MSI. Il n’y a ni restauration automatique ni mise à jour silencieuse de ces MSI. Les programmes déjà installés indépendamment de RustApps restent gérés par leur mécanisme de désinstallation habituel.

## Vérification

Les tests de `src/packages.rs` utilisent des répertoires jetables. Ils couvrent l’installation d’un paquet, une mise à jour signée différée pendant l’exécution d’une copie du programme de test, la restauration, le profil conservé, les échecs de contrôle, le rejet d’un ZIP traversant les répertoires et les changements de clé. Ceux de `src/yard.rs` vérifient les correspondances et les exclusions sans accès réseau.
