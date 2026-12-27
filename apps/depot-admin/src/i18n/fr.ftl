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
action-delete-build = Supprimer cette version
action-delete-game = Supprimer le jeu
delete-game-title = Supprimer { $title } ?
delete-game-description = { $builds ->
    [one] Ses fichiers sont supprimés définitivement du stockage du Depot et plus personne ne peut le télécharger.
   *[other] Ses { $builds } versions et tous leurs fichiers sont supprimés définitivement du stockage du Depot et plus personne ne peut le télécharger.
}
delete-game-installed = Les copies déjà installées continuent de fonctionner. Pour garder les fichiers, masquez plutôt le jeu.
delete-game-missing = Ses fichiers sont introuvables : il quitte seulement la liste. S'ils sont sur un disque absent, il revient avec le disque.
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
setup-step-games-layout = Votre dossier est choisi. Sur le serveur, rangez-y les jeux par plateforme et format, comme pc/native/Mon jeu ou ps2/iso/Mon jeu, puis appuyez sur Analyser la bibliothèque en haut de cette page. Les jeux d'un autre disque ou partage entrent tout seuls : ajoutez leur dossier dans Import d'un disque.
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

# Navigation on a phone
action-open-menu = Ouvrir le menu
action-close-menu = Fermer le menu

# Import from a disk
nav-disks = Import d'un disque
disks-description = Ajoutez un dossier plein de jeux. Le Depot le parcourt, range chaque jeu qu'il connaît à sa place dans la bibliothèque et trouve ses images et sa description, tout seul. Il continue avec ce que vous ajoutez plus tard.
disks-error = Impossible de charger les disques
disks-empty = Aucun disque
disks-empty-help = Choisissez un dossier de vos partages. L'importation démarre toute seule.
disks-promises = Comment ça marche
disks-promise-automatic = Les jeux reconnus avec certitude sont déplacés tout seuls. Seuls les autres attendent votre réponse.
disks-promise-checked = Un jeu ne quitte le disque qu'une fois sa copie dans la bibliothèque vérifiée. Annuler le remet à sa place.
disks-promise-saves = Les sauvegardes, les cartes mémoire et les copies de consoles ne sont jamais touchées.
disks-promise-pause = Mettez un disque en pause quand vous voulez. Ce qui est déjà importé reste dans la bibliothèque.
action-add-disk = Ajouter un dossier
action-notify-disk = M'avertir quand c'est fini

# Import from a disk: first start
disk-start-title = Montrez vos partages au Depot, une seule fois
disk-start-why = Le Depot tourne dans un conteneur et ne voit que ce que vous lui donnez. Ajoutez une fois à compose.yaml le dossier qui contient tous vos partages. Ensuite, chaque dossier se choisit dans cette page.
disk-start-folder = Dossier du serveur qui contient vos partages
disk-start-folder-help = Le Depot ne lit que les dossiers que vous ajoutez ensuite. Le reste n'est jamais ouvert : cette page montre des noms de dossiers, aucun nom de fichier.
disk-start-volume = Ajoutez ceci sous volumes dans compose.yaml
disk-start-volume-help = Avec rslave, les partages montés plus tard ou à la demande apparaissent aussi.
disk-start-apply = Appliquez-le
disk-start-apply-help = Lancez ceci dans le dossier de compose.yaml, puis rechargez cette page.
disk-start-rights = Pour déplacer des jeux, l'utilisateur dont l'ID est 10001 doit pouvoir écrire dans les dossiers. Avec un accès en lecture seule, les jeux sont copiés.
disk-start-imports-off = Il faut d'abord un dossier où ranger les jeux importés.

