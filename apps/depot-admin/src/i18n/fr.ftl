app-name = Depot
nav-label = Sections
nav-dashboard = Tableau de bord
nav-games = Jeux
nav-users = Personnes
nav-setup-reports = Rapports de configuration
nav-settings = Paramètres
signed-in-as = Connecté : { $username }
never = Jamais

## Actions
action-sign-in = Se connecter
action-sign-out = Se déconnecter
action-retry = Réessayer
action-scan = Analyser la bibliothèque
action-edit = Modifier
action-save = Enregistrer
action-cancel = Annuler
action-close = Fermer
action-done = Terminé
action-approve = Rendre disponible
action-clear-setup = Retirer la configuration
action-add-user = Ajouter une personne
action-create-key = Créer une clé
action-revoke = Révoquer
action-edit-access = Choisir les jeux
action-enable = Activer
action-disable = Désactiver
action-delete = Supprimer
action-copy = Copier le lien
action-copied = Copié
action-accept = Utiliser comme configuration
action-dismiss = Ignorer

## Errors
error-not_found = Cet élément n'existe plus. Actualisez la page.
error-unauthorized = Votre session a pris fin. Reconnectez-vous.
error-forbidden = Cette action n'est pas autorisée.
error-invalid_input = Vérifiez les valeurs, puis réessayez.
error-conflict = Ce nom est déjà utilisé.
error-rate_limited = Trop de tentatives. Patientez un moment, puis réessayez.
error-rate_limited-wait = Trop de tentatives. Réessayez dans { $seconds } secondes.
error-internal = Le Depot n'a pas pu terminer. Consultez son journal, puis réessayez.
error-network = Le Depot ne répond pas. Vérifiez qu'il est lancé, puis réessayez.

## Sign in
sign-in-title = Patina Depot
sign-in-description = Connectez-vous en tant que propriétaire.
sign-in-unreachable = Impossible de joindre le Depot
sign-in-refused = Nom d'utilisateur ou mot de passe incorrect.
field-username = Nom d'utilisateur
field-password = Mot de passe

## Dashboard
dashboard-error = Impossible de charger le tableau de bord
library-scanning = Analyse en cours
stat-games = Jeux
stat-library-size = Taille de la bibliothèque
stat-last-scan = Dernière analyse
files-to-hash = { $count ->
    [one] 1 fichier reste à vérifier
   *[other] { $count } fichiers restent à vérifier
}
panel-to-do = À faire
pending-none = Rien ne vous attend.
pending-review = { $count ->
    [one] 1 jeu à vérifier
   *[other] { $count } jeux à vérifier
}
pending-executable = { $count ->
    [one] 1 jeu PC n'a pas d'exécutable
   *[other] { $count } jeux PC n'ont pas d'exécutable
}
pending-setup-reports = { $count ->
    [one] 1 rapport de configuration à lire
   *[other] { $count } rapports de configuration à lire
}
panel-storage = Stockage
storage-none = Aucun dossier de stockage n'est configuré.
storage-available = Disponible
storage-free = { $free } libres sur { $total }
storage-unavailable = Inaccessible
scan-failures = { $count ->
    [one] La dernière analyse n'a pas pu lire 1 élément :
   *[other] La dernière analyse n'a pas pu lire { $count } éléments :
}
panel-activity = Personnes, 30 derniers jours
column-user = Personne
column-last-seen = Vue le
column-downloaded = Téléchargé
panel-popular = Populaires, 30 derniers jours
popular-empty = Aucun téléchargement ces 30 derniers jours.
downloaders = { $count ->
    [one] 1 personne
   *[other] { $count } personnes
}

