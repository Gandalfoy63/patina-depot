public-title = { $name } sur Patina
public-member-since = Membre depuis le { $date }
public-stats = Statistiques
public-playtime = { $hours } heures de jeu
public-games-played = { $count ->
    [one] { $count } jeu lancé
   *[other] { $count } jeux lancés
}
public-games-beaten = { $count ->
    [one] { $count } jeu terminé
   *[other] { $count } jeux terminés
}
public-recent = Joué récemment
public-recent-hours = { $hours } h
public-nothing-shared = { $name } ne partage encore rien publiquement.
public-footer = Une page en lecture seule d'un Depot Patina.
bot-minutes = { $minutes } min
bot-hours = { $hours } h { $minutes } min
bot-not-linked = Votre compte Discord n'est pas lié à ce Depot. Connectez-vous d'abord au Depot avec Discord dans Patina, puis réessayez.
bot-failed = Un problème est survenu sur le Depot. Réessayez dans un instant.
bot-request-invalid = Indiquez un titre de 200 caractères au plus et une plateforme de la liste.
bot-request-refused = Le Depot n'a pas pris cette demande : le jeu y est peut-être déjà, ou vous avez atteint votre limite de demandes. Vérifiez dans Patina.
bot-request-sent = { $title } demandé (n° { $id }). Patina vous prévient quand il est prêt.
bot-status-none = Aucune demande à afficher.
bot-status-requested = en attente du propriétaire
bot-status-approved = acceptée
bot-status-searching = en recherche
bot-status-found = trouvée
bot-status-downloading = en téléchargement
bot-status-importing = en cours d'ajout au Depot
bot-status-ready = prête
bot-status-declined = refusée
bot-status-cancelled = annulée
bot-person-unknown = Cette personne n'a pas de compte lié sur ce Depot.
bot-person-private = Cette personne ne partage pas cela avec vous.
bot-person-year = { $name } en { $year } : { $playtime } sur { $count ->
    [one] { $count } jeu
   *[other] { $count } jeux
}.
bot-whoplays = Qui y joue
bot-whoplays-none = Personne de visible pour vous ne joue à un jeu de ce nom.
bot-profile-stats = { $playtime } de jeu, { $count ->
    [one] { $count } jeu
   *[other] { $count } jeux
}
bot-profile-recent = Joué récemment
bot-post-played = { $name } a joué à { $title } pendant { $playtime }.
bot-post-together = { $names } ont joué ensemble à { $title } pendant { $playtime }.
bot-post-new-game = Nouveau sur le Depot : { $title }.
bot-post-request = { $title } est sur le Depot, à la demande de { $name }.
bot-recap-heading = **L'année { $year } du Depot** : { $playtime } de jeu pour { $players ->
    [one] { $players } personne
   *[other] { $players } personnes
}, { $games ->
    [one] { $games } nouveau jeu
   *[other] { $games } nouveaux jeux
}, { $requests ->
    [one] { $requests } demande satisfaite
   *[other] { $requests } demandes satisfaites
}.
bot-recap-games = Les plus joués
bot-recap-people = Le plus de temps de jeu
bot-recap-together = Joués ensemble

