# Licences et composants tiers de RustApps

La [licence MIT](LICENSE) couvre le code et la documentation d’origine de RustApps, y compris les sources du pilote embarqué développées pour cette distribution. Les œuvres de tiers conservent leurs licences, leurs mentions de copyright et, le cas échéant, leurs conditions de redistribution. Chaque logiciel géré par RustApps conserve sa propre licence.

## Ressources graphiques

- Les [licences de Lucide et Feather](assets/LUCIDE-LICENSE.txt) accompagnent les pictogrammes.
- Les [sources et attributions des icônes de la bibliothèque](assets/suite/README.md) précisent les provenances, notamment RustIfy et RustSteam sous MIT, ainsi que les références aux projets Dorion et RustSynapse. Les marques et les logos restent ceux de leurs titulaires.
- Le programme consulte le [catalogue](docs/suite-identities-v2.json) pour mettre à jour les noms et icônes. Les attributions suivent les ressources correspondantes.

## Programme et assistant de mise à jour

- Les manifestes [RustApps](Cargo.toml) et [RustPilot](pilot/Cargo.toml) et les fichiers de verrouillage [principal](Cargo.lock) et [du pilote](pilot/Cargo.lock) identifient les bibliothèques et les versions utilisées. Leurs licences restent celles des auteurs respectifs.
- Le client graphique utilise les interfaces Windows et le runtime système [Microsoft Edge WebView2](https://developer.microsoft.com/microsoft-edge/webview2/), soumis aux conditions de Microsoft. À partir de la version 1.2.11, le MSI ne redistribue plus le programme d’installation de Microsoft. Sur un PC sans runtime, RustApps peut le télécharger depuis Microsoft avec l’accord de l’utilisateur.
- Le module de mise à jour utilise [Python](https://docs.python.org/3/license.html), Tcl et Tk. [PyInstaller](https://pyinstaller.org/en/stable/license.html) fournit le chargeur avec son exception de distribution. Les versions des outils Python sont fixées dans [pilot-requirements.txt](tools/pilot-requirements.txt).
- Le MSI dépose le texte MIT dans `RustPilot\LICENSE.txt` et les notices du projet, des icônes, de Python, Tcl, Tk et PyInstaller dans `RustPilot\Python-Tcl-Tk.txt`. Ce dernier nom est conservé pour la compatibilité avec les installations précédentes.

Les [outils de développement JavaScript](package-lock.json) et les outils de fabrication et de signature ne sont pas livrés comme applications aux utilisateurs. Les programmes téléchargés séparément par la bibliothèque restent distribués par leurs éditeurs.
