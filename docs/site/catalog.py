"""Public names match the repository and the website's permanent fragment IDs."""

# name, group, introduction (FR / EN), prerequisite or example (FR / EN)
APPS = [
    (
        "RustApps", "desktop",
        "Installez les applications de la suite et retrouvez celles qui sont ouvertes.",
        "Install apps from the suite and see which ones are running.",
        "Dans Mes applications, ouvrez le filtre À vérifier pour retrouver les versions à confirmer. Le premier démarrage peut nécessiter WebView2.",
        "In My apps, use the Needs checking filter to find versions that still need confirmation. First launch may require WebView2.",
    ),
    (
        "RustChrome", "desktop",
        "Regroupez les fenêtres et les onglets d’un projet dans un même espace.",
        "Keep a project’s browser windows and tabs together in a workspace.",
        "Enregistrez un espace pour rouvrir vos pages épinglées et vos groupes d’onglets. Ce navigateur basé sur Chromium fonctionne sans compte.",
        "Save a workspace to reopen pinned pages and tab groups together. This Chromium-based browser works without an account.",
    ),
    (
        "RustMeeter", "media",
        "Baissez le volume du jeu sans modifier celui de votre appel.",
        "Turn down your game without turning down your call.",
        "Choisissez les pistes à envoyer au casque ou au micro virtuel. Certaines fonctions de routage nécessitent un pilote audio compatible.",
        "Choose which tracks go to your headphones or virtual microphone. Some routing features require a compatible audio driver.",
    ),
    (
        "RustCore Chroma", "hardware",
        "Prévisualisez l’éclairage de votre PC et suivez ses températures.",
        "Preview your PC lighting and keep an eye on temperatures.",
        "Sur Windows 11 x64, les réglages dépendent des contrôleurs et des sondes reconnus. Le service de lecture des sondes CPU nécessite les droits administrateur à l’installation.",
        "On Windows 11 x64, settings depend on the controllers and sensors detected. Installing the CPU sensor service requires administrator rights.",
    ),
    (
        "RustSynapse", "hardware",
        "Personnalisez les touches, la sensibilité et l’éclairage de vos périphériques Razer.",
        "Customize keys, sensitivity and lighting on your Razer devices.",
        "Vérifiez la compatibilité du modèle et du mode de connexion avant de modifier un profil de souris, de clavier ou de dock.",
        "Check your model and connection type before changing a mouse, keyboard or dock profile.",
    ),
    (
        "RustFlix", "media",
        "Parcourez votre bibliothèque Plex et reprenez un épisode là où vous l’avez laissé.",
        "Browse your Plex library and pick up an episode where you left off.",
        "Il vous faut un compte et un serveur Plex accessible. Vous pouvez télécharger les épisodes autorisés pour les regarder hors connexion.",
        "You need a Plex account and access to a server. Download eligible episodes to watch offline.",
    ),
    (
        "RustCord", "desktop",
        "Retrouvez Discord Web avec les menus en français et les réglages de partage.",
        "Use Discord Web with French menus and screen sharing controls.",
        "Discord interdit les modifications de son client. Le guide de ce projet indépendant présente les réglages de partage avec des données fictives.",
        "Discord prohibits modifications to its client. This independent project’s guide illustrates sharing settings with sample data.",
    ),
    (
        "RustSteam", "desktop",
        "Séparez les bibliothèques et les téléchargements de vos comptes Steam.",
        "Keep each Steam account’s library and downloads separate.",
        "Chaque profil conserve ses préférences. Certains jeux nécessitent le client Steam officiel. Consultez les conditions de Valve avant de connecter un compte.",
        "Each profile keeps its own preferences. Some games require the official Steam client. Review Valve’s terms before connecting an account.",
    ),
    (
        "RustIfy", "media",
        "Préparez vos playlists Spotify et choisissez où les écouter.",
        "Queue your Spotify playlists and choose where they play.",
        "Ce projet indépendant ne dispose pas d’une autorisation écrite de Spotify. Consultez la politique développeur et les limites décrites dans le guide.",
        "This independent project has no written approval from Spotify. Review the developer policy and the limitations in the guide.",
    ),
]

GUIDE_ONLY = {
    "RustCord": "https://discord.com/safety/platform-manipulation-policy-explainer",
    "RustSteam": "https://store.steampowered.com/subscriber_agreement/",
    "RustIfy": "https://developer.spotify.com/policy",
}
