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
error-internal = Le Depot n'a pas pu terminer. Ouvrez Diagnostic pour voir son journal, puis réessayez.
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
field-depot-name = Nom du Depot
field-depot-name-help = Affiché dans les launchers reliés à ce Depot.
field-access-mode = Qui peut joindre le Depot
access-mode-lan = Réseau domestique
access-mode-tailscale = Tailscale
access-mode-public = Internet
access-mode-lan-help = Seulement les appareils de votre réseau. Les launchers trouvent le Depot tout seuls.
access-mode-tailscale-help = Les appareils de votre tailnet, où qu'ils soient.
access-mode-public-help = Toute personne qui a une clé, de partout. Placez le Depot derrière un domaine avec un certificat reconnu.
settings-saved = Enregistré.

## Alerts and backups
app-title = Patina Depot
panel-alerts = À vérifier
action-notify = Me prévenir sur cet ordinateur
alert-disk_low = Le disque de { $subject } est presque plein.
alert-storage_unavailable = { $subject } est illisible. Vérifiez que le disque est branché et monté.
alert-scan_failed = La dernière analyse n'a pas pu lire certains fichiers. Le panneau Stockage les liste.
alert-backup_failed = La dernière sauvegarde a échoué. Le journal dans Diagnostic dit pourquoi.
alert-import_failed = { $subject } n'a pas pu être importé. La page Imports indique pourquoi.
alert-search_unavailable = La source de recherche { $subject } ne répond pas. Vérifiez qu'elle tourne et que sa clé est correcte.
alert-downloader_unavailable = qBittorrent ne répond pas ou a refusé la connexion. Vérifiez qu'il tourne, puis testez-le dans Paramètres.
panel-backups = Sauvegardes
backups-schedule = Toutes les { $hours } heures, en gardant les { $keep } dernières.
backups-last = Dernière sauvegarde : { $date }.
backups-none-yet = Aucune sauvegarde pour l'instant.
backups-off = Désactivées. Un disque en panne ferait perdre les personnes, les clés et l'historique.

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
imports-off-body = Choisissez un dossier où le Depot peut écrire, puis redémarrez le Depot.
imports-upload = Envoi
imports-upload-help = Fichiers jusqu'à { $size }. Les archives zip, 7z et RAR sont décompressées à l'import.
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
imports-failed = L'import a échoué. Le journal dans Diagnostic dit pourquoi.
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
releases-empty-help = Lancez une recherche, ou vérifiez dans Paramètres que les sources de recherche répondent.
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
acquisition-title = Recherche et téléchargement, en ce moment
acquisition-description = Les demandes de jeux acceptées sont cherchées sur ces sources et téléchargées avec qBittorrent.
acquisition-off = Désactivé. Démarre quand un dossier d'import, qBittorrent, et Prowlarr ou un flux Torznab sont réglés et que le Depot a redémarré.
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
discord-configured = La connexion Discord est active. Dans le portail des développeurs Discord, ceci doit être la redirection OAuth2 de l'application. Elle ne sert qu'à Discord et ne lie pas de launcher :
discord-not-configured = La connexion avec Discord est désactivée. Il lui faut un identifiant d'application, un secret client et l'adresse publique.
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
discord-bot-not-configured = Le bot est arrêté. Il lui faut un jeton de bot.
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