# Réglages : un nom et une ligne d'aide chacun.
setting-public_url = Adresse publique
setting-public_url-help = L'adresse https que les launchers utilisent pour joindre ce Depot. Elle est écrite dans chaque lien d'invitation.
setting-trusted_proxy = Proxy de confiance
setting-trusted_proxy-help = L'adresse IP d'un proxy inverse qui gère le https. Le Depot ne répond alors qu'à cette adresse.
setting-storage_paths = Dossiers de stockage
setting-storage_paths-help = Les dossiers qui contiennent vos jeux, un par ligne. Avec Docker, utilisez les chemins à l'intérieur du conteneur.
setting-shares_dir = Dossier des partages
setting-shares_dir-help = Un seul dossier qui contient vos partages, monté une fois. Les disques et tous les autres dossiers se choisissent ensuite dans cette page. Le Depot ne montre que des noms de dossiers et ne lit rien en dehors des disques que vous ajoutez.
setting-shared_upload_gb = Espace partagé par personne, en Go
setting-shared_upload_gb-help = Ce que chaque personne peut garder en caches de shaders et sauvegardes partagées. Laissez vide pour ne pas limiter.
setting-import_dir = Dossier d'import
setting-import_dir-help = Où arrivent les envois et où les archives sont décompressées. Le Depot y crée ses dossiers. Utilisez un dossier vide, réservé à cela ; les imports, les envois et les téléchargements en ont besoin.
setting-released_dir = Dossier des jeux disponibles
setting-released_dir-help = Où vont les jeux importés et téléchargés. Les launchers les téléchargent d'ici. Sans lui, le Depot utilise un dossier library dans le dossier d'import.
setting-tools_dir = Dossier des outils
setting-tools_dir-help = Firmwares, clés et tout autre outil. Tout ce qu'il contient peut être téléchargé par chaque personne qui a une clé du Depot.
setting-finished_dir = Dossier des téléchargements terminés
setting-finished_dir-help = Où qBittorrent range ce qu'il a fini. Le Depot y cherche des jeux, arrête leur torrent et les déplace vers les jeux disponibles. Les films et les séries ne sont pas touchés.
setting-max_import_gb = Plus gros import, en Go
setting-max_import_gb-help = La taille maximale d'un envoi ou d'une archive décompressée.
setting-prowlarr_url = Adresse de Prowlarr
setting-prowlarr_url-help = Où tourne Prowlarr, vu depuis le Depot.
setting-prowlarr_api_key = Clé API de Prowlarr
setting-prowlarr_api_key-help = Dans Prowlarr, ouvrez Settings, puis General.
setting-torznab_urls = Flux Torznab
setting-torznab_urls-help = Les adresses complètes des flux, une par ligne, chacune avec sa clé. Ils marchent avec ou sans Prowlarr.
setting-flaresolverr_url = Adresse de FlareSolverr
setting-flaresolverr_url-help = Pour les flux Torznab protégés par une page de vérification.
setting-qbittorrent_url = Adresse de qBittorrent
setting-qbittorrent_url-help = L'adresse de l'interface web de qBittorrent, vue depuis le Depot.
setting-qbittorrent_api_key = Clé API de qBittorrent
setting-qbittorrent_api_key-help = Pour qBittorrent 5.2 et plus récent, à la place d'un nom d'utilisateur et d'un mot de passe.
setting-qbittorrent_username = Nom d'utilisateur qBittorrent
setting-qbittorrent_username-help = Celui de l'interface web, si vous n'utilisez pas de clé API.
setting-qbittorrent_password = Mot de passe qBittorrent
setting-qbittorrent_password-help = Celui de l'interface web, si vous n'utilisez pas de clé API.
setting-qbittorrent_category = Catégorie qBittorrent
setting-qbittorrent_category-help = Le Depot ajoute ses torrents dans cette catégorie.
setting-downloads_path_map = Dossier des téléchargements
setting-downloads_path_map-help = Quand qBittorrent et le Depot voient les téléchargements sous des chemins différents, écrivez le chemin de qBittorrent, un signe égal, puis celui du Depot.
setting-igdb_client_id = Identifiant client IGDB
setting-igdb_client_id-help = Celui de votre application dans la console développeur de Twitch.
setting-igdb_client_secret = Secret client IGDB
setting-igdb_client_secret-help = Généré à côté de l'identifiant client.
setting-steamgriddb_api_key = Clé API SteamGridDB
setting-steamgriddb_api_key-help = Pour les jaquettes, les bannières et les logos.
setting-steam_api_key = Clé API web Steam
setting-steam_api_key-help = Pour les succès et les jeux possédés. Les personnes liées pourraient consulter avec elle vos propres détails de jeu privés.
setting-retroachievements_api_key = Clé API web RetroAchievements
setting-retroachievements_api_key-help = Pour les succès des jeux émulés.
setting-modio_api_key = Clé API mod.io
setting-modio_api_key-help = Pour parcourir et installer des mods de mod.io.
setting-screenscraper_dev_id = Identifiant développeur ScreenScraper
setting-screenscraper_dev_id-help = Donné par ScreenScraper sur son forum. Les quatre valeurs ScreenScraper sont nécessaires.
setting-screenscraper_dev_password = Mot de passe développeur ScreenScraper
setting-screenscraper_dev_password-help = Donné avec l'identifiant développeur.
setting-screenscraper_user = Nom d'utilisateur ScreenScraper
setting-screenscraper_user-help = Votre propre compte ScreenScraper. Son niveau fixe ce que le Depot peut demander chaque jour.
setting-screenscraper_password = Mot de passe ScreenScraper
setting-screenscraper_password-help = Le mot de passe de ce compte.
setting-itad_api_key = Clé API IsThereAnyDeal
setting-itad_api_key-help = Pour l'historique des prix.
setting-discord_client_id = Identifiant d'application Discord
setting-discord_client_id-help = Permet de se connecter avec Discord. Il faut aussi le secret client et l'adresse publique.
setting-discord_client_secret = Secret client Discord
setting-discord_client_secret-help = Dans la page OAuth2 de votre application Discord.
setting-discord_bot_token = Jeton du bot Discord
setting-discord_bot_token-help = Le bot tourne tant qu'un jeton est défini. Choisissez ses salons sous Discord.
setting-backup_dir = Dossier de sauvegarde
setting-backup_dir-help = Les copies de la base de données et du certificat vont ici, jamais les jeux. Préférez un autre disque ou un NAS. Avec Docker, montez-le dans compose.yaml et utilisez le chemin à l'intérieur du conteneur, comme /backups.
setting-backup_interval_hours = Heures entre les sauvegardes
setting-backup_interval_hours-help = De 1 à 720.
setting-backup_keep = Sauvegardes à garder
setting-backup_keep-help = Les plus anciennes sont supprimées.
setting-log_level = Niveau du journal
setting-log_level-help = Ce que le serveur écrit dans son journal. Ne choisissez Détaillé que le temps de chercher un problème.
setting-wake_on_lan = Réveiller les PC par le réseau
setting-wake_on_lan-help = Permet à chacun de réveiller ses propres PC depuis son téléphone. Avec Docker, il faut le réseau de l'hôte.
setting-wake_on_lan_broadcast = Adresse de réveil
setting-wake_on_lan_broadcast-help = L'adresse de diffusion de votre réseau, comme 192.168.1.255, quand le Depot a plusieurs réseaux.