## Games
games-filter-label = Afficher
games-filter-all = Tous
games-filter-review = À vérifier
games-filter-ready = Disponibles
games-filter-missing = Introuvables
games-search = Rechercher un jeu
games-error = Impossible de charger les jeux
games-empty = Aucun jeu pour l'instant
games-empty-help = Placez des jeux dans un dossier de stockage, avec des dossiers de plateforme et de format comme pc/native ou ps2/iso, puis analysez la bibliothèque.
games-no-match = Aucun jeu ne correspond
game-hashing = { $done } fichiers vérifiés sur { $total }
game-missing = Introuvable
game-review = À vérifier
game-needs-executable = Exécutable à choisir
game-ready = Disponible
game-edit-title = Modifier le jeu
field-title = Titre
field-version = Version
field-executable = Exécutable
field-executable-help = Le fichier que les joueurs lancent. Le premier est la suggestion de Patina.
executables-none = Ce jeu n'a aucun fichier qui ressemble à un programme.
executable-unset = Non choisi
executable-suggested = { $path } ({ $size }), suggéré
field-arguments = Arguments de lancement
field-arguments-help = Séparés par des espaces. Mettez les valeurs avec espaces entre guillemets.
field-setup = Configuration avant le premier lancement
setup-none = Aucune. Les joueurs voient une liste des installeurs que Patina trouve.
setup-winetricks = Composants Windows : { $verbs }

## People
users-description = Chaque personne a ses propres clés, une par appareil. Une clé relie un launcher à ce Depot.
users-error = Impossible de charger les personnes
users-empty = Personne pour l'instant
users-empty-help = Ajoutez une personne, puis créez une clé et envoyez-lui son lien.
add-user-title = Ajouter une personne
field-username-help = Minuscules, chiffres, points, tirets et tirets bas.
field-display-name = Nom affiché
access-all-games = Voit tous les jeux
access-some-games = { $count ->
    [one] Voit 1 jeu
   *[other] Voit { $count } jeux
}
user-disabled = Désactivé
keys-title = Clés
keys-empty = Aucune clé active. Créez-en une pour relier un launcher.
key-last-seen = Utilisée le { $date }
key-never-used = Jamais utilisée
create-key-title = Nouvelle clé pour { $name }
field-key-label = Appareil
field-key-label-help = Où la clé sert, par exemple Steam Deck ou ordinateur.
key-created-title = Clé créée
key-created-description = Envoyez ce lien à { $name }. En l'ouvrant dans Patina, son launcher est relié à ce Depot.
field-link = Lien
key-created-once = Le lien ne s'affiche qu'une fois. Le Depot ne garde qu'une empreinte de la clé.
key-created-qr = Code QR du lien
key-created-qr-hint = Scannez-le avec Patina Companion sur un téléphone pour le relier avec cette clé.
access-title = Jeux de { $name }
access-all-games-label = Tous les jeux
access-all-games-help = Inclut les jeux ajoutés plus tard.
delete-user-title = Supprimer { $name } ?
delete-user-description = Ses clés cessent de fonctionner immédiatement. Ses launchers gardent les jeux déjà installés.

## Setup reports
setup-reports-description = Les étapes lancées par les joueurs avant le premier lancement d'un jeu. Utilisez-en une comme configuration du jeu et tous les joueurs l'auront.
setup-reports-error = Impossible de charger les rapports de configuration
setup-reports-empty = Aucun rapport de configuration
setup-report-from = De { $name }, le { $date }
setup-report-deleted-user = une personne supprimée
setup-report-accept-help = Vérifiez chaque programme avant d'accepter : les joueurs lancent ces étapes sur leur ordinateur.

## Settings
settings-error = Impossible de charger les paramètres
settings-general = Général
field-depot-name = Nom du Depot
field-depot-name-help = Affiché dans les launchers reliés à ce Depot.
settings-access = Accès
field-access-mode = Qui peut joindre le Depot
access-mode-lan = Réseau domestique
access-mode-tailscale = Tailscale
access-mode-public = Internet
access-mode-lan-help = Seulement les appareils de votre réseau. Les launchers trouvent le Depot tout seuls.
access-mode-tailscale-help = Les appareils de votre tailnet, où qu'ils soient.
access-mode-public-help = Toute personne qui a une clé, de partout. Placez le Depot derrière un domaine avec un certificat reconnu.
access-mode-restart = Redémarrez le Depot pour l'appliquer. Il tourne toujours en mode : { $mode }.
settings-saved = Enregistré