# Page des réglages
settings-sections = Sections des réglages
settings-section-general = Général
settings-section-general-help = Le nom de ce Depot et l'endroit où les launchers le trouvent.
settings-section-access = Accès
settings-section-access-help = Qui peut se connecter, et par où.
settings-section-library = Bibliothèque et stockage
settings-section-library-help = Où sont vos jeux, et ce que chacun peut ajouter.
settings-section-imports = Imports et téléchargements
settings-section-imports-help = Où arrivent les nouveaux jeux, et ce qui cherche et télécharge ceux qu'on demande.
settings-section-metadata = Métadonnées et boutiques
settings-section-metadata-help = Tout est facultatif. Une clé réglée ici sert à tous les launchers liés, qui ne la voient jamais.
settings-section-discord = Discord
settings-section-discord-help = La connexion avec Discord, et un bot pour votre serveur. Les deux sont facultatifs.
settings-section-backups = Sauvegardes
settings-section-backups-help = Des copies de la base et du certificat. Les secrets enregistrés demandent aussi la clé des réglages, qui n'est jamais dans les sauvegardes.
settings-section-advanced = Avancé
settings-section-advanced-help = Rarement utile.
settings-search-and-download = Recherche et téléchargement
settings-search-help = Facultatif. Cherche les demandes acceptées sur vos propres indexeurs et les télécharge avec qBittorrent. Une source de recherche (Prowlarr ou Torznab), qBittorrent et le dossier d'import ne marchent qu'ensemble : remplissez-les, puis enregistrez une seule fois.
settings-layout = Réglé au démarrage du Depot
settings-layout-help = Le conteneur ou la commande de démarrage en décide. Affiché ici, sans pouvoir être changé.
settings-changed = { $count ->
    [one] 1 changement non enregistré
   *[other] { $count } changements non enregistrés
}
settings-unchanged = Rien à enregistrer.
settings-saved-restart = Enregistré. Redémarrez le Depot pour l'appliquer.
settings-refused = Non enregistré. Corrigez les champs signalés, puis enregistrez de nouveau.
field-depot-name-needed = Écrivez un nom.
setting-not-set = Non réglé
setting-not-saved = Non enregistré
setting-from-environment = Vient de l'environnement du serveur
setting-waits = Attend un redémarrage
setting-unreadable = Le Depot ne peut plus ouvrir ce secret enregistré. Saisissez-le de nouveau, ou retirez-le.
setting-clears = L'enregistrement videra ce réglage.
setting-clears-to-default = L'enregistrement reviendra à la valeur par défaut : { $value }.
setting-clears-to-environment = L'enregistrement reviendra à { $variable }, dans l'environnement du serveur.
setting-environment-stays = { $variable } règle ceci dans l'environnement du serveur. Retirez-la là-bas pour laisser ce réglage vide.
secret-set = Réglé et masqué
log-level-error = Erreurs seulement
log-level-warn = Avertissements et erreurs
log-level-info = Normal
log-level-debug = Détaillé
log-level-trace = Tout
action-replace = Remplacer
action-replace-named = Remplacer : { $name }
action-remove = Retirer
action-remove-named = Retirer : { $name }
action-keep-secret = Garder l'actuel
action-show-secret = Afficher la saisie
action-hide-secret = Masquer la saisie
action-clear-setting = Effacer
action-use-environment = Reprendre la valeur de l'environnement
action-use-address = Utiliser { $address }
proxy-seen = Un proxy a joint le Depot depuis cette adresse.
proxy-found = Un appareil de votre réseau a transmis des requêtes au Depot depuis cette adresse. Si c'est votre proxy, utilisez-la.
proxy-find = Si le Depot est derrière un proxy, ouvrez son adresse publique une fois dans un autre onglet, même si elle affiche une erreur. L'adresse utilisée par le proxy apparaît alors ici.
proxy-not-seen = Aucun proxy n'a joint le Depot depuis { $address }. Si cette adresse est fausse, personne ne peut ouvrir le Depot, vous compris, jusqu'à ce qu'il annule le changement après { $minutes } minutes.
proxy-page-stops = Le Depot ne répond alors qu'à travers le proxy : { $address } ne marchera plus. Utilisez l'adresse publique à la place.
proxy-only = Le Depot ne répond alors qu'à travers ce proxy.
action-discard = Annuler les changements
action-copy-address = Copier