layout-bind_addr = Adresse d'écoute
layout-bind_addr-reason = Docker publie ce port, il se règle donc là où le conteneur démarre.
layout-data_dir = Dossier des données
layout-data_dir-reason = Ces réglages sont rangés dedans, il faut donc le connaître d'abord.
layout-admin_dir = Fichiers de la page d'administration
layout-admin_dir-reason = Ils sont livrés avec le Depot.
layout-tls_cert_file = Fichier du certificat
layout-tls_cert_file-reason = Il est monté dans le conteneur comme un secret.
layout-tls_key_file = Fichier de la clé du certificat
layout-tls_key_file-reason = Il est monté dans le conteneur comme un secret.
layout-settings_key_file = Fichier de la clé des réglages
layout-settings_key_file-reason = Il ouvre les secrets enregistrés ici, il ne peut donc pas être gardé avec eux.

setting-problem-missing = Il faut remplir ce champ aussi.
setting-problem-missing-prowlarr_url = Les téléchargements demandent une source de recherche : tapez l'adresse de Prowlarr, ou ajoutez un flux Torznab.
setting-problem-missing-qbittorrent_url = Une source de recherche a besoin de qBittorrent pour télécharger ce qu'elle trouve. Remplissez-le, puis enregistrez le tout ensemble.
setting-problem-missing-import_dir = Une source de recherche et qBittorrent ont besoin d'un dossier d'import pour ce qu'ils téléchargent. Choisissez-en un, puis enregistrez le tout ensemble.
setting-problem-type_again = Tapez-le à nouveau pour l'utiliser avec une autre adresse. Un secret enregistré ne va qu'au serveur pour lequel il a été enregistré.
setting-problem-type_again-torznab_urls = Tapez les flux à nouveau : FlareSolverr les ouvre, leurs clés iraient donc à sa nouvelle adresse.
setting-problem-file = Le fichier indiqué par { $variable } dans l'environnement du serveur est illisible, ou la valeur y est définie deux fois.
setting-problem-conflict-trusted_proxy = L'environnement du serveur contient des fichiers de certificat, un proxy serait donc ignoré. Utilisez l'un des deux.
setting-problem-conflict-import_dir = Choisissez un dossier réservé à cela. Il ne peut pas être ni contenir le dossier de données, le dossier de sauvegarde ou un dossier de stockage.
setting-problem-conflict-qbittorrent_api_key = Utilisez une clé API, ou un nom d'utilisateur et un mot de passe, pas les deux.
setting-expected-text = Utilisez des lettres, des chiffres et des signes sur une seule ligne.
setting-expected-web_address = Utilisez une adresse qui commence par http:// ou https://, sans nom d'utilisateur, mot de passe ni point d'interrogation.
setting-expected-ip_address = Utilisez une adresse IP, comme 192.168.1.10.
setting-expected-folder = Utilisez un chemin complet, comme /games.
setting-expected-folder_list = Utilisez des chemins complets, un par ligne, comme /games.
setting-expected-number = Utilisez un nombre entier de { $min } à { $max }.
setting-expected-switch = Choisissez activé ou désactivé.
setting-expected-path_map = Écrivez deux chemins complets séparés par un signe égal, comme /downloads=/data/downloads.
setting-expected-log_level = Utilisez error, warn, info, debug ou trace.
setting-expected-secret = Collez la clé en un seul mot, sans espace.
setting-expected-secret_list = Utilisez des adresses complètes qui commencent par http:// ou https://, une par ligne.
setting-expected-public_url = Utilisez une adresse qui commence par https://, sans rien après l'hôte et le port, comme https://192.168.1.20:8787.
setting-expected-qbittorrent_category = Utilisez jusqu'à 64 lettres, chiffres, tirets et tirets bas.
setting-expected-discord_client_id = Utilisez l'identifiant de l'application, un nombre de 20 chiffres au plus.
setting-error-unknown = Il n'y a pas de réglage nommé { $name }, ou il a été envoyé deux fois.
setting-error-no-key = Le Depot ne peut pas chiffrer les secrets : sa clé des réglages manque ou est abîmée. Ouvrez Diagnostic.
setting-error-public = Le mode public demande un vrai certificat ou un proxy de confiance. Ajoutez-en un d'abord, puis choisissez public.
setting-error-other-service = Un test ne prend que les réglages du service qu'il teste.
error-restarting = Le Depot est sur le point de redémarrer. Réessayez dans une minute.

