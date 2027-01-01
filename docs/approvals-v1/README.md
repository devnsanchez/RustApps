# Catalogue des mises à jour Windows

Le code préparé pour RustApps 1.2.39 reconnaît un nouveau MSI ou EXE de la suite à partir d’une autorisation signée par produit. Une mise à jour ordinaire de RustFlix, par exemple, ne nécessite plus de recompiler RustApps. Un changement du format d’installation, du moteur multimédia contrôlé, de la clé ou du protocole peut encore nécessiter une nouvelle version de l’assistant.

**Les assistants 1.2.37 et 1.2.38 déjà installés conservent leurs limites.** Il faudra migrer une première fois vers une version qualifiée qui embarque ce contrôle, après résolution des alertes de sécurité. Consultez les [instructions d’installation](../INSTALLATION.md) et la [publication stable](https://github.com/devnsanchez/RustApps/releases/latest) pour connaître la version effectivement disponible.

## Règles de vérification

- Le pilote détermine l’offre depuis la dernière publication GitHub stable du dépôt prévu. Il reconstruit localement le nom du fichier et son URL. Le catalogue ne fournit aucune commande ni adresse de téléchargement.
- Sur le canal Authenticode, l’assistant et le paquet doivent avoir le même éditeur vérifié et un horodatage valide. Un certificat invalide, une signature partielle ou un échec du contrôle ne permettent aucun repli sur le catalogue.
- Sur le canal sans signature Authenticode, les références historiques restent limitées aux fichiers exacts déjà contrôlés. Une version supérieure exige le document signé du produit. Un remplacement différent à version identique, une version retirée et une empreinte retirée restent refusés. Pour RustCore Chroma, les nouvelles versions utilisent le programme d’installation EXE.
- Le pilote vérifie l’identité native Windows et les octets sous verrou avant toute demande de fermeture, puis renouvelle le contrôle avant chaque tentative d’installation. Une autorisation manquante, modifiée, expirée ou indisponible suspend la mise à jour.
- Pour mettre à jour RustApps lui-même depuis la 1.2.39 ou une version ultérieure compatible, le MSI sans signature Authenticode exige aussi le [registre MSI](../rustapps-msi-v1.txt), les contrôles du script de départ, de ses composants et de Microsoft Defender. Une alerte sur le paquet ou la destination bloque la procédure.

## Préparer une autorisation

Ces étapes concernent la personne chargée de la publication. Aucune clé privée n’est nécessaire sur les postes qui reçoivent les mises à jour.

1. Obtenir l’accord de diffusion de ce paquet sans signature Authenticode. Vérifier la révision, le contenu, les licences, la confidentialité, l’identité Windows, la protection antivirus et les essais d’installation et de migration sur une machine isolée. Conserver les preuves en dehors du dépôt. Arrêter en cas de doute.
2. Après publication de la version stable, retélécharger le MSI ou l’EXE exact et comparer la taille et le SHA-256 à la fabrication qualifiée. Dans le dépôt RustApps à jour, exécuter sous PowerShell 7 sur le poste de publication disposant de la clé dédiée. Remplacer les variables par les valeurs déjà vérifiées.

```powershell
./tools/Approve-SuiteRelease.ps1 -App luma -Version $version -Installer $fichier -Sha256 $empreinte -Reviewed
```

3. Relire le fichier produit dans `docs/approvals-v1/`. Mettre à jour la version affichée par le portail et, pour RustApps, le registre MSI. Contrôler et envoyer les seules modifications examinées sur la branche principale. Ne pas modifier les références historiques pour chaque mise à jour.
4. Relire les octets publics, lancer le contrôle en ligne ci-dessous, puis vérifier le téléchargement avec l’assistant distribué sur une machine d’essai, sans installer le client. Le test en ligne vérifie les métadonnées publiques des clients. Il ne valide pas à lui seul l’installation.

```powershell
$env:RUSTAPPS_CHECK_GITHUB = '1'
python -B -m unittest discover -s pilot/tests -p test_github_releases.py
```

La commande de préparation écrit un document local. Elle n’installe rien et ne publie rien. Elle exige le conteneur CNG utilisateur `RustApps.SuiteApproval.v1`, une clé de signature RSA 3072 bits non exportable dont la partie publique est intégrée au vérificateur. Cette clé ne signe aucun exécutable. Sa perte ou sa rotation nécessite une nouvelle distribution de l’assistant par une voie vérifiée. Le compte Windows qui détient la clé doit être protégé.

## Format et validité

Chaque fichier `<identifiant>.txt` contient une ligne ASCII terminée par LF. La signature RSA-PSS avec SHA-256 couvre tous les caractères jusqu’à la fin de la date d’expiration incluse. Le séparateur précédant la signature, la signature en base64 et le LF final sont exclus.

```text
RustApps-v1 identifiant dépôt version tag fichier taille sha256 émission expiration signature
```

Les dates sont en secondes Unix UTC. La validité maximale est de 90 jours. Pour une offre qui reste disponible, renouveler l’autorisation des mêmes octets avant l’échéance, après de nouveaux contrôles. Une nouvelle version remplace la ligne précédente. En cas d’alerte, retirer l’offre GitHub et son autorisation, conserver les preuves et examiner le paquet. Les caches des services en ligne peuvent retarder le retrait. Une signature déjà émise reste vérifiable jusqu’à son expiration.