## Alerts and backups
app-title = Patina Depot
panel-alerts = À vérifier
action-notify = Me prévenir sur cet ordinateur
alert-disk_low = Le disque de { $subject } est presque plein.
alert-storage_unavailable = { $subject } est illisible. Vérifiez que le disque est branché et monté.
alert-scan_failed = La dernière analyse n'a pas pu lire certains fichiers. Le panneau Stockage les liste.
alert-backup_failed = La dernière sauvegarde a échoué. Le journal du Depot indique pourquoi.
alert-import_failed = { $subject } n'a pas pu être importé. La page Imports indique pourquoi.
alert-search_unavailable = La source de recherche { $subject } ne répond pas. Vérifiez qu'elle tourne et que sa clé est correcte.
alert-downloader_unavailable = qBittorrent ne répond pas ou a refusé la connexion. Vérifiez qu'il tourne et les réglages qBittorrent du Depot.
panel-backups = Sauvegardes
backups-schedule = Toutes les { $hours } heures, en gardant les { $keep } dernières.
backups-last = Dernière sauvegarde : { $date }.
backups-none-yet = Aucune sauvegarde pour l'instant.
backups-off = Désactivées. Indiquez un dossier dans PATINA_DEPOT_BACKUP_DIR, par exemple un partage NAS, pour sauvegarder la base et le certificat.

## Platforms
platform-pc = PC
platform-switch = Nintendo Switch
platform-n3ds = Nintendo 3DS
platform-wii_u = Wii U
platform-game_cube = GameCube
platform-wii = Wii
platform-nds = Nintendo DS
platform-n64 = Nintendo 64
platform-nes = NES
platform-snes = Super Nintendo
platform-gb = Game Boy
platform-gbc = Game Boy Color
platform-gba = Game Boy Advance
platform-ps1 = PlayStation
platform-ps2 = PlayStation 2
platform-ps3 = PlayStation 3
platform-ps4 = PlayStation 4
platform-psp = PSP
platform-xbox360 = Xbox 360
platform-genesis = Mega Drive
platform-saturn = Saturn
platform-dreamcast = Dreamcast
platform-ps5 = PlayStation 5
platform-xbox_series = Xbox Series

## Imports
nav-imports = Imports
action-upload = Envoyer des fichiers
action-import = Importer
field-platform = Plateforme
field-format = Format
field-format-help = Le type de fichier que l'émulateur ouvre. Plusieurs conviennent à cette plateforme.
system-files-title = Fichiers système
system-files-help = Clés produit, firmware et BIOS du dossier système de chaque plateforme. Une personne ne les reçoit que si elle peut jouer à un jeu de cette plateforme.
system-files-error = Impossible de charger les fichiers système.
system-files-empty = Aucun fichier système pour l'instant. Importez des clés, un firmware ou un BIOS depuis Imports.
system-files-count = { $count ->
    [one] { $count } fichier
   *[other] { $count } fichiers
}
system-files-shared = Partagés avec les launchers
system-files-hashing = Calcul des sommes de contrôle
imports-version-help = Facultatif. Un jeu déjà présent sur le Depot avec une autre version reçoit celle-ci comme nouvelle version.
build-current = Version actuelle
build-previous = Version précédente
delete-build-title = Supprimer { $title } { $version } ?
delete-build-description = Les fichiers de cette version sont supprimés du stockage du Depot. Les launchers continuent de recevoir la version actuelle et chacun garde son accès.
field-import-what = Ce que c'est
imports-what-game = Un jeu
imports-dialog-title-system = Importer des fichiers système
imports-dialog-help-system = Vérifiez ce qu'est { $name }.
imports-guess-system = { $kind }, { $size }
imports-system-help = Les fichiers vont dans le dossier système de la plateforme et remplacent ce qui s'y trouve. Les launchers peuvent les télécharger s'ils ont accès à cette plateforme.
system-kind-switch_keys = Clés produit Switch
system-kind-switch_firmware = Firmware Switch
system-kind-ps2_bios = BIOS PlayStation 2
imports-description = Ajoutez des jeux en les envoyant ou en les plaçant dans le dossier d'arrivée. Le Depot décompresse les archives en sécurité et range chaque jeu dans sa propre bibliothèque.
imports-error = Impossible de charger le dossier d'arrivée.
imports-off-title = Les imports sont désactivés
imports-off-body = Indiquez dans PATINA_DEPOT_IMPORT_DIR un dossier où le Depot peut écrire, puis redémarrez le Depot.
imports-upload = Envoi
imports-upload-help = Fichiers jusqu'à { $size }. Les archives zip et 7z sont décompressées à l'import.
imports-uploading = Envoi de { $name }
imports-too-large = Le fichier dépasse la limite d'import de { $size }.
imports-inbox = Arrivées
imports-inbox-help = Les envois arrivent ici, avec les fichiers et dossiers placés dans le dossier d'arrivée du Depot. Vérifiez la proposition, puis importez.
imports-empty = Rien en attente.
imports-guess = { $title }, { $platform }, { $size }
imports-platform-unknown = plateforme inconnue
imports-importing = Décompression et rangement dans la bibliothèque
imports-importing-badge = Import en cours
imports-failed-badge = Échec
imports-verified-badge = Reconnu par empreinte
imports-failed = L'import a échoué. Le journal du Depot indique pourquoi.
imports-dialog-title = Importer un jeu
imports-dialog-help = Vérifiez ce qu'est { $name }. Le jeu attend ensuite dans Jeux que vous le rendiez disponible.
imports-choose-platform = Choisir une plateforme
imports-choose-format = Choisir un format