service-purpose-igdb = Les descriptions, les genres et les séries de vos jeux.
service-purpose-steamgriddb = Les jaquettes, les bannières et les logos.
service-purpose-steam = Les succès, les jeux possédés et les profils Steam.
service-purpose-retroachievements = Les succès des jeux émulés.
service-purpose-modio = Les mods de mod.io.
service-purpose-itad = L'historique des prix et les prix les plus bas.
service-purpose-screenscraper = Les boîtes, les scans et les manuels des jeux console.
service-purpose-prowlarr = Cherche les demandes approuvées dans vos indexeurs.
service-purpose-torznab = Cherche dans des flux de Jackett ou d'un indexeur.
service-purpose-flaresolverr = Fait passer les pages de vérification aux flux Torznab.
service-purpose-qbittorrent = Télécharge les demandes approuvées.
service-purpose-discord = Un bot qui répond aux commandes et publie dans votre serveur.

service-step-igdb-1 = Connectez-vous à la console développeur de Twitch. Votre compte Twitch doit avoir la double authentification.
service-step-igdb-2 = Enregistrez une application. Mettez http://localhost comme adresse de redirection et Confidentiel comme type de client.
service-step-igdb-3 = Ouvrez l'application, copiez son identifiant client, puis générez un nouveau secret et copiez-le.
service-step-steamgriddb-1 = Connectez-vous à SteamGridDB avec votre compte Steam.
service-step-steamgriddb-2 = Ouvrez Preferences, puis API.
service-step-steamgriddb-3 = Générez une clé et copiez-la.
service-step-steam-1 = Connectez-vous à Steam sur la page des clés API web.
service-step-steam-2 = Tapez un nom de domaine, par exemple localhost, et enregistrez.
service-step-steam-3 = Copiez la clé.
service-step-retroachievements-1 = Connectez-vous à RetroAchievements et ouvrez vos réglages.
service-step-retroachievements-2 = Trouvez la section Keys.
service-step-retroachievements-3 = Copiez la clé API web.
service-step-modio-1 = Connectez-vous à mod.io et ouvrez la page d'accès à l'API.
service-step-modio-2 = Acceptez les conditions de l'API et créez une clé.
service-step-modio-3 = Copiez la clé API.
service-step-itad-1 = Connectez-vous à IsThereAnyDeal et ouvrez My apps.
service-step-itad-2 = Enregistrez une application. IsThereAnyDeal a suspendu les nouvelles inscriptions pour le moment et pense les rouvrir début 2027.
service-step-itad-3 = Copiez la clé API de votre application.
service-step-screenscraper-1 = Créez un compte ScreenScraper.
service-step-screenscraper-2 = Demandez un identifiant et un mot de passe développeur sur le forum de ScreenScraper.
service-step-screenscraper-3 = Tapez l'identifiant et le mot de passe développeur, puis vos propres nom d'utilisateur et mot de passe.
service-step-prowlarr-1 = Ouvrez Prowlarr, puis Settings, puis General.
service-step-prowlarr-2 = Copiez la clé API.
service-step-prowlarr-3 = Tapez l'adresse de Prowlarr vue depuis le Depot, comme http://prowlarr:9696.
service-step-torznab-1 = Ouvrez Jackett et ajoutez vos indexeurs.
service-step-torznab-2 = Appuyez sur Copy Torznab Feed à côté de chaque indexeur.
service-step-torznab-3 = Collez chaque adresse sur sa propre ligne, avec à la fin l'apikey affichée en haut de la page de Jackett.
service-step-flaresolverr-1 = Lancez FlareSolverr là où le Depot peut le joindre.
service-step-flaresolverr-2 = Tapez son adresse, comme http://flaresolverr:8191.
service-step-flaresolverr-3 = Ajoutez au moins un flux Torznab : seuls les flux s'en servent.
service-step-qbittorrent-1 = Dans qBittorrent, ouvrez les options, puis Interface web, et activez-la.
service-step-qbittorrent-2 = Créez-y une clé API, ou utilisez le nom d'utilisateur et le mot de passe de l'interface web.
service-step-qbittorrent-3 = Tapez son adresse vue depuis le Depot, comme http://qbittorrent:8080.
service-step-discord-1 = Ouvrez le portail développeur de Discord et créez une application.
service-step-discord-2 = Ouvrez sa page Bot, appuyez sur Reset Token et copiez le jeton.
service-step-discord-3 = Dans la page Installation, choisissez les portées bot et applications.commands, puis ajoutez le bot à votre serveur avec le lien d'installation.