# Choosing a folder
folders-top = Partages
folders-place = Où vous êtes
folders-search = Chercher dans ce dossier
folders-loading = Ouverture du dossier. Un partage en veille peut prendre un moment.
folders-count = { $count ->
    [one] { $count } dossier.
   *[other] { $count } dossiers.
}
folders-count-matching = { $count ->
    [one] { $count } dossier correspond.
   *[other] { $count } dossiers correspondent.
}
folders-free = { $size } libres.
folders-error = Impossible d'ouvrir ce dossier
folders-empty = Aucun dossier ici
folders-no-match = Aucun dossier ne correspond
folders-truncated = Il y a plus de dossiers que cette liste ne peut en montrer.
folders-unreadable = Illisible
folder-use-library = Bibliothèque
folder-use-tools = Outils
folder-use-import = Dossier d'importation
folder-use-finished = Téléchargements terminés
folder-use-backup = Sauvegardes
folder-use-data = Données du Depot
folder-use-disk = Ajouté sous le nom { $name }
action-folder-up = Remonter
action-browse = Parcourir
action-browse-add = Parcourir et ajouter
action-browse-named = Parcourir : { $name }
action-use-this-folder = Utiliser ce dossier
folder-not-writable = Le Depot ne peut pas écrire ici. Donnez l'accès en écriture à l'utilisateur dont l'ID est 10001, ou choisissez un autre dossier.
folder-is-disk = Des jeux sont importés depuis ce dossier. Choisissez-en un autre, sinon le Depot importerait ses propres jeux.
folder-change-storage_paths = Aucun fichier n'est déplacé. Les jeux d'un dossier retiré de cette liste restent sur le disque et apparaissent comme manquants jusqu'à ce que vous remettiez le dossier.
folder-change-released_dir = Les nouveaux jeux vont dans le nouveau dossier. Ceux de l'ancien dossier y restent et restent dans la bibliothèque : l'enregistrement ajoute ce dossier aux dossiers de stockage.
folder-change-import_dir = Ce qui attend dans l'ancien dossier d'arrivée y reste et n'est plus affiché. Les jeux déjà importés restent dans la bibliothèque : l'enregistrement ajoute leur dossier aux dossiers de stockage si nécessaire.
folder-change-tools_dir = Les outils et fichiers système de l'ancien dossier y restent et ne sont plus affichés. Déplacez-les dans le nouveau dossier pour les garder.

# Adding a disk
add-disk-title = Ajouter un dossier plein de jeux
add-disk-help = Ouvrez le dossier qui contient les jeux, puis ajoutez-le. L'importation démarre aussitôt.
add-disk-open-first = Ouvrez d'abord un dossier.
add-disk-used = Le Depot utilise déjà ce dossier.
add-disk-refused = Ce dossier ne peut pas être ajouté. Le Depot ne peut pas le lire, ou il contient un dossier déjà utilisé, ou il se trouve dans l'un d'eux.
add-disk-starts-move = Les jeux reconnus avec certitude sont déplacés tout seuls dans la bibliothèque, dès maintenant.
add-disk-starts-copy = Les jeux reconnus avec certitude sont copiés tout seuls dans la bibliothèque, dès maintenant.
add-disk-left-alone = Ce dossier contient des choses qui ne seront pas touchées :
add-disk-name = Nom du disque
add-disk-name-help = Si un autre disque porte déjà ce nom, donnez-lui le sien.
action-add-this-folder = Ajouter ce dossier

# One disk
disk-unavailable = Inaccessible
disk-paused = En pause
disk-moves = Déplace les jeux
disk-copies = Copie les jeux
disk-read-only = Lecture seule
disk-read-only-help = Le Depot peut lire ce dossier mais pas y écrire. Il ne peut pas en retirer les jeux : il les copie.
disk-now-unavailable = Ce dossier est illisible pour le moment. L'importation reprend toute seule dès son retour.
disk-now-scanning = { $count ->
    [one] Parcours du dossier : { $count } fichier jusqu'ici
   *[other] Parcours du dossier : { $count } fichiers jusqu'ici
}
disk-now-moving = Déplacement de { $title }
disk-now-copying = Copie de { $title }
disk-now-paused = En pause. Rien n'est déplacé tant que vous ne reprenez pas.
disk-now-starting = Sur le point de démarrer
disk-now-ready = { $count ->
    [one] { $count } jeu est le prochain à entrer
   *[other] { $count } jeux sont les prochains à entrer
}
disk-now-done = À jour. Dernier parcours : { $date }.
disk-next-scan = Prochain parcours : { $date }.
disk-progress = { $done } sur { $total }, { $size } sur { $all }
disk-count-imported = { $count ->
    [one] { $count } importé
   *[other] { $count } importés
}
disk-count-questions = { $count ->
    [one] { $count } question
   *[other] { $count } questions
}
disk-count-failed = { $count ->
    [one] { $count } échec
   *[other] { $count } échecs
}
disk-count-duplicates = { $count ->
    [one] { $count } copie en plus
   *[other] { $count } copies en plus
}
disk-count-left-alone = { $count ->
    [one] { $count } non touché
   *[other] { $count } non touchés
}
action-pause = Pause
action-continue = Reprendre
action-stop = Arrêter
action-look-again = Parcourir
action-disk-options = Options