## Requests
nav-requests = Demandes
requests-description = Les jeux et fichiers système demandés. Acceptez ce que vous allez récupérer, puis marquez-le prêt avec le jeu correspondant : chaque personne qui l'a demandé y a accès.
requests-error = Impossible de charger les demandes
requests-empty = Aucune demande
requests-empty-help = Chacun demande des jeux depuis Découvrir dans son launcher.
requests-to-answer = À traiter
requests-in-progress = En cours
requests-closed = Terminées
pending-requests = { $count ->
    [one] 1 demande à traiter
   *[other] { $count } demandes à traiter
}
action-approve-request = Accepter
action-decline = Refuser
action-mark-ready = Marquer prêt
request-asked-by = Demandé par { $name } le { $date }
request-followed-by = { $name } le veut aussi, depuis le { $date }
request-no-followers = Plus personne ne suit cette demande.
request-reason = Raison donnée : { $reason }
request-status-requested = Demandé
request-status-approved = Accepté
request-status-searching = Recherche
request-status-found = Trouvé
request-status-downloading = Téléchargement
request-status-importing = Import
request-status-ready = Prêt
request-status-declined = Refusé
request-status-cancelled = Retiré
fulfil-title = Marquer { $title } comme prêt
fulfil-help-game = Choisissez le jeu qui répond à cette demande. Chaque personne qui l'a demandé y a accès.
fulfil-help-system = Les fichiers système sont accessibles à qui peut jouer à un jeu de la plateforme. Vérifiez d'abord que le fichier est dans le dossier système de la plateforme.
fulfil-game = Jeu
fulfil-choose = Choisir un jeu
fulfil-no-games = Aucun jeu sur le Depot pour l'instant. Importez d'abord le jeu.
decline-title = Refuser { $title } ?
decline-reason = Raison
decline-reason-help = Facultatif. Affichée à chaque personne qui l'a demandé.
user-receives-alerts = Alertes du Depot
user-receives-alerts-help = Son launcher le prévient quand le disque est presque plein, qu'un stockage est inaccessible, ou qu'une analyse, une sauvegarde ou une importation échoue.