test-works = { $service } fonctionne.
test-refused = { $service } a refusé cette clé. Copiez-la à nouveau depuis { $service }, puis relancez le test.
test-refused-login = { $service } a refusé cette connexion. Vérifiez le nom d'utilisateur et le mot de passe, puis relancez le test.
test-unreachable = { $service } n'a pas répondu. Vérifiez que le serveur a accès à internet, puis réessayez dans quelques minutes.
test-unreachable-local = { $service } n'a pas répondu. Vérifiez qu'il tourne et que le Depot peut joindre cette adresse : dans Docker, localhost est le Depot lui-même.
test-not_configured = { $service } n'est pas encore configuré. Remplissez d'abord ses champs.
test-unexpected = { $service } a envoyé une réponse que le Depot ne comprend pas. Réessayez plus tard.
test-unexpected-local = Quelque chose a répondu à cette adresse, mais ce n'est pas { $service }. Vérifiez l'adresse et le port.

check-title-start = Dernier démarrage
check-title-version = Version
check-title-database = Base de données
check-title-data_folder = Dossier des données
check-title-storage = Dossier de stockage { $subject }
check-title-storage-none = Dossiers de stockage
check-title-import = Dossier d'import
check-title-backup = Sauvegardes
check-title-disk_space = Espace disque pour { $subject }
check-title-public_address = Adresse publique
check-title-access_mode = Mode d'accès
check-title-clock = Horloge
check-title-secrets = Secrets enregistrés
check-title-environment = Environnement du serveur
check-title-service = { $subject }
check-title-discord_bot = Bot Discord
check-title-wake_on_lan = Réveil des PC par le réseau