# Options of a disk
disk-options-title = Options de { $name }
disk-mode = Ce que deviennent les jeux
disk-mode-move = Les déplacer
disk-mode-move-help = Un jeu quitte ce dossier une fois sa copie dans la bibliothèque vérifiée.
disk-mode-copy = Les copier
disk-mode-copy-help = Ce dossier reste tel quel. Les jeux prennent deux fois la place.
disk-skipped = Dossiers à ignorer
disk-skipped-help = Le Depot n'y regarde jamais.
action-skip-folder = Choisir un dossier à ignorer
action-stop-skipping = Ne plus ignorer { $folder }
skip-folder-title = Ignorer un dossier
skip-folder-help = Ouvrez le dossier de { $name } où le Depot ne doit pas regarder.
skip-folder-open-first = Ouvrez d'abord le dossier à ignorer.
action-skip-this-folder = Ignorer ce dossier
disk-forget-help = Oublier le disque arrête son importation. Aucun fichier n'est touché, et les jeux importés restent dans la bibliothèque.
action-forget-disk = Oublier ce disque
action-forget-disk-confirm = Appuyer encore pour l'oublier

# What was found on a disk
disk-items-search = Chercher par nom
disk-items-error = Impossible de charger cette liste
disk-items-none = Rien ici.
action-show-more = Afficher plus
disk-kind-game = Jeu
disk-kind-update = Mise à jour
disk-kind-dlc = DLC
disk-kind-system = Fichiers système
disk-kind-tool = Outil
disk-goes-with = pour { $title }
disk-questions-title = { $count ->
    [one] 1 élément attend une réponse
   *[other] { $count } éléments attendent une réponse
}
disk-questions-help = Répondez quand vous voulez : rien d'autre n'attend. Ce que vous nommez est importé aussitôt.
disk-question-folder = { $count ->
    [one] { $folder }, { $count } élément
   *[other] { $folder }, { $count } éléments
}
disk-question-select = Sélectionner { $name }
action-it-is = C'est { $title }
action-something-else = C'est autre chose
action-say-what = Dire ce que c'est
action-leave-alone = Ne pas toucher
disk-answer-system-help = Les fichiers vont dans le dossier système de la plateforme. Les launchers peuvent les télécharger s'ils ont accès à cette plateforme. Des fichiers système déjà présents ne sont jamais remplacés.
disk-answer-title = Qu'est-ce que c'est ?
disk-answer-help = Dites ce qu'est { $name }. Il est ensuite importé aussitôt.
format-folder = Dossier
disk-selected = { $count ->
    [one] { $count } sélectionné
   *[other] { $count } sélectionnés
}
action-use-suggested = { $count ->
    [one] Importer { $count } avec son nom suggéré
   *[other] Importer { $count } avec leur nom suggéré
}
action-clear-selection = Vider la sélection
disk-selected-unknown = { $count ->
    [one] { $count } d'entre eux a besoin de sa propre réponse, ou d'une plateforme.
   *[other] { $count } d'entre eux ont besoin de leur propre réponse, ou d'une plateforme.
}
disk-failures-title = { $count ->
    [one] { $count } n'a pas pu être importé
   *[other] { $count } n'ont pas pu être importés
}
disk-failures-help = Leurs fichiers sont toujours sur le disque, comme avant.
disk-duplicates-title = { $count ->
    [one] { $count } existe en plusieurs exemplaires
   *[other] { $count } existent en plusieurs exemplaires
}
disk-duplicates-help = Déjà dans la bibliothèque, ou en plusieurs copies sur le disque. Aucune n'est supprimée.
disk-already-there = La bibliothèque a déjà ce jeu. Si c'en est un autre, dites ce que c'est.
disk-same-as = Autres copies sur le disque :
action-import-this-copy = Importer cette copie
disk-left-alone-title = { $count ->
    [one] { $count } élément non touché
   *[other] { $count } éléments non touchés
}
disk-left-alone-help = Ils restent sur le disque tels quels.
action-ask-again = Me redemander
action-it-is-a-game = C'est un jeu
left-alone-console_backup = Copies de consoles, cartes mémoire, clés et sauvegardes
left-alone-console_backup-help = Ils appartiennent à une console. Le Depot ne les déplace ni ne les ouvre jamais.
left-alone-media = Films, séries et musique
left-alone-media-help = Ce ne sont pas des jeux.
left-alone-game_missing = Mises à jour, DLC et licences sans leur jeu
left-alone-game_missing-help = Ils entrent tout seuls dès que leur jeu est là.
left-alone-not_finished = Fichiers incomplets
left-alone-not_finished-help = Encore en cours d'écriture, ou abîmés. Le Depot les regarde à nouveau tout seul.
left-alone-program = Émulateurs et autres programmes
left-alone-program-help = Ce ne sont pas des jeux.
left-alone-in_parts = Jeux coupés en plusieurs fichiers
left-alone-in_parts-help = Réunissez les morceaux en un seul fichier, et le jeu entre tout seul.
left-alone-not_playable = Jeux qu'aucun émulateur ne peut lancer
left-alone-not_playable-help = Chiffrés, par exemple. Une copie déchiffrée entre toute seule.
left-alone-by_owner = Laissés de côté par vous
left-alone-by_owner-help = Vous avez demandé de ne pas y toucher.

