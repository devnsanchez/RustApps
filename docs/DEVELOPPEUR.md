# Construire une révision locale

Ce mode est destiné à un poste de développement équipé de Git pour Windows, de Cargo, de la chaîne de compilation requise et des dépendances déjà en cache. Les utilisateurs de paquets publiés n’en ont pas besoin.

1. Vérifie la provenance du dépôt et examine le code de la révision, en particulier les dépendances, les fichiers de configuration Cargo, les macros et les scripts de compilation. Utilise uniquement un dépôt de confiance. La compilation peut exécuter du code avec les droits de ton compte Windows.
2. Sélectionne la racine absolue du dépôt local et colle le SHA complet d’un commit vérifié. La révision doit contenir `Cargo.toml` et `Cargo.lock` à sa racine. Les noms de branches et les SHA raccourcis sont refusés.
3. Vérifie le plan et accepte explicitement la construction. Le jeton de confirmation est lié au chemin et au commit. Il est valable cinq minutes et utilisable une fois. Toute modification demande un nouveau plan.
4. RustApps exporte la révision avec `git archive` dans le sous-dossier `developer/build-…/source` de son répertoire de données. Le code non validé du dossier de travail d’origine n’est pas inclus. Seuls les fichiers suivis et exportés par Git sont disponibles. Les liens symboliques, les sous-modules à récupérer, les chemins spéciaux, les archives de plus de 100 000 entrées et les révisions décompressées dépassant 2 Gio ne sont pas pris en charge.
5. Cargo exécute `cargo build --locked --release --offline` avec un dossier cible dédié. Le résultat se trouve dans `target/release` à côté du dossier source exporté. Le journal `compilation.log` est conservé localement. Un échec dû à une dépendance absente nécessite de préparer le cache local avant de recommencer.

Le répertoire séparé évite de changer le dépôt d’origine pendant la préparation de la compilation. Il ne limite pas les droits du code compilé. L’option hors ligne concerne les téléchargements de Cargo. Un script de compilation peut accéder aux fichiers et au réseau de l’utilisateur. Pour un code incertain, utilise une machine virtuelle isolée. Aucun binaire obtenu n’est lancé, installé ou publié automatiquement.
