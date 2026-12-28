# Vérification de RustApps 1.0.1

Essais réalisés le 27 décembre 2026 sur un PC Windows x64. Le résultat d’inventaire dépend des installations présentes à la date du contrôle.

## Livraison Windows

- Première installation MSI 1.0.0 dans le profil Windows, contrôle du raccourci Démarrer et comparaison des empreintes des trois fichiers installés.
- Mise à niveau réelle avec l’utilitaire de mise à jour distinct vers la version 1.0.1. La nouvelle version était enregistrée sans redémarrage. Le programme, la CLI et le script correspondent aux fichiers de la distribution.
- Correction d’une entrée MSI en double et du démarrage concurrent sur un profil neuf. La régression d’accès SQLite est couverte par huit premières connexions simultanées, répétées sur six bases vierges.
- Le diagnostic natif WebView2 a chargé 614 entrées avec 65 lignes initiales et 54 icônes réelles. Après filtrage, la bibliothèque contenait 305 applications, dont 12 reconnues comme Rust. Les 175 dépendances et 134 composants système sont masqués par défaut.
- Le catalogue proposait 62 alternatives distinctes pour 43 logiciels. Il s’agit de suggestions. Ni la compatibilité parfaite ni un gain de consommation ne sont présumés.

## Essais fonctionnels

- Formatage Rust, Clippy strict sur toutes les cibles et tests du cœur et du modèle de connecteur. La vérification programmée a installé un paquet de test signé, restauré et épinglé la version précédente, puis désinstallé le paquet.
- Test du dépôt GitHub public Microsoft Edit. Identification et vérification de la publication, installation isolée, vérification à jour et retrait sans exécuter le programme téléchargé.
- Vérification des serveurs MCP natif et RustPilot avec la fenêtre fermée. Les 30 contrats concordent. Les lectures de la bibliothèque, du plan de mises à jour et des mesures ont réussi. L’écriture via l’outil de lecture et les appels récursifs ont été refusés.
- Test de l’interface embarquée dans Edge sans fenêtre sur une copie de la base. Recherche, filtres, fiche, thèmes, vue en grille, suggestions, comparatif, assistant et cycle d’installation et de désinstallation sur un EXE jetable. Largeurs de 560, 670, 768, 960, 1 090 et 1 340 pixels CSS. Aucun débordement horizontal constaté pour les conteneurs contrôlés. Les facteurs DPI Windows et configurations multi-écrans n’ont pas tous été essayés physiquement.

## Consommation observée

Le [diagnostic natif](../evidence/natif.json) porte sur deux fenêtres de quatre secondes, en mode caché et avec les processus descendants, dont WebView2. La mémoire privée résidente moyenne a atteint 225,9 Mio au repos et 274,7 Mio pendant l’analyse. Le CPU normalisé a atteint respectivement 0 % sur cet intervalle et 10,2 %. Le contrôle d’échéance sans mise à jour à appliquer a duré 116 ms. Une tâche permanente n’a pas été activée.

Le [comparatif C# et Rust](../evidence/benchmark.json) inclus dans l’interface a été relevé avec deux programmes jetables sur une même trame. Les 36 échantillons et les résultats sont aussi [exportés au format CSV](../evidence/benchmark.csv). Ce comparatif ne mesure aucun logiciel personnel. Une exécution dont les deux sondes n’atteignent pas la cadence prévue est rejetée et ne remplace pas l’exemple validé.

## Limites

L’exécutable et le MSI de cette distribution locale ne portent pas de signature Authenticode d’éditeur. Les mises à jour automatiques des portages exigent des manifestes signés. Les publications GitHub génériques restent soumises à confirmation. L’installation d’un MSI tiers signé, les dépôts privés avec un vrai jeton, l’accès depuis un deuxième PC et la tâche Windows persistante n’ont pas été testés sur la machine personnelle. Les sources et logiciels existants n’ont reçu aucune mise à jour de la part de RustApps pendant ces essais.