# History of a disk
disk-history-title = Ce qui a été importé
disk-history-help = D'où vient chaque jeu et où il est maintenant. Annuler le remet à sa place.
disk-history-empty = Rien n'a encore été importé
disk-history-empty-help = Les jeux apparaissent ici à leur arrivée.
disk-history-filter = Disque
disk-history-all = Tous les disques
disk-move-moving = En route
disk-move-undoing = Retour en cours
disk-move-undone = Remis à sa place
disk-move-failed = Échec
disk-move-copied = Original conservé
disk-move-from = De
disk-move-to = vers
action-undo = Annuler
action-undo-named = Annuler l'importation de { $title }

# Disks elsewhere
pending-disk-questions = { $count ->
    [one] { $name } : { $count } jeu a besoin d'un nom
   *[other] { $name } : { $count } jeux ont besoin d'un nom
}
pending-disk-failures = { $count ->
    [one] { $name } : { $count } élément n'a pas pu être importé
   *[other] { $name } : { $count } éléments n'ont pas pu être importés
}
disk-notice-title = { $name } est à jour
disk-notice-imported = { $count ->
    [one] { $count } de plus dans la bibliothèque.
   *[other] { $count } de plus dans la bibliothèque.
}
disk-notice-questions = { $count ->
    [one] { $count } question attend.
   *[other] { $count } questions attendent.
}

