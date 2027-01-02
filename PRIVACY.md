# Confidentialité de RustApps pour Windows

Le bilan pour l’assistance est affiché avant partage. Il se limite au produit, à la version numérique, à l’état de son installation, du pilote, des restrictions, de la migration et de la dernière vérification. Il ne contient aucun message d’erreur brut. Aucun envoi automatique.

RustApps, développé par [devnsanchez](https://github.com/devnsanchez), gère votre bibliothèque sur ce PC. Les recherches de mises à jour ne transmettent ni l’inventaire complet ni les profils de vos applications.

## Données locales

RustApps identifie les logiciels installés et leur état d’exécution. En mode avancé, il consulte aussi le registre, les raccourcis, les paquets du Store, les projets locaux et les dossiers que vous ajoutez.

Par défaut, `%LOCALAPPDATA%\RustApps` contient la base SQLite, les réglages, les versions, les chemins locaux, les dépôts associés, les notes de publication et les caches, dont celui de WebView2. Le journal conserve jusqu’à 500 actions avec date, résultat et détail. L’historique local des comparaisons peut contenir des chemins personnels. Les nouveaux exports de mesures ne recopient ni ces chemins, ni le nom des processus, ni les notes ou le scénario. Les anciens exports peuvent contenir ces informations. Régénérez-les et relisez-les avant tout partage.

Depuis la 1.2.41, les préférences de mise à jour par application et l’historique des opérations sont enregistrés localement. Le pilote conserve les fichiers de suivi et les téléchargements de la sélection dans `%LOCALAPPDATA%\RustPilot\Updates\<application>`. Les fichiers `.part` peuvent contenir un installateur complet. Au prochain contrôle du cache du client, le pilote écarte les transferts de plus de 48 heures ou d’une autre empreinte. Les fichiers peuvent rester sur le disque jusque-là.

## Connexions et réglages

Les services contactés peuvent voir votre adresse IP, l’agent HTTP et la ressource demandée, ce qui peut révéler le logiciel ou le dépôt suivi.

- [GitHub](https://docs.github.com/fr/site-policy/privacy-policies/github-general-privacy-statement) héberge le catalogue commun des noms et icônes, actualisé environ toutes les 30 minutes pendant l’utilisation, ainsi que les publications et installateurs de la suite. RustApps vérifie sa version à l’ouverture puis toutes les six heures, même dans la zone de notification. Sur sa fiche, désactiver les mises à jour automatiques empêche l’installation automatique mais laisse les vérifications actives.
- En mode avancé, RustApps interroge les dépôts confirmés sur GitHub ou [GitLab](https://about.gitlab.com/privacy/) et les hébergeurs HTTPS des manifestes et paquets choisis. Si vous cochez **Dépôt privé → Utiliser mon identifiant Windows**, RustApps lit le jeton du dépôt dans le Gestionnaire d’identifiants et l’envoie à l’API de l’hébergeur concerné. Décochez cette option pour arrêter cet envoi. Choisissez **Dissocier** pour arrêter le suivi du dépôt.
- Dans **Mode avancé → Paramètres**, l’intervalle par défaut est de douze heures. Choisissez **Me prévenir** pour éviter les téléchargements et installations automatiques des paquets gérés. Vérifiez aussi les réglages propres à chaque fiche. La tâche Windows facultative **Vérifier même si la fenêtre est fermée** contrôle l’échéance chaque heure.
- [Microsoft](https://www.microsoft.com/fr-fr/privacy/privacystatement) fournit WebView2. Si le moteur manque, à partir de la version 1.2.11, RustApps demande votre accord avant le téléchargement depuis Microsoft. WinGet peut consulter ses sources et télécharger les mises à jour des logiciels associés. Lors des analyses de paquets, Defender peut transmettre à Microsoft des métadonnées ou des échantillons selon [vos paramètres Windows](https://learn.microsoft.com/fr-fr/defender-endpoint/cloud-protection-configure). Les logiciels tiers appliquent leurs propres politiques.

## Accès et suppression

La CLI, RustPilot et le serveur MCP local peuvent transmettre au client qui les appelle les données demandées et effectuer des actions autorisées. Vérifiez les accès de ce client avant de le connecter. Les verrouillages de RustApps ne s’appliquent pas aux autres clients de RustPilot.

**Retirer de la bibliothèque** peut simplement masquer une fiche. La désinstallation par MSI conserve vos données.

1. Désactivez la tâche Windows et le démarrage avec Windows. Quittez complètement RustApps et ses outils avant de [désinstaller RustApps](docs/INSTALLATION.md).
2. Sauvegardez ailleurs les fichiers à conserver, notamment le sous-dossier `packages` qui contient des applications portables et leurs profils. Vous pouvez ensuite supprimer `%LOCALAPPDATA%\RustApps` et le cache propre à RustApps dans `%LOCALAPPDATA%\RustPilot\Updates\rustapps`.
3. Supprimez séparément les identifiants Windows concernés et révoquez les jetons inutilisés chez leur émetteur.
