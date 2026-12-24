public-title = { $name } on Patina
public-member-since = Member since { $date }
public-stats = Stats
public-playtime = { $hours } hours played
public-games-played = { $count ->
    [one] { $count } game played
   *[other] { $count } games played
}
public-games-beaten = { $count ->
    [one] { $count } game beaten
   *[other] { $count } games beaten
}
public-recent = Recently played
public-recent-hours = { $hours } h
public-nothing-shared = { $name } shares nothing publicly yet.
public-footer = A read-only page from a Patina Depot.
bot-minutes = { $minutes } min
bot-hours = { $hours } h { $minutes } min
bot-not-linked = Your Discord account is not linked to this Depot. Sign in to the Depot with Discord in Patina first, then ask again.
bot-failed = Something went wrong on the Depot. Try again in a moment.
bot-request-invalid = Give a game title up to 200 characters and a platform from the list.
bot-request-refused = The Depot did not take this request: the game may be there already, or you have reached your request limit. Check in Patina.
bot-request-sent = Requested { $title } (#{ $id }). Patina tells you when it is ready.
bot-status-none = No request to show.
bot-status-requested = waiting for the owner
bot-status-approved = approved
bot-status-searching = searching
bot-status-found = found
bot-status-downloading = downloading
bot-status-importing = adding to the Depot
bot-status-ready = ready
bot-status-declined = declined
bot-status-cancelled = cancelled
bot-person-unknown = That person has no linked account on this Depot.
bot-person-private = That person does not share this with you.
bot-person-year = { $name } in { $year }: { $playtime } across { $count ->
    [one] { $count } game
   *[other] { $count } games
}.
bot-whoplays = Who plays it
bot-whoplays-none = Nobody you can see plays a game by that name.
bot-profile-stats = { $playtime } played, { $count ->
    [one] { $count } game
   *[other] { $count } games
}
bot-profile-recent = Recently played
bot-post-played = { $name } played { $title } for { $playtime }.
bot-post-together = { $names } played { $title } together for { $playtime }.
bot-post-new-game = New on the Depot: { $title }.
bot-post-request = { $title } is on the Depot, as { $name } asked.
bot-recap-heading = **The Depot's { $year }**: { $playtime } played by { $players ->
    [one] { $players } person
   *[other] { $players } people
}, { $games ->
    [one] { $games } new game
   *[other] { $games } new games
}, { $requests ->
    [one] { $requests } request fulfilled
   *[other] { $requests } requests fulfilled
}.
bot-recap-games = Most played
bot-recap-people = Most active
bot-recap-together = Played together