# Metadata
metadata-title = Images et descriptions
metadata-help = Trouvées par le Depot lui-même pour chaque jeu qui arrive.
metadata-error = Impossible de charger l'état des descriptions.
metadata-loading = Chargement
metadata-running = Recherche des jeux
metadata-described = { $count ->
    [one] { $count } décrit sur { $total }
   *[other] { $count } décrits sur { $total }
}
metadata-pictures = { $count } avec images sur { $total }
metadata-unrecognised = { $count ->
    [one] { $count } non reconnu
   *[other] { $count } non reconnus
}
metadata-failed = { $count ->
    [one] Un service n'a pas répondu pour { $count } jeu. Le Depot redemande tout seul.
   *[other] Un service n'a pas répondu pour { $count } jeux. Le Depot redemande tout seul.
}
metadata-finished = Dernière recherche : { $date }.
action-scan-metadata = Chercher ce qui manque
action-scan-metadata-whole = Rechercher tous les jeux
games-filter-unrecognised = Non reconnus
games-all-recognised = Tous les jeux sont reconnus
games-unrecognised-first = { $count ->
    [one] Seul le premier est affiché.
   *[other] Seuls les { $count } premiers sont affichés.
}
pending-unrecognised = { $count ->
    [one] { $count } jeu n'a pas été reconnu
   *[other] { $count } jeux n'ont pas été reconnus
}
metadata-about = À propos du jeu
metadata-state-waiting = En attente de recherche
metadata-state-recognised = Reconnu
metadata-state-chosen = Choisi par vous
metadata-state-unrecognised = Non reconnu
metadata-state-failed = Un service n'a pas répondu
metadata-next-try = Le Depot redemande le { $date }.
metadata-nothing = Pas encore de description.
metadata-release-date = Sortie
metadata-genres = Genres
metadata-genres-en = Genres en anglais
metadata-genres-fr = Genres en français
metadata-developers = Développeurs
metadata-publishers = Éditeurs
metadata-rating = Critiques
metadata-age-ratings = Classification par âge
metadata-description-en = Description en anglais
metadata-description-fr = Description en français
metadata-own-help = Ce que vous écrivez remplace ce qui a été trouvé. Un champ vide montre ce qui a été trouvé, et aucune recherche ne change vos mots.
metadata-lists-help = Séparez les genres et les noms par des virgules.
metadata-game-error = Impossible de charger ce que l'on sait de ce jeu
metadata-service-steam = Steam
metadata-service-igdb = IGDB
metadata-service-steamgriddb = SteamGridDB, images seulement
action-wrong-game = Mauvais jeu ?
wrong-game-title = Quel jeu est { $title } ?
wrong-game-tabs = Comment corriger
wrong-game-tab-match = Choisir le jeu
wrong-game-tab-edit = Modifier à la main
wrong-game-help = Choisissez le bon. Ses images et sa description remplacent les actuelles, et les fichiers restent où ils sont.
wrong-game-search = Nom à chercher
wrong-game-no-match = Aucun jeu avec un nom proche. Essayez une autre orthographe, ou modifiez à la main.
wrong-game-current = Actuel
action-search = Chercher
action-choose = Choisir
action-choose-named = Choisir { $title }
action-no-match = Aucun de ceux-ci
action-automatic-match = Laisser le Depot choisir
disk-conflict = Le Depot ne peut pas faire cela maintenant : le disque est peut-être absent, ou un jeu est en route. Réessayez dans un instant.
folders-conflict = Ce dossier est absent pour le moment, ou le Depot ne peut pas le lire. Son partage est peut-être en veille : réessayez dans un instant.
add-disk-conflict = Ce dossier ne peut pas être utilisé. Un autre disque porte peut-être le même nom, ou le Depot utilise déjà ce dossier ou ne peut plus y accéder.
disk-pausing = En pause. Le jeu en route est terminé d'abord.
alert-disk-import_failed = Certains jeux de { $subject } n'ont pas pu être importés. La page Import d'un disque dit pourquoi.
disk-undo-conflict = Impossible de le remettre à sa place pour le moment : son disque est absent, autre chose a pris sa place, ou le jeu a reçu des mises à jour ou des DLC depuis. Annulez d'abord ceux-ci.
metadata-needs-igdb = Sans clé IGDB, les jeux de Nintendo et ceux des consoles plus anciennes sont rarement reconnus. La clé est gratuite.
action-add-igdb-key = Ajouter la clé