action-search-now = Chercher maintenant
action-see-releases = Voir les versions
action-download-release = Télécharger
request-download-progress = Progression du téléchargement
acquisition-note-no_match = Aucune version n'a passé les filtres. Le Depot cherche de nouveau toutes les 6 heures, ou choisissez-en une dans Voir les versions.
acquisition-note-download_failed = Le dernier téléchargement a échoué. Cette version est bloquée et le Depot en cherche une autre.
acquisition-note-import_failed = Le téléchargement est terminé mais n'a pas pu être importé. Il attend dans Imports : importez-le là, puis marquez cette demande prête.
acquisition-note-waiting_for_review = Importé. Vérifiez le jeu dans Jeux ; la demande est prête dès que le jeu l'est.
releases-title = Versions pour { $title }
releases-description = Ce que la dernière recherche a trouvé, la meilleure d'abord. Les versions refusées disent pourquoi ; vous pouvez quand même en télécharger une.
releases-error = Les versions n'ont pas pu être chargées
releases-empty = Rien trouvé pour l'instant
releases-empty-help = Lancez une recherche, ou vérifiez dans Réglages que les sources de recherche répondent.
release-seeders = { $count } sources
release-score = Score { $score }
release-grabbed = En téléchargement
rejection-different_game = Autre jeu
rejection-wrong_platform = Mauvaise plateforme
rejection-update_only = Mise à jour seule
rejection-dlc_only = DLC seul
rejection-trainer = Trainer
rejection-crack_only = Crack ou correctif seul
rejection-not_a_game = Pas un jeu
rejection-video = Vidéo
rejection-pack = Lot de jeux
rejection-wrong_operating_system = Autre système
rejection-foreign_language = Autre langue
rejection-suspicious = Semble faux
rejection-too_small = Trop petit
rejection-too_large = Trop gros
rejection-no_seeders = Aucune source
rejection-blocked = Déjà en échec
acquisition-title = Recherche et téléchargement
acquisition-description = Les demandes de jeux acceptées sont cherchées sur ces sources et téléchargées avec qBittorrent. Réglez-les dans l'environnement du Depot ; voir .env.example.
acquisition-off = Non configuré. Ajoutez Prowlarr ou des flux Torznab, qBittorrent et un dossier d'import à l'environnement du Depot pour chercher et télécharger les demandes acceptées.
acquisition-source = { $kind } sur { $name }
acquisition-source-flaresolverr = { $kind } sur { $name }, via FlareSolverr
acquisition-kind-prowlarr = Prowlarr
acquisition-kind-torznab = Flux Torznab
acquisition-download-client = qBittorrent
acquisition-download-client-version = qBittorrent { $version }
acquisition-reachable = Répond
acquisition-unreachable = Ne répond pas
acquisition-unknown = Pas encore vérifié
acquisition-error = L'état de la recherche et du téléchargement n'a pas pu être chargé

# Modération de la discussion
nav-chat-reports = Signalements
chat-reports-description = Les messages qu'on vous a signalés. Vous ne voyez jamais une conversation, seulement ce qui a été signalé.
chat-reports-error = Impossible de charger les signalements
chat-reports-empty = Aucun message signalé
chat-report-between = De { $from } à { $to }
chat-report-dates = Envoyé le { $sent }, signalé le { $reported }
chat-report-delete = Supprimer le message
chat-report-already-deleted = L'expéditeur a déjà supprimé ce message.
chat-report-mute-help = Pour empêcher quelqu'un d'écrire, coupez sa discussion sur la page Utilisateurs, ou désactivez la discussion pour l'une de ses clés.
user-chat = Discussion
user-chat-help = Cette personne peut écrire à ses amis.
user-chat-muted-until = Coupée jusqu'au { $date } : lecture possible, envoi impossible.
action-unmute = Rétablir
action-mute-hours = { $hours ->
    [1] Couper 1 heure
    [24] Couper 1 jour
    [168] Couper 1 semaine
   *[other] Couper { $hours } heures
}
action-turn-chat-off = Désactiver la discussion
action-turn-chat-on = Activer la discussion

# Connexion Discord
nav-discord = Discord
discord-description = Les gens peuvent lier un launcher en se connectant avec Discord. Un compte Discord que vous n'avez pas encore accepté attend ici.
discord-error = Impossible de charger la connexion Discord.
discord-setup = Configuration
discord-configured = La connexion Discord est active. Dans le portail des développeurs Discord, ceci doit être la redirection OAuth2 de l'application :
discord-not-configured = La connexion Discord est désactivée. Définissez PATINA_DEPOT_DISCORD_CLIENT_ID, PATINA_DEPOT_DISCORD_CLIENT_SECRET et PATINA_DEPOT_PUBLIC_URL, puis redémarrez le Depot.
discord-requests-empty = Aucun compte Discord n'attend.
discord-request-date = Connexion le { $date }
discord-link-to = Personne
discord-new-person = Nouvelle personne
action-let-in = Accepter
user-discord = Discord
user-discord-linked = Se connecte en tant que { $name }. Ses clés restent si vous déliez le compte.
action-unlink-discord = Délier Discord

