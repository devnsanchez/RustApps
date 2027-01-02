# Signature publique des mises à jour Windows

Le MSI actuellement distribué est fourni sans signature Windows. Aucun paquet ne porte la signature de SignPath Foundation. Consultez le [guide d’installation](INSTALLATION.md) et la [politique de signature](../CODE_SIGNING.md) avant de le télécharger.

Sur le canal signé décrit ci-dessous, chaque MSI doit être signé et horodaté. Le certificat de signature de code doit être reconnu par Windows. Son identité est publique et peut comporter le nom civil du développeur. La compilation de développement et les tests restent accessibles sans certificat.

## Activer la signature

1. Obtenez un certificat public de signature de code auprès d’une autorité de certification. Pour GitHub Actions, le workflow accepte [SSL.com eSigner](https://www.ssl.com/products/software-integrity/code-signing/iv/) avec accès automatisé. Utilisez un compte dédié à RustApps et une clé gérée par le service. La souscription et la validation d’identité sont des démarches séparées. Le dépôt ne les déclenche jamais.
2. Téléchargez le certificat public de signature au format DER auprès de l’émetteur. Vérifiez le nom du titulaire, la période de validité et l’usage « Signature du code ». Relevez l’empreinte SHA-256 du certificat complet. La commande suivante lit uniquement sa partie publique.

```powershell
$cert = [Security.Cryptography.X509Certificates.X509Certificate2]::new((Resolve-Path '.\signature.cer').Path)
$cert | Format-List Subject,Issuer,NotBefore,NotAfter,EnhancedKeyUsageList
$cert.GetCertHashString([Security.Cryptography.HashAlgorithmName]::SHA256)
```

3. Dans les paramètres GitHub du dépôt, réservez l’environnement `rustapps-signing` à la branche `main`. Enregistrez les éléments ci-dessous dans les emplacements indiqués. Utilisez les paramètres protégés de GitHub pour les secrets. Ne les placez jamais dans un message, le dépôt, un fichier de configuration versionné ou des arguments de commande.

| Emplacement | Nom | Valeur |
| --- | --- | --- |
| Secret d’environnement | `RUSTAPPS_ESIGNER_STORE` | Identifiant du compte de signature et mot de passe séparés par une barre verticale, au [format Jsign](https://ebourg.github.io/jsign/#esigner) |
| Secret d’environnement | `RUSTAPPS_ESIGNER_TOTP` | Secret TOTP d’automatisation en base64 fourni pour ce certificat |
| Variable du dépôt | `RUSTAPPS_ESIGNER_ID` | Identifiant du certificat eSigner, ou Credential ID |
| Variable du dépôt | `RUSTAPPS_SIGNER_SHA256` | Empreinte du certificat public sur 64 chiffres hexadécimaux, à renseigner en dernier |

4. Relancez **Paquet Windows** sur `main` sans empreinte de MSI. Les envois de code déclenchent uniquement les tests. Lancez manuellement chaque nouvelle préparation sur la révision vérifiée. La première étape exécute les tests. Si l’empreinte de référence est absente, la fabrication est ignorée. Si les autres paramètres sont absents ou si la signature échoue, la fabrication échoue sans créer de brouillon. Une exécution activée peut consommer des opérations de signature facturées par le fournisseur.
5. Contrôlez le MSI signé et ses fichiers selon le [guide du MSI](INSTALLATION.md). Le workflow ne publie jamais automatiquement un brouillon. Protégez les modifications du workflow et des outils de fabrication sur la branche principale.

## Fabrication locale

Avec PowerShell 7 sur Windows x64, installez les outils du SDK Windows dont [SignTool](https://learn.microsoft.com/fr-fr/windows/win32/seccrypto/signtool). Configurez `RUSTAPPS_SIGNER_SHA256` à partir de la même référence publique. Le mode local par défaut utilise le certificat de signature avec sa clé accessible via le magasin personnel de l’utilisateur Windows, par exemple via le fournisseur matériel de l’émetteur. Une seule correspondance valide est exigée.

Pour utiliser le même service que GitHub, rendez Java 21 disponible dans le processus de fabrication et choisissez `RUSTAPPS_SIGNING_PROVIDER=esigner`. Fournissez les trois paramètres eSigner via un gestionnaire de secrets au processus de fabrication uniquement. Jsign 7.7 est téléchargé dans `target` et vérifié par SHA-256. Le SDK Windows reste nécessaire pour la vérification.

```powershell
.\tools\Test-Signing.ps1
.\tools\Build-Update.ps1
```

Le script signe les deux composants RustPilot avant de compiler RustApps avec leurs empreintes. Il signe ensuite les copies de RustApps, de sa CLI et du script de mise à jour. WiX regroupe ces fichiers avec la licence et les notices. La signature et l’horodatage du MSI précèdent son empreinte finale. Seuls les fichiers vérifiés sont copiés dans `update-out`. Le code source et les sorties du cache Cargo restent inchangés.

## Vérification de la suite

Sur le canal signé, l’assistant refuse les installateurs des neuf clients sans signature Authenticode valide, horodatage et certificat de signature de code identique à celui de l’assistant. Ce contrôle précède la demande de fermeture et est renouvelé avant chaque tentative d’installation. Les anciennes publications non signées des autres produits deviennent donc ininstallables depuis cet assistant. Coordonnez la mise en service des paquets signés avant la diffusion large de RustApps. L’installation manuelle d’un paquet téléchargé ailleurs ne bénéficie pas de cette vérification.

Dans le pilote de développement, les anciennes versions antérieures à la transition restent soumises aux contrôles historiques. Pour les nouvelles versions, fournissez l’empreinte publique vérifiée dans `RUSTSUITE_SIGNER_SHA256`. Le binaire de distribution ignore cette variable.

## Vérification et renouvellement

RustApps 1.2.39 introduit le [catalogue signé](approvals-v1/README.md) pour les nouveaux fichiers du canal sans signature Authenticode. Les assistants déjà installés conservent leurs contrôles d’origine. La clé du catalogue et le certificat Authenticode ont des usages distincts. Aucune signature Authenticode invalide n’est acceptée par ce mécanisme.

Pour passer de la 1.2.39 ou d’une version antérieure à la 1.2.41, utilisez le [MSI officiel vérifié](INSTALLATION.md#rustapps-1241-pour-windows-x64) une fois toute alerte résolue. Depuis la 1.2.40, une mise à jour de RustApps sans signature Authenticode exige à la fois l’autorisation signée du catalogue et la correspondance exacte du MSI avec le [registre de contrôle](rustapps-msi-v1.txt). Pour les clients, l’assistant non signé contrôle les [paquets admis temporairement](INSTALLATION.md#paquets-admis-temporairement) avant toute demande de fermeture et de nouveau avant installation.

Le [banc Windows de la 1.2.41](https://github.com/devnsanchez/RustApps/actions/runs/53243159545) a validé le MSI sur une installation neuve et 23 migrations. Le [journal de la migration depuis la 1.2.40](https://github.com/devnsanchez/RustApps/actions/runs/53243159545/job/164882921122) confirme les sept fichiers installés, le profil, le diagnostic et les neuf téléchargements des clients. Aucun client n’a été installé pendant cet essai.

Le [banc Windows de la 1.2.40](https://github.com/devnsanchez/RustApps/actions/runs/53222634813) a vérifié une installation neuve et 22 migrations. Après la migration depuis la 1.2.39, il a contrôlé la copie temporaire du nouvel assistant et les neuf installateurs des clients sans les exécuter. Ce scénario utilise le MSI directement pour la migration.

Le [banc Windows de la 1.2.39](https://github.com/devnsanchez/RustApps/actions/runs/53190408442) a validé une installation neuve et 21 mises à niveau sur des machines jetables. Le scénario de migration depuis la 1.2.37 vérifie ensuite le MSI de RustFlix 1.7.0. Celui depuis la 1.2.38 vérifie les installateurs des neuf logiciels. Ces essais n’installent aucun des neuf logiciels.

Une ancienne installation non signée peut refuser la première version signée. Prévoyez une migration par MSI officiel après validation de la signature et de l’empreinte, une fois toute alerte résolue.

Le contrôle de distribution et le test GitHub exigent l’empreinte de référence. Sur un poste équipé de la version signée, l’assistant vérifie le MSI et les cinq fichiers RustApps signés avec le certificat du script installé. Les versions antérieures à la 1.2.11 ne possèdent pas cette règle. Pour la première installation signée, vérifiez l’empreinte de l’éditeur par un canal indépendant. Le contrôle Microsoft Defender reste obligatoire dans l’assistant.

Anticipez le renouvellement du certificat. Un nouveau certificat change l’empreinte, même pour le même éditeur. Avant son remplacement, prévoyez une version de transition signée par le certificat courant qui autorise explicitement la nouvelle empreinte vérifiée, ou distribuez un MSI vérifié séparément pour une mise à niveau manuelle. Une modification de variable GitHub seule ne modifie pas la confiance des installations existantes.