# Settings: one label and one line of help each.
setting-public_url = Public address
setting-public_url-help = The https address launchers use to reach this Depot. It is written into every invite link.
setting-trusted_proxy = Trusted proxy
setting-trusted_proxy-help = The IP address of a reverse proxy that handles https. The Depot then answers this address only.
setting-storage_paths = Storage folders
setting-storage_paths-help = Folders that hold your games, one per line. In Docker, use the paths inside the container.
setting-shares_dir = Shares folder
setting-shares_dir-help = One folder that holds your shares, mounted once. Disks and every other folder are then chosen in this page. The Depot shows folder names only, and reads nothing outside the disks you add.
setting-shared_upload_gb = Shared upload allowance, in GB
setting-shared_upload_gb-help = What each person may keep in shader caches and shared save states. Leave empty for no limit.
setting-import_dir = Import folder
setting-import_dir-help = Where uploads arrive and archives unpack. The Depot makes its folders inside. Use an empty folder of its own; imports, uploads and downloads need it.
setting-released_dir = Released games folder
setting-released_dir-help = Where imported and downloaded games go. Launchers download them from here. Without one, the Depot uses a library folder inside the import folder.
setting-tools_dir = Tools folder
setting-tools_dir-help = Firmware, keys and any other tool. Everything in it can be downloaded by everyone who has a Depot key.
setting-finished_dir = Finished downloads folder
setting-finished_dir-help = Where qBittorrent puts what it has finished. The Depot looks for games there, stops their torrent and moves them to the released games. Films and series are left alone.
setting-max_import_gb = Largest import, in GB
setting-max_import_gb-help = The most one upload or one unpacked archive may take.
setting-prowlarr_url = Prowlarr address
setting-prowlarr_url-help = Where Prowlarr runs, as the Depot reaches it.
setting-prowlarr_api_key = Prowlarr API key
setting-prowlarr_api_key-help = In Prowlarr, open Settings, then General.
setting-torznab_urls = Torznab feeds
setting-torznab_urls-help = Full feed addresses, one per line, each with its key. They work with or without Prowlarr.
setting-flaresolverr_url = FlareSolverr address
setting-flaresolverr_url-help = For Torznab feeds behind a challenge page.
setting-qbittorrent_url = qBittorrent address
setting-qbittorrent_url-help = The address of qBittorrent's web interface, as the Depot reaches it.
setting-qbittorrent_api_key = qBittorrent API key
setting-qbittorrent_api_key-help = For qBittorrent 5.2 and later, in place of a username and password.
setting-qbittorrent_username = qBittorrent username
setting-qbittorrent_username-help = The web interface's username, when you do not use an API key.
setting-qbittorrent_password = qBittorrent password
setting-qbittorrent_password-help = The web interface's password, when you do not use an API key.
setting-qbittorrent_category = qBittorrent category
setting-qbittorrent_category-help = The Depot adds its torrents in this category.
setting-downloads_path_map = Downloads folder
setting-downloads_path_map-help = When qBittorrent and the Depot see the downloads under different paths, write qBittorrent's path, an equals sign, then the Depot's path.
setting-igdb_client_id = IGDB client ID
setting-igdb_client_id-help = From your application in the Twitch developer console.
setting-igdb_client_secret = IGDB client secret
setting-igdb_client_secret-help = Generated beside the client ID.
setting-steamgriddb_api_key = SteamGridDB API key
setting-steamgriddb_api_key-help = For covers, heroes and logos.
setting-steam_api_key = Steam web API key
setting-steam_api_key-help = For achievements and owned games. People you link could look up your own private game details with it.
setting-retroachievements_api_key = RetroAchievements web API key
setting-retroachievements_api_key-help = For achievements in emulated games.
setting-modio_api_key = mod.io API key
setting-modio_api_key-help = For browsing and installing mods from mod.io.
setting-screenscraper_dev_id = ScreenScraper developer ID
setting-screenscraper_dev_id-help = Given by ScreenScraper on its forum. All four ScreenScraper values are needed.
setting-screenscraper_dev_password = ScreenScraper developer password
setting-screenscraper_dev_password-help = Given with the developer ID.
setting-screenscraper_user = ScreenScraper username
setting-screenscraper_user-help = Your own ScreenScraper account. Its level sets how much the Depot may ask each day.
setting-screenscraper_password = ScreenScraper password
setting-screenscraper_password-help = The password of that account.
setting-itad_api_key = IsThereAnyDeal API key
setting-itad_api_key-help = For price history.
setting-discord_client_id = Discord application ID
setting-discord_client_id-help = Lets people sign in with Discord. It also needs the client secret and the public address.
setting-discord_client_secret = Discord client secret
setting-discord_client_secret-help = From the OAuth2 page of your Discord application.
setting-discord_bot_token = Discord bot token
setting-discord_bot_token-help = The bot runs while a token is set. Choose its channels under Discord.
setting-backup_dir = Backup folder
setting-backup_dir-help = Copies of the database and certificate go here, never the games. Another disk or a NAS is best. In Docker, mount it in compose.yaml and use the path inside the container, such as /backups.
setting-backup_interval_hours = Hours between backups
setting-backup_interval_hours-help = From 1 to 720.
setting-backup_keep = Backups to keep
setting-backup_keep-help = Older backups are deleted.
setting-log_level = Log level
setting-log_level-help = How much the server writes to its log. Choose Detailed only while you look for a problem.
setting-wake_on_lan = Wake PCs over the network
setting-wake_on_lan-help = Lets people wake their own PCs from their phone. In Docker, this needs host networking.
setting-wake_on_lan_broadcast = Wake address
setting-wake_on_lan_broadcast-help = Your network's broadcast address, such as 192.168.1.255, when the Depot has several networks.

