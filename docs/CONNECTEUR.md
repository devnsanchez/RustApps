# Ajouter une application personnelle

Commencez par un manifeste de distribution stable dans le format décrit par [le schéma](../manifests/package.schema.json). Son champ `connector` documente l’intégration. Le chargement d’un manifeste n’accorde aucune autorisation de pilotage.

Pour créer un nouveau connecteur RustPilot, partez du [catalogue type](../examples/connecteur/rustpilot.json). Gardez ensemble la logique métier de l’application, son gestionnaire de commandes et la copie du catalogue fournie au pilote. L’exemple [handler.rs](../examples/connecteur/handler.rs) montre le contrat de lecture et d’écriture.

1. Implémentez une action `state` en lecture seule. Décrivez la version, l’état prêt et les opérations à préserver.
2. Enregistrez l’identifiant, le chemin du binaire et le canal local dans le projet RustPilot. Utilisez le transport local du pilote et ses contrôles d’identité. Le portage ne doit pas interpréter de chaîne en tant que commande système.
3. Vérifiez que le catalogue compilé et le gestionnaire traitent les mêmes paramètres et qu’une écriture échoue sur le canal de lecture. Testez le refus d’une action inconnue et la relecture après modification.
4. Testez une copie du pilote en environnement isolé. Le déploiement du pilote actif est une opération distincte. Préservez les sessions et les profils. Après intégration, la page **Pilotage Codex** lit les connecteurs publiés par `rustpilot status`. Pour relier une fiche à une installation, ajoutez sa détection par chemin vérifié et un test dans `src/inventory/suite.rs`. Associez son identifiant à son [icône d’origine](../assets/suite/README.md) et contrôlez les règles de lancement dans `src/launch.rs`.
5. Lancez `rustpilot status`, puis `rustpilot list notes` et `rustpilot notes state` avec l’identifiant réel. Une application sans canal reste visible. Aucun clic ou pilotage graphique de secours n’est utilisé.
