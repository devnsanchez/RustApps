# Performances de RustApps 1.2.5

## Périmètre

Comparaison locale du 29 décembre 2026 entre le commit `6742e8d` et les optimisations de la copie de travail. Windows x64 build 26200, Ryzen 5 5600X, Rust 1.101.0 en mode Release, Node 24.22.3 et Edge 159 sans fenêtre. Les essais utilisent des données synthétiques et un profil temporaire. Aucune intervention sur une application ouverte.

La priorité est de réduire le travail répété sans changer les résultats de la recherche, les contrôles de lancement, les confirmations d'installation ni les données enregistrées. Les mesures ne couvrent ni le démarrage de WebView2, ni le rendu GPU, ni l'inventaire Windows complet, ni les temps réseau.

## Recherche dans la bibliothèque

Le script mesure l'exécution JavaScript et la mise à jour du DOM dans une page isolée de 1 340 × 855, avec animations réduites. Chaque série comporte huit passages d'échauffement. Le tableau indique la médiane des médianes de trois passages par version, en millisecondes.

| Scénario | Mesures par passage | 611 fiches avant | Après | 3 000 fiches avant | Après |
|---|---:|---:|---:|---:|---:|
| Même groupe de 65 lignes | 40 | 4,4 | 0,3 | 4,5 | 0,4 |
| Recherche qui se précise puis s'élargit | 80 | 4,6 | 0,6 | 4,7 | 1,7 |
| Remplacement des 65 lignes | 40 | 4,5 | 4,8 | 5,0 | 5,2 |

Dans `ui/app.js`, les lignes encore valides restent dans le DOM. Un changement d'inventaire, d'identité, de tri, de présentation, de session ou de verrouillage invalide leur réutilisation. Le suivi des lignes a un léger coût lorsque la recherche remplace tous les résultats. Le test compare le contenu après chaque changement avec une reconstruction complète et vérifie aussi le bouton de lancement et l'icône.

## Inventaire, fiches et alternatives

Dans `src/inventory.rs`, un index des noms du Registre limite les rapprochements aux candidats possibles. Les vérifications de dossier, de version et d'unicité utilisent les informations à jour. Pour 500 entrées du Registre et 100 raccourcis du test, le nombre de candidats à examiner passe de 50 000 à 50. Pour 2 500 entrées et 500 raccourcis, il passe de 1 250 000 à 250. Ces décomptes découlent du jeu synthétique, qui contient une moitié de raccourcis sans correspondance.

`src/db.rs` décode les objets SQLite directement dans le tampon de lecture. Dans `src/lib.rs`, la fusion des ajouts manuels et des paquets utilise un index temporaire par identifiant et chemin. La commande `state` saute l'enrichissement des fiches. La commande `apps.get` l'effectue pour la seule fiche demandée. La base conserve son format. Dans `src/yard.rs`, l'index des applications installées garde la priorité de la première correspondance par nom ou par dépôt.

### Mesures du code Rust

Deux paires avant/après utilisent les mêmes exécutables de test Release. La référence de chaque scénario conserve le code mesuré du commit initial et utilise les mêmes sondes. Le temps processeur cumulé du processus de test est relevé avec `Process.TotalProcessorTime`. Des compilations simultanées sur ce PC ont rendu les durées réelles très variables. Par exemple, la référence d'inventaire a pris 269 puis 135 secondes au chronomètre pour un temps processeur presque identique.

| Scénario complet | CPU avant, essai 1 | CPU après | CPU avant, essai 2 | CPU après |
|---|---:|---:|---:|---:|
| Fusion et lectures de bibliothèque | 44,92 s | 9,27 s | 44,84 s | 10,19 s |
| Correspondances du catalogue Rustyard | 1,78 s | 0,09 s | 1,69 s | 0,16 s |

La baisse de 77 à 79 % du temps processeur du premier scénario porte sur l'ensemble des répétitions et inclut le cas extrême de fusion. Elle ne s'applique pas au processeur au repos ou à toutes les opérations de RustApps.

Chaque opération comprend trois passages d'échauffement. Le tableau donne les médianes de chaque essai au chronomètre, en millisecondes. La fusion inclut la copie des données de test. Pour la lecture, une fiche sur trente est également déclarée manuellement et trois fiches sur quatre ont une icône synthétique de 2 048 caractères. La comparaison du catalogue utilise 24 alternatives.