layout-bind_addr = Listening address
layout-bind_addr-reason = Docker publishes this port, so it is set where the container starts.
layout-data_dir = Data folder
layout-data_dir-reason = These settings are stored inside it, so it has to be known first.
layout-admin_dir = Admin page files
layout-admin_dir-reason = They ship with the Depot.
layout-tls_cert_file = Certificate file
layout-tls_cert_file-reason = It is mounted into the container as a secret.
layout-tls_key_file = Certificate key file
layout-tls_key_file-reason = It is mounted into the container as a secret.
layout-settings_key_file = Settings key file
layout-settings_key_file-reason = It opens the secrets saved here, so it cannot be kept with them.

setting-problem-missing = This is needed too.
setting-problem-missing-prowlarr_url = Downloads need a search source: type Prowlarr's address, or add a Torznab feed.
setting-problem-missing-qbittorrent_url = A search source needs qBittorrent to download what it finds. Fill it in, then save them together.
setting-problem-missing-import_dir = A search source and qBittorrent need an import folder for what they download. Choose one, then save them together.
setting-problem-type_again = Type this again to use it with another address. A saved secret goes only to the server it was saved for.
setting-problem-type_again-torznab_urls = Type the feeds again: FlareSolverr opens them, so their keys would go to its new address.
setting-problem-file = The file named by { $variable } in the server's environment cannot be read, or the value is set twice there.
setting-problem-conflict-trusted_proxy = The server's environment has certificate files, so a proxy would be ignored. Use one of the two.
setting-problem-conflict-import_dir = Choose a folder of its own. It cannot be or contain the data folder, the backup folder or a storage folder.
setting-problem-conflict-qbittorrent_api_key = Use an API key, or a username and password, not both.
setting-expected-text = Use letters, digits and signs on one line.
setting-expected-web_address = Use an address that starts with http:// or https://, without a username, a password or a question mark.
setting-expected-ip_address = Use an IP address, such as 192.168.1.10.
setting-expected-folder = Use a full path, such as /games.
setting-expected-folder_list = Use full paths, one per line, such as /games.
setting-expected-number = Use a whole number from { $min } to { $max }.
setting-expected-switch = Choose on or off.
setting-expected-path_map = Write two full paths with an equals sign between them, such as /downloads=/data/downloads.
setting-expected-log_level = Use error, warn, info, debug or trace.
setting-expected-secret = Paste the key as one word, without spaces.
setting-expected-secret_list = Use full addresses that start with http:// or https://, one per line.
setting-expected-public_url = Use an address that starts with https://, with nothing after the host and port, such as https://192.168.1.20:8787.
setting-expected-qbittorrent_category = Use up to 64 letters, digits, dashes and underscores.
setting-expected-discord_client_id = Use the application ID, a number of up to 20 digits.
setting-error-unknown = There is no setting named { $name }, or it was sent twice.
setting-error-no-key = The Depot cannot encrypt secrets: its settings key is missing or damaged. Open Diagnostics.
setting-error-public = Public mode needs a real certificate or a trusted proxy. Set one first, then choose public.
setting-error-other-service = A test takes only the settings of the service it tests.
error-restarting = The Depot is about to restart. Try again in a minute.

service-purpose-igdb = Descriptions, genres and series for your games.
service-purpose-steamgriddb = Covers, heroes and logos.
service-purpose-steam = Steam achievements, owned games and profiles.
service-purpose-retroachievements = Achievements for emulated games.
service-purpose-modio = Mods from mod.io.
service-purpose-itad = Price history and lowest prices.
service-purpose-screenscraper = Box art, scans and manuals for console games.
service-purpose-prowlarr = Searches your indexers for approved requests.
service-purpose-torznab = Searches feeds from Jackett or an indexer.
service-purpose-flaresolverr = Gets Torznab feeds past challenge pages.
service-purpose-qbittorrent = Downloads approved requests.
service-purpose-discord = A bot that answers commands and posts in your server.