check-start_ok = Le Depot a démarré avec vos réglages.
check-start_left_out = Le Depot a démarré sans ces réglages, car ils ne sont pas valables : { $names }.
check-start_left_out-fix = Ouvrez Paramètres, corrigez-les, puis redémarrez le Depot.
check-start_previous = Les réglages enregistrés n'ont pas démarré, le Depot utilise donc les derniers qui ont fonctionné.
check-start_previous-fix = Ouvrez Paramètres, corrigez vos derniers changements, puis redémarrez le Depot.
check-start_environment = Les réglages enregistrés n'ont pas démarré, le Depot utilise donc seulement l'environnement du serveur.
check-start_environment-fix = Ouvrez Paramètres, corrigez vos derniers changements, puis redémarrez le Depot.
check-start_import = Le dossier d'import est inutilisable, les imports et les téléchargements sont donc désactivés.
check-start_import-fix = Vérifiez que le dossier existe et que le Depot peut y écrire, puis redémarrez le Depot.
check-start_public = Le mode public demande un vrai certificat ou un proxy de confiance, le Depot n'accepte donc que votre réseau local.
check-start_public-fix = Définissez des fichiers de certificat dans l'environnement du serveur, ou un proxy de confiance dans Paramètres, puis redémarrez le Depot.
check-start_undone = Personne n'a utilisé cette page après le dernier changement, le Depot est donc revenu à ce qui fonctionnait : { $names }.
check-start_undone-fix = Vérifiez la valeur, changez-la à nouveau, redémarrez, puis ouvrez cette page dans les { $minutes } minutes.
check-version_ok = Voici Patina Depot { $version }.
check-database_ok = La base de données se lit et s'écrit.
check-database_failed = Impossible d'écrire dans la base de données.
check-database_failed-fix = Vérifiez que le disque du dossier des données n'est pas plein et que le Depot peut y écrire.
check-data_folder_ok = Le Depot peut écrire dans son dossier des données.
check-data_folder_failed = Le Depot ne peut pas écrire dans son dossier des données.
check-data_folder_failed-fix = Donnez à l'utilisateur du Depot le droit d'écrire dans ce dossier. Dans l'image Docker, son identifiant est 10001.
check-storage_ok = { $count ->
    [one] { $count } jeu trouvé.
   *[other] { $count } jeux trouvés.
}
check-storage_empty = Aucun jeu n'a été trouvé dans ce dossier.
check-storage_empty-fix = Rangez les jeux par plateforme et par format, comme pc/native/Mon jeu ou ps2/iso/Mon jeu, puis analysez la bibliothèque.
check-storage_missing = Ce dossier n'existe pas pour le Depot.
check-storage_missing-fix = Vérifiez le chemin dans Paramètres. Avec Docker, montez le dossier dans compose.yaml et utilisez le chemin à l'intérieur du conteneur.
check-storage_unreadable = Le Depot ne peut pas lire ce dossier.
check-storage_unreadable-fix = Donnez à l'utilisateur du Depot le droit de lire ce dossier. Dans l'image Docker, son identifiant est 10001.
check-storage_none = Aucun dossier de stockage n'est défini, la bibliothèque est donc vide.
check-storage_none-fix = Ouvrez Paramètres, puis Bibliothèque et stockage, et ajoutez le dossier qui contient vos jeux.
check-shares_ok = Le Depot voit le dossier des partages.
check-shares_failed = Le Depot ne peut pas lire le dossier des partages.
check-shares_failed-fix = Vérifiez que les partages sont montés sur le serveur. Avec Docker, montez-les dans compose.yaml avec la propagation rslave, pour que les partages montés plus tard apparaissent aussi.
check-import_disk_ok = Ce disque à importer est lisible.
check-import_disk_away = Ce disque à importer est absent. Ce qu'on en sait est gardé, et l'import reprend à son retour.
check-import_disk_away-fix = Vérifiez que le partage est monté sur le serveur, ou retirez le disque dans Imports.
check-import_disk_read_only = Le Depot ne peut pas écrire sur ce disque à importer : ses jeux sont copiés et y restent aussi.
check-import_disk_read_only-fix = Donnez à l'utilisateur du Depot le droit d'écrire dans le dossier, ou choisissez Copier pour ce disque. Dans l'image Docker, cet utilisateur a l'ID 10001.
check-import_ok = Le Depot peut écrire dans le dossier d'import.
check-import_failed = Le Depot ne peut pas écrire dans le dossier d'import.
check-import_failed-fix = Vérifiez que le dossier existe et donnez à l'utilisateur du Depot le droit d'y écrire. Dans l'image Docker, son identifiant est 10001.
check-backup_ok = La dernière sauvegarde a { $hours ->
    [one] { $hours } heure
   *[other] { $hours } heures
}.
check-backup_off = Les sauvegardes sont désactivées. Un disque en panne ferait perdre les personnes, les clés et l'historique.
check-backup_off-fix = Ouvrez Paramètres, puis Sauvegardes, et choisissez un dossier sur un autre disque.
check-backup_none = Aucune sauvegarde n'a encore été faite.
check-backup_none-fix = La première arrive quelques minutes après un démarrage. Si elle ne vient pas, vérifiez le dossier.
check-backup_old = La dernière sauvegarde a { $hours } heures, plus que prévu.
check-backup_old-fix = Vérifiez que le dossier de sauvegarde est monté et qu'il a de la place, puis consultez le journal ci-dessous.
check-backup_failed = Le Depot ne peut pas écrire dans le dossier de sauvegarde.
check-backup_failed-fix = Vérifiez que le dossier est monté et donnez à l'utilisateur du Depot le droit d'y écrire. Dans l'image Docker, son identifiant est 10001.
check-disk_ok = { $free } Go libres sur { $total } Go.
check-disk_low = Il ne reste que { $free } Go sur { $total } Go.
check-disk_low-fix = Libérez de la place ou déplacez des jeux sur un autre disque. Les envois et les sauvegardes s'arrêtent quand le disque est plein.
check-public_address_ok = Les launchers peuvent utiliser l'adresse publique, et le certificat correspond.
check-public_address_none = Aucune adresse publique n'est définie, les liens d'invitation contiennent donc l'adresse d'écoute du Depot.
check-public_address_none-fix = Ouvrez Paramètres, puis Général, et tapez l'adresse que les autres appareils utilisent, comme https://192.168.1.20:8787.
check-public_address_loopback = L'adresse publique ne fonctionne que sur cette machine.
check-public_address_loopback-fix = Ouvrez Paramètres, puis Général, et utilisez l'adresse de la machine sur votre réseau ou son nom de domaine.
check-public_address_no_answer = Le Depot n'a pas pu joindre sa propre adresse publique d'ici.
check-public_address_no_answer-fix = Ouvrez l'adresse depuis un autre appareil. Si elle répond, ignorez ceci. Sinon, vérifiez le port, le pare-feu et la box.
check-public_address_other = Un autre certificat répond à l'adresse publique, les launchers refusent donc de se lier.
check-public_address_other-fix = Vérifiez que l'adresse mène à ce Depot. Si un proxy inverse y répond, définissez-le comme proxy de confiance.
check-public_address_name = Le certificat à l'adresse publique est pour un autre nom.
check-public_address_name-fix = Utilisez comme adresse publique le nom écrit dans le certificat, ou obtenez un certificat pour ce nom.
check-public_address_certificate = Les launchers ne font pas confiance au certificat à l'adresse publique.
check-public_address_certificate-fix = Renouvelez le certificat, et mettez toute sa chaîne dans le fichier.
check-access_mode_ok = Le Depot accepte { $mode }.
check-access_mode_waiting = Le Depot accepte encore { $mode } : le nouveau mode d'accès attend un redémarrage.
check-access_mode_waiting-fix = Redémarrez le Depot.
check-access_mode_address = Le Depot accepte { $mode }, mais l'adresse publique n'en fait pas partie.
check-access_mode_address-fix = Choisissez le mode d'accès qui correspond à l'adresse, ou changez l'adresse.
access-lan = les appareils de votre réseau local
access-tailscale = les appareils de votre tailnet
access-public = les appareils de partout
check-clock_ok = L'horloge est à l'heure.
check-clock_off = L'horloge se trompe de { $seconds } secondes. Les connexions, les sauvegardes et les certificats en dépendent.
check-clock_off-fix = Activez la synchronisation de l'heure sur la machine qui fait tourner le Depot.
check-clock_unknown = Le Depot n'a pas pu comparer son horloge, faute de réponse d'internet.
check-clock_unknown-fix = Si le serveur doit avoir accès à internet, vérifiez son réseau et son DNS.
check-secrets_ok = Tous les secrets enregistrés s'ouvrent.
check-secrets_unreadable = Ces secrets ne s'ouvrent pas avec la clé de ce Depot et comptent comme absents : { $names }.
check-secrets_unreadable-fix = Cela arrive après la restauration d'une sauvegarde sur une autre machine. Tapez-les à nouveau dans Paramètres, retirez ceux qui ne servent plus, ou remettez l'ancienne clé des réglages et redémarrez le Depot.
check-secrets_no_key = La clé des réglages manque ou est abîmée, les secrets ne peuvent donc être ni enregistrés ni lus.
check-secrets_no_key-fix = Remettez le fichier de la clé. S'il est perdu, supprimez le fichier abîmé, redémarrez le Depot, puis tapez les secrets à nouveau.
check-environment_ok = Aucun réglage n'est défini deux fois.
check-environment_overridden = Ceux-ci sont aussi définis dans l'environnement du serveur, et les valeurs enregistrées ici l'emportent : { $names }.
check-service_works = { $service } fonctionne.
check-service_refused = { $service } refuse le Depot.
check-service_unreachable = { $service } ne répond pas.
check-service_unexpected = { $service } donne une réponse que le Depot ne comprend pas.
check-discord_bot_ok = Le bot est connecté.
check-discord_bot_offline = Le bot n'est pas connecté.
check-discord_bot_offline-fix = Testez le jeton du bot dans Paramètres. Après un démarrage, le bot met une minute à se connecter.
check-wake_on_lan_ok = Le Depot est sur votre réseau et peut réveiller les PC.
check-wake_on_lan_bridge = Le Depot est sur le réseau de Docker, les paquets de réveil n'atteignent donc pas vos PC.
check-wake_on_lan_bridge-fix = Utilisez network_mode: host dans compose.yaml à la place de ports, puis relancez le conteneur.