# Stockage et quotas
nav-storage = Stockage
storage-description = Où les fichiers de jeu prennent de la place, et les fichiers identiques gardés plusieurs fois.
storage-error = Impossible de charger l'usage du stockage.
storage-paths = Emplacements de stockage
storage-path-games = { $count ->
    [one] 1 jeu, { $size }
   *[other] { $count } jeux, { $size }
}
storage-platforms = Par plateforme
storage-largest = Jeux les plus lourds
storage-game-count = { $count ->
    [one] 1 jeu
   *[other] { $count } jeux
}
storage-empty = Aucun fichier de jeu pour l'instant.
storage-duplicates = Fichiers en double
storage-duplicates-none = Aucun fichier identique de 1 Mio ou plus n'est gardé deux fois.
storage-duplicates-total = Les copies en trop prennent { $size }. Supprimez une copie de son dossier de jeu, puis relancez l'analyse.
storage-duplicate-copies = { $count } copies de { $size }
action-set-quota = Limite de téléchargement
key-usage-month = { $used } en 30 jours
key-quota-day = { $used } sur { $total } par jour
key-quota-month = { $used } sur { $total } en 30 jours
quota-title = Limite de téléchargement pour { $label }
quota-help = Compte les téléchargements de cette clé depuis le Depot sur les dernières 24 heures ou les 30 derniers jours. Elle s'applique tout de suite ; un fichier déjà commencé se termine.
quota-period = Limite
quota-none = Aucune limite
quota-period-day = Par jour (24 heures)
quota-period-month = Par mois (30 jours)
quota-amount = Gigaoctets
nav-challenges = Défis
challenges-description = Des défis pour tout le Depot. Chaque personne voit les résultats dans son lanceur, avec la confidentialité de chacun et chacune. Les modérateurs et modératrices de chaque groupe lancent leurs propres défis.
challenges-error = Impossible de charger les défis
challenges-empty = Aucun défi pour tout le Depot pour l'instant.
challenges-new = Lancer un défi
field-challenge-title = Titre
field-challenge-goal = Objectif
field-challenge-game = Jeu
field-challenge-length = Durée
challenge-kind-beat_game = Terminer un jeu
challenge-kind-most_playtime = Le plus de temps de jeu
challenge-any-game = Tous les jeux
challenge-pick-game = Choisissez un jeu
challenge-days = { $count ->
    [one] { $count } jour
   *[other] { $count } jours
}
challenge-goal-beat = Terminer { $title }
challenge-goal-playtime = Jouer le plus, tous jeux confondus
challenge-goal-playtime-game = Jouer le plus à { $title }
challenge-goal-unlock = Débloquer { $achievement } dans { $title }
challenge-window = Du { $start } au { $end }
action-start-challenge = Lancer le défi
discord-bot = Bot Discord
discord-bot-description = Le bot répond aux commandes (request, status, recap, whoplays, profile) des personnes dont vous avez lié le compte Discord, et publie dans les salons que vous choisissez.
discord-bot-error = Impossible de charger le bot Discord.
discord-bot-not-configured = Le bot est arrêté. Définissez PATINA_DEPOT_DISCORD_BOT_TOKEN, ou PATINA_DEPOT_DISCORD_BOT_TOKEN_FILE pour un secret Docker, puis redémarrez le Depot.
discord-bot-connected = Connecté à Discord.
discord-bot-disconnected = Pas connecté à Discord. Vérifiez le jeton ; le Depot réessaie de lui-même.
discord-bot-language = Langue des publications
discord-bot-language-en = Anglais
discord-bot-language-fr = Français
discord-bot-activity_channel = Sessions
discord-bot-played_together_channel = Parties ensemble
discord-bot-new_games_channel = Nouveaux jeux
discord-bot-requests_channel = Demandes satisfaites
discord-bot-recaps_channel = Bilan de l'année
discord-bot-channel-hint = L'identifiant d'un salon (dans Discord, activez le mode développeur, puis clic droit sur le salon pour copier son identifiant). Vide, rien n'est publié.
discord-bot-privacy = Les publications ne montrent que ce que tout le Depot peut voir : l'activité ouverte à la communauté, et les jeux que chaque compte peut télécharger.
discord-bot-saved = Enregistré. Le bot l'applique dès sa prochaine publication.