service-step-igdb-1 = Sign in to the Twitch developer console. Your Twitch account needs two-factor authentication.
service-step-igdb-2 = Register an application. Use http://localhost as its redirect address and Confidential as its client type.
service-step-igdb-3 = Open the application, copy its client ID, then press New Secret and copy the secret.
service-step-steamgriddb-1 = Sign in to SteamGridDB with your Steam account.
service-step-steamgriddb-2 = Open Preferences, then API.
service-step-steamgriddb-3 = Generate a key and copy it.
service-step-steam-1 = Sign in to Steam on the web API key page.
service-step-steam-2 = Type any domain name, such as localhost, and register.
service-step-steam-3 = Copy the key.
service-step-retroachievements-1 = Sign in to RetroAchievements and open your settings.
service-step-retroachievements-2 = Find the Keys section.
service-step-retroachievements-3 = Copy the web API key.
service-step-modio-1 = Sign in to mod.io and open the API access page.
service-step-modio-2 = Accept the API terms and create a key.
service-step-modio-3 = Copy the API key.
service-step-itad-1 = Sign in to IsThereAnyDeal and open My apps.
service-step-itad-2 = Register an app. IsThereAnyDeal has paused new registrations for now and expects to open them again in early 2027.
service-step-itad-3 = Copy the API key of your app.
service-step-screenscraper-1 = Create a ScreenScraper account.
service-step-screenscraper-2 = Ask for a developer ID and password on ScreenScraper's forum.
service-step-screenscraper-3 = Type the developer ID and password, then your own username and password.
service-step-prowlarr-1 = Open Prowlarr, then Settings, then General.
service-step-prowlarr-2 = Copy the API key.
service-step-prowlarr-3 = Type Prowlarr's address as the Depot reaches it, such as http://prowlarr:9696.
service-step-torznab-1 = Open Jackett and add your indexers.
service-step-torznab-2 = Press Copy Torznab Feed beside each indexer.
service-step-torznab-3 = Paste each address on its own line, with the apikey from the top of Jackett's page at its end.
service-step-flaresolverr-1 = Run FlareSolverr where the Depot can reach it.
service-step-flaresolverr-2 = Type its address, such as http://flaresolverr:8191.
service-step-flaresolverr-3 = Add at least one Torznab feed: only feeds use it.
service-step-qbittorrent-1 = In qBittorrent, open Options, then Web UI, and turn the web interface on.
service-step-qbittorrent-2 = Create an API key there, or use the web interface's username and password.
service-step-qbittorrent-3 = Type its address as the Depot reaches it, such as http://qbittorrent:8080.
service-step-discord-1 = Open the Discord developer portal and create an application.
service-step-discord-2 = Open its Bot page, press Reset Token and copy the token.
service-step-discord-3 = On the Installation page, choose the bot and applications.commands scopes, then use the install link to add the bot to your server.

test-works = { $service } works.
test-refused = { $service } refused this key. Copy it again from { $service }, then test once more.
test-refused-login = { $service } refused this sign-in. Check the username and password, then test once more.
test-unreachable = { $service } did not answer. Check that the server has internet access, then try again in a few minutes.
test-unreachable-local = { $service } did not answer. Check that it runs and that the Depot can reach this address: inside Docker, localhost is the Depot itself.
test-not_configured = { $service } is not set up yet. Fill in its fields first.
test-unexpected = { $service } sent an answer the Depot does not understand. Try again later.
test-unexpected-local = Something answered at this address, but it is not { $service }. Check the address and the port.

check-title-start = Last start
check-title-version = Version
check-title-database = Database
check-title-data_folder = Data folder
check-title-storage = Storage folder { $subject }
check-title-storage-none = Storage folders
check-title-import = Import folder
check-title-backup = Backups
check-title-disk_space = Disk space for { $subject }
check-title-public_address = Public address
check-title-access_mode = Access mode
check-title-clock = Clock
check-title-secrets = Saved secrets
check-title-environment = Server environment
check-title-service = { $subject }
check-title-discord_bot = Discord bot
check-title-wake_on_lan = Wake PCs over the network

