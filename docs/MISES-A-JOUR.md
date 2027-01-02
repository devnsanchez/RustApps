# Installer et mettre à jour avec RustApps 1.2.41

## Choisir le moment

Dans **Mes applications**, ouvrez le menu **…** de chaque client installé. Le réglage s’applique aux prochaines demandes.

| Mode | Téléchargement | Si le client est ouvert |
| --- | --- | --- |
| Sur demande (par défaut) | Vous lancez la mise à jour. | L’assistant peut proposer une fermeture normale au repos et une relance. |
| À ma fermeture | Vous lancez la mise à jour. | L’installation attend que vous quittiez le client. |
| Automatique | Au démarrage de RustApps, pour une nouvelle version compatible. | L’installation attend votre sortie, même lorsque le client est au repos. |

Réduire une fenêtre peut laisser le client actif près de l’horloge. Terminez votre lecture, appel, enregistrement ou transfert, puis utilisez **Quitter** dans le client. L’automatisme reste désactivé pour les premières installations et les migrations. Après une tentative automatique, vérifiez le résultat avant de redemander le même paquet. RustApps conserve son réglage de mise à jour distinct.

Les mises à jour de Discord, Steam et Spotify via WinGet ont chacune leur commande dans **…**. Mettre à jour le client Rust ne les déclenche plus.

## Installer plusieurs applications

1. Cliquez sur **Sélectionner**. La préparation relit les offres éligibles sans lancer les installateurs.
2. Cochez les installations et mises à jour souhaitées. Vérifiez la liste et les versions avant **Installer la sélection**. Utilisez **Tout mettre à jour** pour limiter le lot aux mises à jour.
3. Suivez chaque transfert. Vous pouvez limiter le débit par téléchargement, suspendre, reprendre ou annuler un transfert. Le débit et le temps restant dépendent des données effectivement reçues. Une installation Windows déjà commencée doit aller à son terme.

Les installateurs passent un par un. RustApps attend les autres opérations avant de remplacer son pilote. Traitez les migrations séparément. Si une version change entre la consultation et la confirmation, vérifiez la nouvelle offre.

## Après une coupure

**Actualiser le suivi** relit l’état des opérations. Après un redémarrage, laissez RustApps comparer les versions inscrites dans Windows, présentes sur le disque et en mémoire lorsqu’elles sont disponibles. Si Windows attend un redémarrage, terminez vos travaux avant de le faire vous-même.

**Réessayer les échecs réseau** cible les transferts concernés. Si le pilote a été interrompu, vérifiez l’offre et relancez le téléchargement. Il peut reprendre les octets conservés pendant 48 heures si l’empreinte est identique et que le serveur accepte la reprise. Le pilote vérifie le fichier complet avant l’installation. Une installation dont le résultat est incertain demande une vérification individuelle.

## Vérifier et réparer

1. Ouvrez **… → Diagnostic et réparation → Vérifier les fichiers**. Le contrôle compare les versions et les fichiers connus. Il peut signaler un fichier manquant ou modifié si une empreinte de référence est disponible.
2. En cas d’alerte, arrêtez la procédure et [consultez l’historique de protection](INSTALLATION.md#alerte-microsoft-defender). Laissez les éléments en quarantaine.
3. Pour **RustFlix, RustSynapse, RustSteam, RustRecord et RustIfy**, quittez le client puis choisissez **Préparer la réparation** si cette commande apparaît. Vérifiez la version et confirmez avec **Réparer**. La confirmation est valable cinq minutes pour une seule tentative.

La réparation utilise le même MSI Windows vérifié et se limite aux fichiers absents. Une version différente, un fichier modifié, un verrou ou une identification incertaine bloquent cette opération. Elle ne sert pas à revenir à une autre version. En cas d’échec de mise à jour, le pilote vérifie si Windows a rétabli la version précédente si les informations disponibles le permettent.

Consultez **Mode avancé → Activité** pour retrouver les étapes de l’opération et son résultat.

## Vérifications de publication

Le [contrôle du catalogue](../.github/workflows/catalogue.yml) s’exécute après une modification des autorisations, chaque lundi et sur demande. Il compare les entrées signées aux publications stables et signale les échéances à moins de 14 jours. Il n’installe aucun logiciel. La qualification du MSI teste séparément une installation neuve et les migrations sur des machines Windows temporaires.