# Why a disk or one of its games waits, and what to do
disk-problem-no_space = Le disque de la bibliothèque est plein. Libérez de la place, et l'import reprend tout seul.
disk-problem-library_away = Le dossier de la bibliothèque est absent, ou son partage n'est pas monté. Rien n'est déplacé avant son retour. Ce dossier-ci va bien.
disk-problem-torrent_client_away = qBittorrent ne répond pas, et il écrit peut-être encore dans ces fichiers. L'import reprend à son retour.
disk-problem-torrent_paths = Le Depot ne sait pas quels fichiers qBittorrent utilise ici. Les jeux en cours de téléchargement attendent, et les jeux partagés sont copiés. Vérifiez les dossiers de qBittorrent dans les réglages.
disk-problem-destination_taken = La bibliothèque contient déjà quelque chose sous ce nom. Donnez un autre nom à ce jeu, ou laissez-le.
disk-problem-source_changed = Les fichiers ont changé en route. Le Depot les regarde à nouveau tout seul.
disk-problem-source_taken = Autre chose se trouve maintenant à la place des fichiers sur le disque. Déplacez-le, puis réessayez.
disk-problem-file_missing = Un fichier n'est plus là. Parcourez à nouveau le dossier.
disk-problem-copy_differs = La copie n'était pas identique à l'original, donc rien n'a été déplacé. L'un des disques est peut-être en panne.
disk-problem-not_writable = Le Depot ne peut pas écrire dans la bibliothèque ou sur ce disque. Donnez l'accès en écriture à l'utilisateur d'ID 10001.
disk-problem-protected = L'archive contient la sauvegarde ou les clés d'une console. Le Depot n'y touche jamais.
disk-problem-archive_damaged = L'archive est abîmée, ou ne peut pas être décompressée sans risque.
disk-problem-library_changed = Les fichiers de la bibliothèque ne sont plus ceux qui y ont été mis. Rien n'a été supprimé.
disk-problem-has_more = Ce jeu a reçu des mises à jour ou des DLC depuis. Annulez-les d'abord.
disk-problem-files_kept = Certains fichiers n'ont pas pu revenir sur le disque. Ils sont à l'abri dans un dossier caché de la bibliothèque, indiqué sur cette page.
disk-problem-interrupted = Le Depot a été arrêté en route. Les fichiers sont revenus, et repartent tout seuls.
disk-problem-disk_silent = Le disque a cessé de répondre. Le Depot réessaie tout seul.
disk-problem-unreadable = Le Depot ne peut pas lire ce dossier. Donnez l'accès en lecture à l'utilisateur d'ID 10001.
disk-problem-folder_taken = Le Depot utilise maintenant ce dossier pour autre chose. Oubliez ce disque, ou changez ce dossier dans les réglages.
disk-problem-other = Un disque n'a pas répondu comme prévu. Le journal de Diagnostic en dit plus.
disk-now-asked = { $count ->
    [one] 1 élément choisi par vous part ensuite
   *[other] { $count } éléments choisis par vous partent ensuite
}
disk-options-away = Ce dossier est injoignable pour le moment. Vos choix sont enregistrés, et comptent dès son retour.
disk-history-search = Chercher un jeu ou un dossier
disk-question-shown = { $count } sur { $total } affichés. Sélectionner le dossier sélectionne les { $total }.
disk-question-loading = Chargement du reste : { $count } sur { $total }
action-import-as = Importer : { $kind }
disk-bulk-progress = Enregistrement des réponses
disk-bulk-answered = { $count ->
    [one] 1 réponse enregistrée.
   *[other] { $count } réponses enregistrées.
}
disk-bulk-refused = { $count ->
    [one] 1 élément n'a pas pu recevoir de réponse : il est en route, ou n'est plus là.
   *[other] { $count } éléments n'ont pas pu recevoir de réponse : ils sont en route, ou ne sont plus là.
}
disk-bulk-more = et { $count } de plus
disk-leftovers = { $count ->
    [one] 1 dossier caché d'un déplacement interrompu est dans la bibliothèque
   *[other] { $count } dossiers cachés de déplacements interrompus sont dans la bibliothèque
}
disk-leftovers-help = Le Depot ne sait pas à quoi ils appartiennent, et ne les supprime jamais. Ils contiennent peut-être la seule copie d'un fichier : regardez dedans avant de supprimer quoi que ce soit.
metadata-starting = Démarrage
metadata-progress = { $done } sur { $total } recherchés
metadata-paused = Un service ne répond pas. Prochain essai : { $date }.
metadata-key-refused = { $service } refuse votre clé : les jeux qu'il est seul à connaître ne sont pas reconnus.
action-correct-key = Corriger la clé
metadata-service-name-steam = Steam
metadata-service-name-igdb = IGDB
metadata-service-name-steamgriddb = SteamGridDB