# Services
service-set-up = Configuré
service-incomplete = Incomplet
service-not-set-up = Non configuré
service-how-to-key = Comment obtenir cette clé
service-how-to-set-up = Comment le configurer
service-open-page = Ouvrir { $host }
service-testing = Le Depot interroge le service.
service-test-typed = Teste votre saisie, avec les valeurs enregistrées pour le reste. Rien n'est enregistré.
service-test-fields = Corrigez d'abord les champs signalés.
service-version = Version { $version }.
action-test = Tester { $service }
discord-sign-in = Connexion avec Discord
discord-sign-in-help = Chacun peut lier un launcher avec son compte Discord une fois que vous l'avez accepté.
discord-sign-in-step-1 = Dans le portail développeur de Discord, ouvrez votre application, ou créez-en une. Le bot peut utiliser la même.
discord-sign-in-step-2 = Ouvrez OAuth2 et ajoutez cette adresse comme redirection :
discord-sign-in-step-2-no-address = Ouvrez OAuth2 et ajoutez l'adresse de redirection du Depot, qui demande l'adresse publique.
discord-sign-in-step-3 = Copiez l'identifiant client et le secret client de la même page.
discord-sign-in-step-4 = Cette adresse ne sert qu'à Discord. Pour lier un launcher, créez un lien sous Personnes, ou connectez-vous avec Discord depuis Paramètres, Depot dans le launcher.
discord-set-address = Régler l'adresse publique
discord-open-portal = Ouvrir le portail développeur de Discord
discord-open-page = Accepter des personnes et choisir les salons du bot
discord-open-settings = Ouvrir ses réglages
storage-choose-folder = Choisir un dossier
backups-choose-folder = Choisir un dossier
imports-choose-folder = Choisir le dossier d'import

# Redémarrage
restart-title = Redémarrer le Depot
restart-needed = Des changements attendent un redémarrage
restart-under-way = Le Depot redémarre
restart-description = Le Depot ferme ses connexions, puis redémarre avec les réglages enregistrés. Cela prend quelques secondes, et les launchers se reconnectent seuls.
restart-unsaved = Ce que vous avez saisi sans l'enregistrer ne fait pas partie de ce redémarrage. Enregistrez-le d'abord dans :
restart-anytime-help = Utile aussi après une réparation sur le serveur, comme un dossier qui n'était pas monté.
restart-ended-badly = Le redémarrage ne s'est pas passé comme prévu.
restart-stops-downloads = { $count ->
    [one] 1 fichier est en cours de téléchargement. Il s'arrête, et le launcher reprend ensuite.
   *[other] { $count } fichiers sont en cours de téléchargement. Ils s'arrêtent, et les launchers reprennent ensuite.
}
restart-stops-uploads = { $count ->
    [one] 1 envoi est en cours. Il s'arrête et devra être refait.
   *[other] { $count } envois sont en cours. Ils s'arrêtent et devront être refaits.
}
restart-stops-imports = { $count ->
    [one] 1 import est en cours. Le redémarrage attend qu'il soit terminé.
   *[other] { $count } imports sont en cours. Le redémarrage attend qu'ils soient terminés.
}
restart-became-busy = Un téléchargement, un envoi ou un import vient de commencer. Attendez-le, ou redémarrez quand même.
restart-confirm-after = Vous avez changé qui peut joindre le Depot. Après le redémarrage, ouvrez cette page dans les { $minutes } minutes, à l'adresse que vous utiliserez désormais. Sinon, le Depot revient à ce qui marchait avant.
restart-waiting = En attente du retour du Depot.
restart-waits-imports = { $count ->
    [one] En attente de la fin de 1 import. Le Depot redémarre juste après.
   *[other] En attente de la fin de { $count } imports. Le Depot redémarre juste après.
}
restart-waiting-help = Cette page continue seule. Vous pouvez fermer cette fenêtre en attendant.
restart-done = Le Depot est de retour.
restart-all-well = Toutes les vérifications ont réussi.
restart-look = Diagnostic a trouvé un point à regarder
restart-checking = Vérification que tout va bien.
restart-late = Le Depot ne répond plus à cette page depuis un moment.
restart-shut-out = Le Depot est de retour, mais il n'accepte plus les connexions d'ici.
restart-advice-other-address = Vous avez changé qui peut joindre le Depot : ouvrez cette page à la nouvelle adresse.
restart-advice-undone = Si personne ne l'ouvre dans les { $minutes } minutes, le Depot revient à ce qui marchait avant.
restart-advice-reload = Rechargez cette page. Le navigateur peut vous redemander d'accepter le certificat.
restart-advice-running = Sur le serveur, vérifiez que le Depot tourne et lisez son journal.
restart-advice-reset = Si un réglage est en cause, oubliez sa valeur enregistrée sur le serveur, puis redémarrez le Depot.
restart-advice-reset-names = Ce redémarrage devait appliquer : { $names }. Mettez celui qui est en cause dans la commande.
restart-advice-reset-all = Sans nom à la fin, la commande oublie tous les réglages enregistrés.
restart-advice-reset-native = Lancez-la avec le même PATINA_DEPOT_DATA_DIR que le Depot, puis relancez le Depot.
restart-advice-log = Lire le journal, avec Docker
action-restart = Redémarrer le Depot
action-restart-anyway = Redémarrer quand même
action-keep-waiting = Continuer d'attendre
action-show = Afficher