detail-path = Dossier
detail-free = Espace libre
detail-total = Taille
detail-games = Jeux
detail-settings = Réglages
detail-version = Version
detail-interval = Heures entre les sauvegardes
detail-difference = Écart en secondes
detail-certificate = Certificat
detail-system = Système

report-title = Diagnostic de Patina Depot
report-checked = Vérifié
report-running = En marche depuis
report-minutes = { $minutes } min
report-log = Derniers avertissements et erreurs
report-log-none = Aucun.
report-ok = OK
report-warning = Avertissement
report-problem = Problème

# L'adresse de redirection Discord, ouverte à la main
discord-page-title = Cette adresse est pour Discord
discord-page-purpose = Discord renvoie les gens ici après leur connexion. L'ouvrir vous-même ne fait rien.
discord-page-link = Lier Patina à ce Depot
discord-page-link-1 = Demandez un lien au propriétaire du Depot. Il le crée dans la page d'administration, sous Personnes.
discord-page-link-2 = Dans l'application Patina sur votre PC, ouvrez Paramètres, puis Depot.
discord-page-link-3 = Collez le lien et choisissez Lier le Depot, ou connectez-vous avec Discord à cet endroit si le propriétaire l'a activé.
discord-page-owner = Si vous êtes le propriétaire
discord-page-owner-help = Copiez l'adresse de cette page dans le portail développeur de Discord, dans votre application, sous OAuth2, Redirects. Elle doit être identique.