## A game's page
game-open-label = { $title }, afficher ses informations
game-format = Format
game-size = Taille
game-files = Fichiers
game-added = Ajouté
game-location = Dossier
game-details = Détails
game-hidden = Masqué
game-needs-update = Mise à jour manquante
game-online-fix = Correctif en ligne
game-contents-count = { $updates ->
    [0] Aucune mise à jour
    [one] 1 mise à jour
   *[other] { $updates } mises à jour
}, { $dlc } DLC
game-hide-title = Masquer ce jeu
game-hidden-title = Ce jeu est masqué. Personne ne peut le voir ni le télécharger.
game-hide-help = Ses fichiers restent sur le disque. Les copies déjà installées continuent de fonctionner.
action-hide-game = Masquer
action-show-game = Afficher à nouveau
action-show-information = Revenir aux informations
games-filter-outdated = Incomplets
games-filter-hidden = Masqués
contents-error = Impossible de lire le contenu de ce jeu.
contents-empty = Ce jeu n'a aucun fichier.
contents-title = Sur votre disque
contents-newer = Comparé à ce qui est sorti
contents-whole = Vous avez la dernière mise à jour et tous les DLC connus.
contents-missing-update = La dernière mise à jour manque : { $version }.
contents-missing-update-dated = La dernière mise à jour manque : { $version }, sortie le { $date }.
contents-outdated = { $count ->
    [one] 1 fichier existe dans une version plus récente.
   *[other] { $count } fichiers existent dans une version plus récente.
}
contents-missing-dlc = { $count ->
    [one] 1 DLC manque.
   *[other] { $count } DLC manquent.
} Certains ne sont peut-être vendus que dans une autre région.
contents-unnamed-dlc = { $count ->
    [one] 1 autre DLC est listé sans nom. Il est souvent destiné à une autre région.
   *[other] { $count } autres DLC sont listés sans nom. Ils sont souvent destinés à une autre région.
}
contents-checked = Liste des sorties de titledb, vérifiée le { $date }.
contents-no-list = Il n'existe pas de liste des sorties pour cette console : impossible de savoir s'il y a des mises à jour ou des DLC plus récents.
contents-not-listed = Ce jeu n'est pas dans la liste des sorties, ou ses fichiers ne disent pas de quel jeu il s'agit.
contents-list-pending = La liste des sorties Switch n'est pas encore là. Le Depot la récupère tout seul.
contents-online = Jeu en ligne
contents-online-fix = Un correctif en ligne est inclus. On joue ensemble quand on a le même.
contents-online-lan = Aucun correctif en ligne, mais il peut se jouer en réseau local.
contents-online-none = Aucun correctif en ligne n'a été trouvé dans ses fichiers.
contents-part-base = { $count ->
    [one] Jeu
   *[other] Jeu, { $count } fichiers
}
contents-part-update = { $count ->
    [one] Mise à jour
   *[other] { $count } mises à jour
}
contents-part-dlc = { $count } DLC
contents-part-licence = { $count ->
    [one] Licence
   *[other] { $count } licences
}
contents-part-other = Autres fichiers
contents-whole-folder = Le dossier entier
contents-version = Version { $version }
contents-version-step = Version { $version }, mise à jour { $number }
contents-files = { $count } fichiers
contents-checking = En cours de vérification
contents-superseded = Remplacé par un plus récent
contents-item-outdated = Plus récent disponible
