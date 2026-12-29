# Sécurité de RustApps

Cette version en préparation vise Windows x64. Le périmètre actuel est « Essais privés ». Une version plus récente sur votre PC ne doit pas être remplacée par une version antérieure.

## Signaler un problème confidentiel

Utilisez le [signalement privé GitHub](https://github.com/devnsanchez/RustApps/security/advisories/new) si cette fonction est disponible. Sinon, demandez un canal confidentiel au [mainteneur](https://github.com/devnsanchez) sans publier le détail de la faille. Ne joignez aucun profil, jeton, identifiant matériel, journal brut ni donnée personnelle.

Pour une anomalie ordinaire, indiquez la version, la version de Windows, le résultat attendu et le résultat observé avec des données fictives. Consultez la [notice de confidentialité](PRIVACY.md).

## Installation et mises à jour

Vérifiez la signature de l’éditeur, l’horodatage et l’empreinte SHA-256 de l’installateur. Une empreinte publiée seule ne prouve pas l’identité de l’éditeur. Les versions historiques peuvent être non signées. En cas d’alerte, arrêtez l’installation et laissez le fichier en quarantaine. Ne désactivez aucune protection.

La préparation d’un brouillon signé est distincte de la publication. Si un problème touche une version diffusée, le mainteneur doit suspendre sa diffusion, conserver l’empreinte, évaluer les données touchées, tester la correction et publier une version supérieure après contrôle.