check-start_ok = The Depot started with your settings.
check-start_left_out = The Depot started without these settings, because they are not valid: { $names }.
check-start_left_out-fix = Open Settings, correct them, then restart the Depot.
check-start_previous = The saved settings did not start, so the Depot uses the last ones that worked.
check-start_previous-fix = Open Settings, correct your last changes, then restart the Depot.
check-start_environment = The saved settings did not start, so the Depot uses only the server's environment.
check-start_environment-fix = Open Settings, correct your last changes, then restart the Depot.
check-start_import = The import folder cannot be used, so imports and downloads are off.
check-start_import-fix = Check that the folder exists and that the Depot may write to it, then restart the Depot.
check-start_public = Public mode needs a real certificate or a trusted proxy, so the Depot accepts only your local network.
check-start_public-fix = Set certificate files in the server's environment, or a trusted proxy in Settings, then restart the Depot.
check-start_undone = Nobody used this page after the last change, so the Depot went back to what worked: { $names }.
check-start_undone-fix = Check the value, change it again, restart, then open this page within { $minutes } minutes.
check-version_ok = This is Patina Depot { $version }.
check-database_ok = The database reads and writes.
check-database_failed = The database cannot be written.
check-database_failed-fix = Check that the data folder's disk is not full and that the Depot may write to it.
check-data_folder_ok = The Depot can write to its data folder.
check-data_folder_failed = The Depot cannot write to its data folder.
check-data_folder_failed-fix = Give the Depot's user write access to the folder. In the Docker image, that user has the ID 10001.
check-storage_ok = { $count ->
    [one] { $count } game found.
   *[other] { $count } games found.
}
check-storage_empty = No game was found in this folder.
check-storage_empty-fix = Put games in platform and format folders, such as pc/native/My game or ps2/iso/My game, then scan the library.
check-storage_missing = This folder does not exist for the Depot.
check-storage_missing-fix = Check the path in Settings. In Docker, mount the folder in compose.yaml and use the path inside the container.
check-storage_unreadable = The Depot cannot read this folder.
check-storage_unreadable-fix = Give the Depot's user read access to the folder. In the Docker image, that user has the ID 10001.
check-storage_none = No storage folder is set, so the library is empty.
check-storage_none-fix = Open Settings, then Library and storage, and add the folder that holds your games.
check-shares_ok = The Depot sees the shares folder.
check-shares_failed = The Depot cannot read the shares folder.
check-shares_failed-fix = Check that the shares are mounted on the server. In Docker, mount them in compose.yaml with rslave propagation, so shares mounted later show up too.
check-import_disk_ok = This import disk can be read.
check-import_disk_away = This import disk is away. What is known about it stays, and the import goes on when it is back.
check-import_disk_away-fix = Check that the share is mounted on the server, or remove the disk in Imports.
check-import_disk_read_only = The Depot cannot write to this import disk, so its games are copied and stay on it too.
check-import_disk_read_only-fix = Give the Depot's user write access to the folder, or choose Copy for this disk. In the Docker image, that user has the ID 10001.
check-import_ok = The Depot can write to the import folder.
check-import_failed = The Depot cannot write to the import folder.
check-import_failed-fix = Check that the folder exists and give the Depot's user write access. In the Docker image, that user has the ID 10001.
check-backup_ok = The last backup is { $hours ->
    [one] { $hours } hour
   *[other] { $hours } hours
} old.
check-backup_off = Backups are off. A broken disk would lose people, keys and history.
check-backup_off-fix = Open Settings, then Backups, and choose a folder on another disk.
check-backup_none = No backup was made yet.
check-backup_none-fix = The first one is made a few minutes after a start. If it does not come, check the folder.
check-backup_old = The last backup is { $hours } hours old, later than planned.
check-backup_old-fix = Check that the backup folder is mounted and has space, then look at the log below.
check-backup_failed = The Depot cannot write to the backup folder.
check-backup_failed-fix = Check that the folder is mounted and give the Depot's user write access. In the Docker image, that user has the ID 10001.
check-disk_ok = { $free } GB free of { $total } GB.
check-disk_low = Only { $free } GB free of { $total } GB.
check-disk_low-fix = Free some space or move games to another disk. Uploads and backups stop when the disk is full.
check-public_address_ok = Launchers can use the public address, and the certificate matches.
check-public_address_none = No public address is set, so invite links hold the address the Depot listens on.
check-public_address_none-fix = Open Settings, then General, and type the address other devices use, such as https://192.168.1.20:8787.
check-public_address_loopback = The public address works on this machine only.
check-public_address_loopback-fix = Open Settings, then General, and use the machine's address on your network or its domain name.
check-public_address_no_answer = The Depot could not reach its own public address from here.
check-public_address_no_answer-fix = Open the address from another device. If it works there, ignore this. If not, check the port, the firewall and the router.
check-public_address_other = Another certificate answers at the public address, so launchers refuse to link.
check-public_address_other-fix = Check that the address leads to this Depot. If a reverse proxy answers there, set it as the trusted proxy.
check-public_address_name = The certificate at the public address is for another name.
check-public_address_name-fix = Use the name written in the certificate as the public address, or get a certificate for this name.
check-public_address_certificate = Launchers do not trust the certificate at the public address.
check-public_address_certificate-fix = Renew the certificate, and include its whole chain in the file.
check-access_mode_ok = The Depot accepts { $mode }.
check-access_mode_waiting = The Depot still accepts { $mode }: the new access mode waits for a restart.
check-access_mode_waiting-fix = Restart the Depot.
check-access_mode_address = The Depot accepts { $mode }, but the public address is outside of it.
check-access_mode_address-fix = Choose the access mode that matches the address, or change the address.
access-lan = devices on your local network
access-tailscale = devices on your tailnet
access-public = devices from anywhere
check-clock_ok = The clock is right.
check-clock_off = The clock is wrong by { $seconds } seconds. Sign-ins, backups and certificates depend on it.
check-clock_off-fix = Turn on time synchronisation on the machine that runs the Depot.
check-clock_unknown = The Depot could not compare its clock, because it has no answer from the internet.
check-clock_unknown-fix = If the server should have internet access, check its network and DNS.
check-secrets_ok = Every saved secret opens.
check-secrets_unreadable = These secrets do not open with this Depot's key and count as not set: { $names }.
check-secrets_unreadable-fix = This happens after restoring a backup on another machine. Type them again in Settings, remove the ones you no longer use, or put the old settings key back and restart the Depot.
check-secrets_no_key = The settings key is missing or damaged, so secrets can be neither saved nor read.
check-secrets_no_key-fix = Put the key file back. If it is lost, delete the damaged file, restart the Depot, then type the secrets again.
check-environment_ok = No setting is set twice.
check-environment_overridden = These are set in the server's environment too, and the values saved here win: { $names }.
check-service_works = { $service } works.
check-service_refused = { $service } refuses the Depot.
check-service_unreachable = { $service } does not answer.
check-service_unexpected = { $service } gives an answer the Depot does not understand.
check-discord_bot_ok = The bot is connected.
check-discord_bot_offline = The bot is not connected.
check-discord_bot_offline-fix = Test the bot token in Settings. After a start, the bot needs a minute to connect.
check-wake_on_lan_ok = The Depot is on your network and can wake PCs.
check-wake_on_lan_bridge = The Depot is on Docker's own network, so wake packets do not reach your PCs.
check-wake_on_lan_bridge-fix = Use network_mode: host in compose.yaml in place of ports, then start the container again.

detail-path = Folder
detail-free = Free space
detail-total = Size
detail-games = Games
detail-settings = Settings
detail-version = Version
detail-interval = Hours between backups
detail-difference = Seconds off
detail-certificate = Certificate
detail-system = System

report-title = Patina Depot diagnostics
report-checked = Checked
report-running = Running for
report-minutes = { $minutes } min
report-log = Recent warnings and errors
report-log-none = None.
report-ok = OK
report-warning = Warning
report-problem = Problem

# The Discord redirect address, opened by hand
discord-page-title = This address is for Discord
discord-page-purpose = Discord sends people back here after they sign in. Opening it yourself does nothing.
discord-page-link = Link Patina to this Depot
discord-page-link-1 = Ask the Depot's owner for a link. The owner creates it in the admin page, under People.
discord-page-link-2 = In the Patina app on your PC, open Settings, then Depot.
discord-page-link-3 = Paste the link and choose Link Depot, or sign in with Discord there if the owner turned it on.
discord-page-owner = If you are the owner
discord-page-owner-help = Copy this page's address into the Discord developer portal, in your application, under OAuth2, Redirects. It has to match exactly.