# Diagnostic
nav-diagnostics = Diagnostic
diagnostics-description = Vérifie les dossiers, les disques, les sauvegardes, l'adresse publique et chaque service, et dit comment corriger ce qui ne va pas.
diagnostics-error = Les vérifications n'ont pas pu se faire
diagnostics-first-run = Vérification en cours. Interroger chaque service peut prendre un moment.
diagnostics-running = Vérification
diagnostics-checked = Vérifié le { $date }
diagnostics-state-ok = Tout fonctionne
diagnostics-state-warning = Tout fonctionne, avec un point à regarder
diagnostics-state-problem = Il y a quelque chose à corriger
diagnostics-problems = { $count ->
    [one] 1 problème
   *[other] { $count } problèmes
}
diagnostics-warnings = { $count ->
    [one] 1 avertissement
   *[other] { $count } avertissements
}
diagnostics-passed = { $count ->
    [one] 1 vérification réussie
   *[other] { $count } vérifications réussies
}
diagnostics-open-settings = Ouvrir les réglages
diagnostics-open-named = Ouvrir où corriger : { $name }
diagnostics-details-named = Détails : { $name }
diagnostics-report-copied = Rapport copié
diagnostics-copy-by-hand = Le navigateur n'a pas permis la copie. Sélectionnez le texte et copiez-le. Il ne contient ni secret, ni nom, ni adresse.
check-state-ok = Fonctionne
check-state-warning = Avertissement
check-state-problem = Problème
action-run-again = Relancer
action-copy-report = Copier le rapport
action-details = Détails
log-title = Avertissements et erreurs récents
log-description = Les 200 derniers depuis le démarrage du Depot, écrits en anglais. Les secrets en sont retirés.
log-search = Chercher dans le journal
log-level = Niveau
log-show-all = Avertissements et erreurs
log-show-warning = Avertissements
log-show-error = Erreurs
log-level-name-warning = Attention
log-level-name-error = Erreur
log-error = Le journal n'a pas pu être chargé
log-empty = Aucun avertissement ni erreur
log-no-match = Aucune ligne ne correspond
log-show-more = Afficher { $count } de plus

