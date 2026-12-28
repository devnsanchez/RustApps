# Mesurer et comparer sous Windows

## Préparer une comparaison

1. Ouvre les deux applications en gardant les données personnelles sauvegardées. Sélectionne leurs processus principaux dans **Comparatifs**. Le chemin de l’exécutable et le PID aident à départager les processus homonymes. RustApps ne démarre et ne ferme aucun des logiciels observés.
2. Décris une tâche reproductible, ses réglages et ses données. Pour deux lecteurs vidéo, prends le même fichier local autorisé, le même intervalle de lecture, la même résolution, le même décodage et la même sortie audio. Pour deux navigateurs, utilise des profils de test et la même page locale. Pour deux mixeurs, utilise une boucle audio de test, la même fréquence et les mêmes effets, sans perturber un mix actif.
3. Choisis une durée adaptée. Pour un travail léger, privilégie 30 à 60 secondes par fenêtre. Laisse le poste branché au secteur et évite les téléchargements, compilations et changements de mode d’alimentation pendant le test.
4. En mode guidé, suis le processus indiqué pendant chaque échauffement. Applique la charge prévue au processus sélectionné et garde l’autre au repos. Les fenêtres sont successives, dans l’ordre A–B, B–A, A–B par défaut. Le comparateur observe les applications ouvertes. Il ne peut pas garantir que deux tâches lancées manuellement sont identiques. Rejette le résultat si le travail diffère.
5. Consulte les courbes et la dispersion. Une faible différence face à une forte dispersion justifie une série plus longue. Les observations en direct servent au diagnostic sans fournir de pourcentage de gain.

## Lire le rapport

| Indicateur | Définition et limites |
|---|---|
| Mémoire | Résidence privée Windows de chaque processus, en Mio. Indisponible si le compteur Windows spécifique n’est pas accessible. Les pages partagées et la mémoire engagée ne sont pas ajoutées. |
| CPU | Variation des temps noyau et utilisateur divisée par le temps réel et le nombre total de processeurs logiques de la machine. Un zéro peut refléter la granularité du compteur, auquel cas le gain CPU reste vide. |
| Pics | Maximum des observations par fenêtre, puis médiane des maxima. Les pics entre deux échantillons peuvent échapper à la mesure. |
| E/S | Octets transférés en lecture et écriture par les processus, en Mio par fenêtre. Ces compteurs incluent plusieurs types de périphériques. Ils ne permettent pas d’isoler les octets physiques du disque. |
| Taille | Taille installée transmise par une fiche d’inventaire fiable. Une taille manquante reste vide. |
| Démarrage | Valeur ponctuelle depuis la création Windows du PID jusqu’au signal de disponibilité reçu dans les 120 secondes. Compare uniquement deux marqueurs équivalents. Le signal automatique des sondes intervient après la première trame validée. |

Une fenêtre contient un échantillon environ toutes les 500 ms. Le temps réel de chaque intervalle pondère les moyennes. RustApps additionne le processus principal et les descendants visibles, identifiés par PID et horodatage de création. Le changement de PID du processus principal invalide le test. La sélection simultanée d’un parent et de son enfant est refusée. Les services partagés hors de l’arbre et les processus terminés entre deux relevés peuvent être absents. Une cadence trop irrégulière ou un arbre partiellement inaccessible suspend le calcul des écarts. Aucun watt, trafic réseau ni usage GPU n’est estimé à partir du CPU.

Pour chaque mesure répétée, la valeur centrale est la médiane des passages et la dispersion est la médiane des écarts absolus à cette valeur. Les tailles et temps de démarrage ponctuels n’ont pas de dispersion. Une économie positive indique que la seconde application consomme moins. Une valeur négative indique un surcoût. Le pourcentage vaut `100 × (original − alternative) / original` et reste vide si la référence est nulle. L’écart absolu CPU s’exprime en points.

## Intégration

Le moteur reçoit des actions typées. Le catalogue du connecteur installé détermine celles disponibles depuis Codex.

| Action | Arguments et résultat |
|---|---|
| `processes.list` | Liste des PID accessibles, chemin, nom, version et PID parent. |
| `benchmarks.ready` | `pid` enregistre le marqueur de disponibilité pour cette instance seulement. |
| `benchmarks.start` | `mode` vaut `guided` ou `live`. Renseigne `leftPid`, `rightPid` et `scenario`. Le second PID est facultatif en direct. `seconds` accepte 1 à 120, `passes` 3 à 9, `warmup` 1 à 60 en mode guidé. Le mode direct accepte zéro seconde d’échauffement. |
| `benchmarks.status` et `benchmarks.cancel` | Suivi et demande d’annulation. Le verrou est partagé entre processus. Un test annulé ne produit aucun rapport partiel. |
| `benchmarks.get` | Les 50 derniers rapports sans données brutes, ou le rapport complet avec `id`. |
| `benchmarks.compare` | Recharge les données de comparaison à partir de `id`. |
| `benchmarks.export` | `id` et `format` valant `csv` ou `json`. Renvoie le chemin du fichier. |

L’appelant peut fournir les tailles en octets via `leftSizeBytes` et `rightSizeBytes` et les versions de secours via `leftVersion` et `rightVersion`. Le champ `comparable: false` permet d’enregistrer un scénario incompatible sans afficher de gain.

Les rapports locaux sont enregistrés dans le sous-dossier `benchmarks` du répertoire de données, les exports dans `exports`. Le JSON inclut le scénario et les chemins locaux qui peuvent révéler un nom d’utilisateur. Le CSV français exclut les chemins et le texte du scénario, et rassemble les métriques et les échantillons numériques.

## Rejouer la recette sur deux programmes jetables

Depuis la racine du dépôt, sur un poste équipé de Rust MSVC et du compilateur C# du .NET Framework 4, utilise la commande suivante.

```powershell
cargo test --locked benchmark_recipe -- --ignored --nocapture
```

Le test compile deux sondes locales temporaires avec optimisations, l’une en C#, l’autre en Rust. Elles vérifient la même somme de 2 139 095 040 sur une matrice de 4 096 × 4 096 octets, quatre fois par image à une cadence cible de huit images par seconde. Le pilote de test alterne les sondes par leur entrée standard. Le nombre de trames inclut les échauffements et la transition entre les fenêtres. La recette vérifie la cadence, trois passages par processus et 36 relevés. Les rapports anonymisés pour les chemins sont écrits dans `evidence/benchmark.json` et `evidence/benchmark.csv`. Le coût mesuré concerne ces deux exécutables de test, la machine et ce scénario précis. La taille du moteur .NET préinstallé est exclue.