| Opération | Répétitions | Avant 1 | Après 1 | Avant 2 | Après 2 |
|---|---:|---:|---:|---:|---:|
| Fusion de 600 entrées | 11 | 63,25 | 10,82 | 63,17 | 12,00 |
| Fusion de 3 000 entrées | 11 | 15 102,41 | 62,20 | 4 081,54 | 57,23 |
| État de 595 fiches | 25 | 23,63 | 13,91 | 16,05 | 18,58 |
| Une fiche parmi 595 | 25 | 18,86 | 13,40 | 17,25 | 14,31 |
| Fiches Rust parmi 595 | 25 | 20,32 | 13,72 | 18,05 | 15,32 |
| Liste complète de 595 fiches | 25 | 20,52 | 14,57 | 22,11 | 16,37 |
| Une fiche parmi 3 000 | 25 | 488,45 | 49,34 | 312,54 | 52,26 |
| Catalogue avec 595 fiches | 15 | 16,28 | 1,26 | 15,88 | 1,44 |
| Catalogue avec 3 000 fiches | 15 | 94,34 | 6,97 | 87,99 | 4,72 |

Pour les 600 entrées, le 95e centile de la fusion passe de 243,79 à 14,19 ms puis de 194,35 à 35,32 ms. Avec onze observations, ce centile correspond au maximum. Sur la commande `state` avec 595 fiches, le sens de l'écart varie selon l'essai. Aucun gain stable n'est établi pour cette commande à cette taille.

## Échanges avec l'interface et mises à jour

Deux essais de préparation des réponses de `src/main.rs` avec un compteur d'allocations Rust donnent les mêmes résultats. Les données sérialisées sont identiques à l'octet près. Les fiches synthétiques contiennent une icône de 256 caractères.

| Réponse | Octets | Allocations ou réallocations avant | Après |
|---|---:|---:|---:|
| 595 fiches | 254 550 | 10 141 | 14 |
| 3 000 fiches | 1 287 891 | 51 029 | 17 |

Ce compteur couvre la préparation du message à envoyer à la WebView. Il ne mesure pas la mémoire totale du processus. Les lectures JSON par blocs dans `src/suite_batch.rs`, `src/packages.rs`, `src/sources.rs`, `src/yard.rs` et `src/main.rs` conservent les limites de taille existantes. Sur un fichier de progression de 8 192 octets, le lecteur Rust est sollicité deux fois contre 8 193 auparavant, lecture de fin de fichier comprise.

Le contrôle des versions réutilise jusqu'à quatre travailleurs. Un test bloque la première vérification tant que la cinquième n'a pas démarré, simule un dépôt hors ligne et vérifie qu'un téléchargement en cours est préservé. Les installations conservent leur traitement en série.

## Reproduire et vérifier

Dans une session PowerShell dédiée aux essais, depuis la racine du dépôt, les commandes suivantes utilisent un profil temporaire. Fermer cette session après les essais pour supprimer la variable de son environnement.

```powershell
$env:RUSTAPPS_DATA = (New-Item -ItemType Directory -Path ("target/test-" + [guid]::NewGuid())).FullName
cargo fmt --all -- --check
cargo clippy --locked --release --all-targets -- -D warnings
cargo test --locked --release
cargo test --locked --release --lib _costs -- --ignored --nocapture --test-threads=1
cargo build --locked --release --bins --example ui_bridge
node tests/performance.mjs
node tests/simple.mjs
node --test tests/suite-home.mjs tests/suite-updates.mjs tests/suite-identity.mjs tests/desktop.mjs tests/package-plan.mjs
node tests/native-library.mjs
node tests/mcp.mjs target/release/rustapps-cli.exe
```

Le test `tests/simple.mjs` attendait une palette monochrome sur la révision de référence. Il vérifie désormais les valeurs exactes des deux thèmes graphite et bleu présents depuis la 1.2.4. Les couleurs de l'application restent inchangées.

Vérifications réussies sur cette copie de travail, avec 90 tests Rust, les deux mesures Rust lancées séparément, 30 tests JavaScript, les contrôles du DOM et des neuf formats de fenêtre, le pont natif, le protocole MCP isolé, le formatage et Clippy. Les essais facultatifs de comparaison de processus et de téléchargement de Microsoft Edit n'ont pas été lancés.

Pour comparer avec la référence, passer son dossier `ui` en argument à `tests/performance.mjs`. Les mesures Rust s'exécutent en ajoutant les mêmes tests ignorés au code de référence. Pour revenir au comportement initial, reconstruire le code de référence dans un dossier séparé. Aucune migration de profil n'est nécessaire.
