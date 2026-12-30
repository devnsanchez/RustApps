# Site officiel de RustApps · RustApps website

[Français](https://devnsanchez.github.io/RustApps/) · [English](https://devnsanchez.github.io/RustApps/en/) · [Discussions](https://github.com/devnsanchez/RustApps/discussions)

## Français

Depuis la racine du dépôt, exécutez `python -B docs/site/build.py _site` avec Python 3.10 ou plus récent, puis ouvrez `_site/index.html` ou `_site/en/index.html`. La génération fonctionne hors connexion, sans dépendance externe. Utilisez un répertoire de sortie vide.

- Modifiez les deux langues ensemble dans `catalog.py` et `build.py`. Chaque identifiant de fiche correspond au nom du dépôt GitHub. Gardez ces liens stables.
- Vérifiez la liste des diffusions suspendues avec le guide utilisateur. Les fiches concernées conservent leur documentation sans proposer d’installation.
- Les vidéos de `media/` illustrent des parcours fictifs. Conservez des exemples anonymes et une description textuelle de chaque parcours. Les versions anglaises traduisent les libellés de démonstration.
- Le workflow [RustApps website](../../.github/workflows/website.yml) contrôle les fichiers et les ancres, puis publie uniquement le résultat généré sur GitHub Pages depuis `main`. Le guide hors ligne reste dans [docs/index.html](../index.html).

## English

From the repository root, run `python -B docs/site/build.py _site` with Python 3.10 or later. Open `_site/index.html` or `_site/en/index.html`. Use a fresh output directory. The build works offline and needs no external packages.

- Edit both languages together in `catalog.py` and `build.py`. Keep repository names as stable fragment IDs.
- Check paused releases against the user guide. Their cards link to documentation only.
- The silent videos in `media/` use sample data. Keep demos anonymous and include a text description of each task. The English videos use translated sample screens.
- The [RustApps website](../../.github/workflows/website.yml) workflow checks assets and anchors before deploying the generated directory to GitHub Pages from `main`. The [offline guide](../index.html) remains separate.