# Liste de mise en route
setup-title = Mettez votre Depot en route
setup-progress = { $done } sur { $total } terminées
setup-error = La liste de mise en route n'a pas pu être chargée.
setup-optional = Facultatif
setup-step-done = Terminé
setup-step-open = À faire
setup-step-public_address = Régler l'adresse publique
setup-step-public_address-help = L'adresse que les autres appareils utilisent. Elle est dans chaque lien que vous envoyez.
setup-step-games = Ajouter vos jeux
setup-step-games-help = Choisissez le dossier qui les contient. Avec Docker, montez-le dans compose.yaml et utilisez le chemin à l'intérieur du conteneur.
setup-step-games-layout = Votre dossier est choisi. Sur le serveur, rangez-y les jeux par plateforme et format, comme pc/native/Mon jeu ou ps2/iso/Mon jeu, puis appuyez sur Analyser la bibliothèque en haut de cette page.
setup-step-backups = Activer les sauvegardes
setup-step-backups-help = Choisissez un dossier sur un autre disque pour les copies de la base.
setup-step-people = Inviter quelqu'un
setup-step-people-help = Ajoutez une personne, créez une clé et envoyez-lui son lien. Commencez par vous.
setup-step-services = Connecter des services
setup-step-services-help = Images, succès, mods et prix pour tous les launchers liés.
setup-show = Afficher la liste de mise en route sur le tableau de bord
setup-show-help = Elle disparaît seule une fois tout terminé.
action-hide = Masquer

# Pas encore de compte propriétaire
owner-title = Créez le compte propriétaire
owner-description = Ce Depot n'a pas encore de propriétaire. Seule une personne qui a accès au serveur peut créer le compte : lancez-y l'une de ces commandes.
owner-username-rule = Utilisez de 2 à 32 lettres, chiffres, points, tirets ou tirets bas.
owner-with-docker = Avec Docker, dans le dossier de compose.yaml
owner-without-docker = Sans Docker
owner-without-docker-help = Lancez-la avec le même PATINA_DEPOT_DATA_DIR que le Depot.
owner-password-help = La commande demande le mot de passe. Saisissez-le, puis appuyez sur Entrée.
owner-waiting = En attente du compte. Le formulaire de connexion apparaîtra ensuite ici.
action-copy-command = Copier
action-copy-command-named = Copier la commande : { $name }
copy-by-hand = Le navigateur n'a pas permis la copie. Sélectionnez la commande et copiez-la.

games-all-platforms = Toutes les plateformes
games-sort = Trier par
games-sort-title = Nom
games-sort-added = Ajoutés récemment
games-sort-size = Plus volumineux d'abord
game-edit-label = Modifier { $title }
tools-title = Outils
tools-help = Tout ce que contient le dossier des outils. Chaque personne qui a une clé du Depot peut le télécharger.
tools-error = Impossible de charger les outils.
tools-empty = Aucun outil pour l'instant. Importez-en un, ou placez-le dans le dossier des outils et analysez la bibliothèque.
imports-what-tool = Un outil
imports-dialog-title-tool = Importer un outil
imports-tool-help = Il va tel quel dans le dossier des outils. Chaque personne qui a une clé du Depot peut le télécharger.
imports-inbox-help-finished = Les envois et les téléchargements terminés. Les jeux que le Depot reconnaît avec certitude entrent tout seuls : dites-lui ce que sont les autres.
imports-finished-badge = Téléchargement terminé
imports-matches = De quel jeu s'agit-il ?
imports-not-recognised = Le Depot n'a pas reconnu ce nom. Écrivez le nom du jeu et choisissez sa plateforme.
action-add-magnet = Ajouter un lien magnet
magnet-title = Télécharger un lien magnet
magnet-help = Le Depot l'envoie à qBittorrent, puis importe le jeu une fois terminé.
magnet-needs-client = Connectez d'abord qBittorrent.
magnet-open-settings = Ouvrir ses réglages
field-magnet = Lien magnet
requests-search = Rechercher une demande
requests-no-match = Aucune demande ne correspond
releases-filter = Mots du nom
releases-source = Source
releases-all-sources = Toutes les sources
releases-only-accepted = Masquer les refusées
releases-no-match = Aucune version ne correspond à ces filtres
releases-sort-best = Meilleur choix
releases-sort-seeders = Plus de sources
releases-sort-newest = Plus récentes
releases-sort-smallest = Plus légères
