app-name = Depot
nav-label = Sections
nav-dashboard = Dashboard
nav-games = Games
nav-users = People
nav-setup-reports = Setup reports
nav-settings = Settings
signed-in-as = Signed in as { $username }
never = Never

## Actions
action-sign-in = Sign in
action-sign-out = Sign out
action-retry = Try again
action-scan = Scan library
action-edit = Edit
action-save = Save
action-cancel = Cancel
action-close = Close
action-done = Done
action-approve = Make available
action-clear-setup = Remove setup
action-add-user = Add person
action-create-key = Create key
action-revoke = Revoke
action-edit-access = Choose games
action-enable = Enable
action-disable = Disable
action-delete = Delete
action-copy = Copy link
action-copied = Copied
action-accept = Use as setup
action-dismiss = Dismiss

## Errors
error-not_found = That item no longer exists. Refresh the page.
error-unauthorized = Your session ended. Sign in again.
error-forbidden = This action is not allowed.
error-invalid_input = Check the values and try again.
error-conflict = That name is already used.
error-rate_limited = Too many attempts. Wait a moment, then try again.
error-rate_limited-wait = Too many attempts. Try again in { $seconds } seconds.
error-internal = The Depot could not finish this. Open Diagnostics to see its log, then try again.
error-network = The Depot did not answer. Check that it is running, then try again.

## Sign in
sign-in-title = Patina Depot
sign-in-description = Sign in as the owner.
sign-in-unreachable = Cannot reach the Depot
sign-in-refused = Wrong username or password.
field-username = Username
field-password = Password

## Dashboard
dashboard-error = Cannot load the dashboard
library-scanning = Scanning
stat-games = Games
stat-library-size = Library size
stat-last-scan = Last scan
files-to-hash = { $count ->
    [one] 1 file left to check
   *[other] { $count } files left to check
}
panel-to-do = To do
pending-none = Nothing waiting for you.
pending-review = { $count ->
    [one] 1 game to review
   *[other] { $count } games to review
}
pending-executable = { $count ->
    [one] 1 PC game has no executable
   *[other] { $count } PC games have no executable
}
pending-setup-reports = { $count ->
    [one] 1 setup report to read
   *[other] { $count } setup reports to read
}
panel-storage = Storage
storage-none = No storage folder is configured.
storage-available = Available
storage-free = { $free } free of { $total }
storage-unavailable = Not reachable
scan-failures = { $count ->
    [one] The last scan could not read 1 item:
   *[other] The last scan could not read { $count } items:
}
panel-activity = People, last 30 days
column-user = Person
column-last-seen = Last seen
column-downloaded = Downloaded
panel-popular = Popular, last 30 days
popular-empty = No downloads in the last 30 days.
downloaders = { $count ->
    [one] 1 person
   *[other] { $count } people
}

## Games
games-filter-label = Show
games-filter-all = All
games-filter-review = To review
games-filter-ready = Available
games-filter-missing = Missing
games-search = Search games
games-error = Cannot load the games
games-empty = No games yet
games-empty-help = Put games in a storage folder, using platform and format folders such as pc/native or ps2/iso, then scan the library.
games-no-match = No game matches
game-hashing = checked { $done } of { $total } files
game-missing = Missing
game-review = To review
game-needs-executable = Needs an executable
game-ready = Available
field-title = Title
field-version = Version
field-executable = Executable
field-executable-help = The file players start. The first one is Patina's guess.
executables-none = This game has no file that looks like a program.
executable-unset = Not chosen
executable-suggested = { $path } ({ $size }), suggested
field-arguments = Launch arguments
field-arguments-help = Separated by spaces. Put values with spaces in quotes.
field-setup = Setup before the first launch
setup-none = None. Players see a checklist of the installers Patina finds.
setup-winetricks = Windows components: { $verbs }

## People
users-description = Each person gets their own keys, one per device. A key links a launcher to this Depot.
users-error = Cannot load people
users-empty = No one yet
users-empty-help = Add a person, then create a key and send them its link.
add-user-title = Add a person
field-username-help = Lowercase letters, digits, dots, dashes and underscores.
field-display-name = Display name
access-all-games = Sees every game
access-some-games = { $count ->
    [one] Sees 1 game
   *[other] Sees { $count } games
}
user-disabled = Disabled
keys-title = Keys
keys-empty = No active key. Create one to link a launcher.
key-last-seen = Last used { $date }
key-never-used = Never used
create-key-title = New key for { $name }
field-key-label = Device
field-key-label-help = Where the key is used, such as Steam Deck or desktop.
key-created-title = Key created
key-created-description = Send this link to { $name }. Opening it in Patina links their launcher to this Depot.
field-link = Link
key-created-once = This is the only time the link is shown. The Depot keeps only a fingerprint of the key.
key-created-qr = QR code of the link
key-created-qr-hint = Scan it with Patina Companion on a phone to link it with this key.
access-title = Games for { $name }
access-all-games-label = Every game
access-all-games-help = Includes games you add later.
delete-user-title = Delete { $name }?
delete-user-description = Their keys stop working at once. Their launchers keep the games already installed.

## Setup reports
setup-reports-description = Steps players ran before a game's first launch. Use one as the game's setup and every player gets it.
setup-reports-error = Cannot load setup reports
setup-reports-empty = No setup reports
setup-report-from = From { $name }, { $date }
setup-report-deleted-user = a deleted person
setup-report-accept-help = Check each program before you accept: players run these steps on their computer.

## Settings
settings-error = Cannot load the settings
field-depot-name = Depot name
field-depot-name-help = Shown in launchers linked to this Depot.
field-access-mode = Who can reach the Depot
access-mode-lan = Home network
access-mode-tailscale = Tailscale
access-mode-public = Internet
access-mode-lan-help = Only devices on your network. Launchers find the Depot by themselves.
access-mode-tailscale-help = Devices on your tailnet, wherever they are.
access-mode-public-help = Anyone who has a key, from anywhere. Put the Depot behind a domain with a trusted certificate.
settings-saved = Saved.

## Alerts and backups
app-title = Patina Depot
panel-alerts = Needs attention
action-notify = Notify me on this computer
alert-disk_low = The disk holding { $subject } is almost full.
alert-storage_unavailable = { $subject } cannot be read. Check that the disk is connected and mounted.
alert-scan_failed = The last library scan could not read some files. The storage panel lists them.
alert-backup_failed = The last backup failed. The log in Diagnostics says why.
alert-import_failed = { $subject } could not be imported. The imports page says why.
alert-search_unavailable = The search source { $subject } is not answering. Check that it runs and that its key is right.
alert-downloader_unavailable = qBittorrent is not answering or refused the login. Check that it runs, then test it in Settings.
panel-backups = Backups
backups-schedule = Every { $hours } hours, keeping the last { $keep }.
backups-last = Last backup: { $date }.
backups-none-yet = No backup yet.
backups-off = Off. A broken disk would lose people, keys and history.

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
action-upload = Upload files
action-import = Import
field-platform = Platform
field-format = Format
field-format-help = The file type the emulator opens. Several fit this platform.
system-files-title = System files
system-files-help = Product keys, firmware and BIOS in each platform's system folder. A person gets them only when they can play a game of that platform.
system-files-error = Could not load the system files.
system-files-empty = No system files yet. Import keys, firmware or a BIOS from Imports.
system-files-count = { $count ->
    [one] { $count } file
   *[other] { $count } files
}
system-files-shared = Shared with launchers
system-files-hashing = Computing checksums
imports-version-help = Optional. A game already on the Depot with another version gets this as a new build.
build-current = Current build
build-previous = Previous build
delete-build-title = Delete { $title } { $version }?
delete-build-description = The build's files are deleted from the Depot's storage. Launchers keep getting the current build, and people keep their access.
action-delete-build = Delete this build
action-delete-game = Delete the game
delete-game-title = Delete { $title }?
delete-game-description = { $builds ->
    [one] Its files are deleted from the Depot's storage for good, and nobody can download it any more.
   *[other] Its { $builds } builds and all their files are deleted from the Depot's storage for good, and nobody can download it any more.
}
delete-game-installed = Copies people already installed keep working. To keep the files, hide the game instead.
delete-game-missing = Its files were not found, so it only leaves the list. If they are on a disk that is away, it comes back with the disk.
field-import-what = What it is
imports-what-game = A game
imports-dialog-title-system = Import system files
imports-dialog-help-system = Check what { $name } is.
imports-guess-system = { $kind }, { $size }
imports-system-help = The files go to the platform's system folder and replace what is there. Launchers can download them when they can play that platform.
system-kind-switch_keys = Switch product keys
system-kind-switch_firmware = Switch firmware
system-kind-ps2_bios = PlayStation 2 BIOS
imports-description = Add games by uploading them or by putting them in the inbox folder. The Depot unpacks archives safely and files each game in its own library.
imports-error = Could not load the import inbox.
imports-off-title = Imports are off
imports-off-body = Choose a folder the Depot can write to, then restart the Depot.
imports-upload = Upload
imports-upload-help = Files up to { $size }. Zip, 7z and RAR archives are unpacked when you import them.
imports-uploading = Uploading { $name }
imports-too-large = The file is larger than the import limit of { $size }.
imports-inbox = Inbox
imports-inbox-help = Uploads land here, along with files and folders put in the inbox folder on the Depot. Check the guess, then import.
imports-empty = The inbox is empty.
imports-guess = { $title }, { $platform }, { $size }
imports-platform-unknown = platform unknown
imports-importing = Unpacking and filing into the library
imports-importing-badge = Importing
imports-failed-badge = Failed
imports-verified-badge = Matched by hash
imports-failed = The import failed. The log in Diagnostics says why.
imports-dialog-title = Import a game
imports-dialog-help = Check what { $name } is. The game then waits in Games for you to make it available.
imports-choose-platform = Choose a platform
imports-choose-format = Choose a format

## Requests
nav-requests = Requests
requests-description = Games and system files people asked for. Approve what you will get, then mark it ready with the game that answers it: everyone who asked gets access.
requests-error = Could not load requests
requests-empty = No requests
requests-empty-help = People ask for games from Discover in their launcher.
requests-to-answer = To answer
requests-in-progress = In progress
requests-closed = Closed
pending-requests = { $count ->
    [one] 1 request to answer
   *[other] { $count } requests to answer
}
action-approve-request = Approve
action-decline = Decline
action-mark-ready = Mark ready
request-asked-by = Asked by { $name } on { $date }
request-followed-by = { $name } also wants it, since { $date }
request-no-followers = Nobody follows this request any more.
request-reason = Reason given: { $reason }
request-status-requested = Requested
request-status-approved = Approved
request-status-searching = Searching
request-status-found = Found
request-status-downloading = Downloading
request-status-importing = Importing
request-status-ready = Ready
request-status-declined = Declined
request-status-cancelled = Withdrawn
fulfil-title = Mark { $title } ready
fulfil-help-game = Choose the game that answers this request. Everyone who asked gets access to it.
fulfil-help-system = People get system files when they can play a game of the platform. Make sure the file is in the platform's system folder first.
fulfil-game = Game
fulfil-choose = Choose a game
fulfil-no-games = No games on the Depot yet. Import the game first.
decline-title = Decline { $title }?
decline-reason = Reason
decline-reason-help = Optional. Shown to everyone who asked.
user-receives-alerts = Depot alerts
user-receives-alerts-help = Their launcher tells them when the disk is almost full, storage is unreachable, or a scan, backup or import fails.

action-search-now = Search now
action-see-releases = See releases
action-download-release = Download
request-download-progress = Download progress
acquisition-note-no_match = No release passed the filters. The Depot searches again every 6 hours, or pick one in See releases.
acquisition-note-download_failed = The last download failed. That release is blocked and the Depot is searching for another.
acquisition-note-import_failed = The download finished but could not be imported. It waits in Imports: import it there, then mark this request ready.
acquisition-note-waiting_for_review = Imported. Review the game in Games; the request is ready as soon as the game is.
releases-title = Releases for { $title }
releases-description = What the last search found, best first. Rejected releases say why; you can still download one.
releases-error = The releases could not be loaded
releases-empty = Nothing found yet
releases-empty-help = Search now, or check that the search sources answer in Settings.
release-seeders = { $count } seeders
release-score = Score { $score }
release-grabbed = Downloading
rejection-different_game = Another game
rejection-wrong_platform = Wrong platform
rejection-update_only = Update only
rejection-dlc_only = DLC only
rejection-trainer = Trainer
rejection-crack_only = Crack or fix only
rejection-not_a_game = Not a game
rejection-video = Video
rejection-pack = Pack of games
rejection-wrong_operating_system = Other system
rejection-foreign_language = Other language
rejection-suspicious = Looks fake
rejection-too_small = Too small
rejection-too_large = Too large
rejection-no_seeders = No seeders
rejection-blocked = Failed before
acquisition-title = Search and download, right now
acquisition-description = Approved game requests are searched on these sources and downloaded with qBittorrent.
acquisition-off = Off. It starts once an import folder, qBittorrent, and Prowlarr or a Torznab feed are set and the Depot has restarted.
acquisition-source = { $kind } at { $name }
acquisition-source-flaresolverr = { $kind } at { $name }, through FlareSolverr
acquisition-kind-prowlarr = Prowlarr
acquisition-kind-torznab = Torznab feed
acquisition-download-client = qBittorrent
acquisition-download-client-version = qBittorrent { $version }
acquisition-reachable = Answering
acquisition-unreachable = Not answering
acquisition-unknown = Not checked yet
acquisition-error = The search and download status could not be loaded

# Chat moderation
nav-chat-reports = Chat reports
chat-reports-description = Messages people reported to you. You never see a conversation, only what someone reported.
chat-reports-error = The reports could not be loaded
chat-reports-empty = No reported messages
chat-report-between = From { $from } to { $to }
chat-report-dates = Sent { $sent }, reported { $reported }
chat-report-delete = Delete message
chat-report-already-deleted = The sender deleted this message already.
chat-report-mute-help = To stop someone sending messages, mute them on the Users page, or turn chat off for one of their keys.
user-chat = Chat
user-chat-help = They can message their friends.
user-chat-muted-until = Muted until { $date }: they can read but not send.
action-unmute = Unmute
action-mute-hours = { $hours ->
    [1] Mute 1 hour
    [24] Mute 1 day
    [168] Mute 1 week
   *[other] Mute { $hours } hours
}
action-turn-chat-off = Turn chat off
action-turn-chat-on = Turn chat on

# Discord sign-in
nav-discord = Discord
discord-description = People can link a launcher by signing in with Discord. A Discord account you have not let in waits here.
discord-error = Could not load Discord sign-in.
discord-setup = Setup
discord-configured = Discord sign-in is on. In the Discord developer portal, this must be the application's OAuth2 redirect. It is only for Discord and does not link a launcher:
discord-not-configured = Discord sign-in is off. It needs an application ID, a client secret and the public address.
discord-requests-empty = No Discord account is waiting.
discord-request-date = Signed in { $date }
discord-link-to = Person
discord-new-person = New person
action-let-in = Let in
user-discord = Discord
user-discord-linked = Signs in as { $name }. Their keys stay when you unlink.
action-unlink-discord = Unlink Discord

# Storage and quotas
nav-storage = Storage
storage-description = Where the game files take space, and identical files kept more than once.
storage-error = Could not load storage use.
storage-paths = Storage paths
storage-path-games = { $count ->
    [one] 1 game, { $size }
   *[other] { $count } games, { $size }
}
storage-platforms = By platform
storage-largest = Largest games
storage-game-count = { $count ->
    [one] 1 game
   *[other] { $count } games
}
storage-empty = No game files yet.
storage-duplicates = Duplicate files
storage-duplicates-none = No identical files of 1 MiB or more are kept twice.
storage-duplicates-total = Extra copies take { $size }. Remove a copy from its game folder, then rescan.
storage-duplicate-copies = { $count } copies of { $size }
action-set-quota = Download limit
key-usage-month = { $used } in 30 days
key-quota-day = { $used } of { $total } a day
key-quota-month = { $used } of { $total } in 30 days
quota-title = Download limit for { $label }
quota-help = Counts this key's Depot downloads over the last 24 hours or 30 days. It applies at once; a file that already started finishes.
quota-period = Limit
quota-none = No limit
quota-period-day = Per day (24 hours)
quota-period-month = Per month (30 days)
quota-amount = Gigabytes
nav-challenges = Challenges
challenges-description = Challenges for everyone on the Depot. Players see the results in their launcher, with each person's privacy applied. Group moderators set their own group challenges.
challenges-error = Could not load the challenges
challenges-empty = No challenges for everyone right now.
challenges-new = Start a challenge
field-challenge-title = Title
field-challenge-goal = Goal
field-challenge-game = Game
field-challenge-length = Length
challenge-kind-beat_game = Beat a game
challenge-kind-most_playtime = Most playtime
challenge-any-game = Any game
challenge-pick-game = Pick a game
challenge-days = { $count ->
    [one] { $count } day
   *[other] { $count } days
}
challenge-goal-beat = Beat { $title }
challenge-goal-playtime = Play the most, any game
challenge-goal-playtime-game = Play { $title } the most
challenge-goal-unlock = Unlock { $achievement } in { $title }
challenge-window = From { $start } to { $end }
action-start-challenge = Start challenge
discord-bot = Discord bot
discord-bot-description = The bot answers slash commands (request, status, recap, whoplays, profile) for people whose Discord account you linked, and posts to the channels you choose.
discord-bot-error = Could not load the Discord bot.
discord-bot-not-configured = The bot is off. It needs a bot token.
discord-bot-connected = Signed in to Discord.
discord-bot-disconnected = Not signed in to Discord. Check the token; the Depot tries again on its own.
discord-bot-language = Language of posts
discord-bot-language-en = English
discord-bot-language-fr = French
discord-bot-activity_channel = Sessions
discord-bot-played_together_channel = Played together
discord-bot-new_games_channel = New games
discord-bot-requests_channel = Fulfilled requests
discord-bot-recaps_channel = Yearly recap
discord-bot-channel-hint = A channel id (in Discord, turn on developer mode, then right-click the channel and copy its id). Empty posts nothing.
discord-bot-privacy = Posts show only what everyone on the Depot may see: activity people opened to the community, and games every account may download.
discord-bot-saved = Saved. The bot uses it from its next post.

# Settings page
settings-sections = Settings sections
settings-section-general = General
settings-section-general-help = What this Depot is called and where launchers find it.
settings-section-access = Access
settings-section-access-help = Who may connect, and through what.
settings-section-library = Library and storage
settings-section-library-help = Where your games are, and what people may add.
settings-section-imports = Imports and downloads
settings-section-imports-help = Where new games land, and what finds and downloads the ones people ask for.
settings-section-metadata = Metadata and stores
settings-section-metadata-help = All optional. A key set here serves every linked launcher, and launchers never see it.
settings-section-discord = Discord
settings-section-discord-help = Signing in with Discord, and a bot for your server. Both are optional.
settings-section-backups = Backups
settings-section-backups-help = Copies of the database and certificate. Saved secrets need the settings key too, which stays out of backups.
settings-section-advanced = Advanced
settings-section-advanced-help = Rarely needed.
settings-search-and-download = Search and download
settings-search-help = Optional. Finds approved requests on your own indexers and downloads them with qBittorrent. A search source (Prowlarr or Torznab), qBittorrent and the import folder work only together: fill them in, then save once.
settings-layout = Set where the Depot starts
settings-layout-help = The container or the start command decides these. They are shown here, not changed.
settings-changed = { $count ->
    [one] 1 change not saved
   *[other] { $count } changes not saved
}
settings-unchanged = Nothing to save.
settings-saved-restart = Saved. Restart the Depot to apply it.
settings-refused = Not saved. Correct the marked fields, then save again.
field-depot-name-needed = Type a name.
setting-not-set = Not set
setting-not-saved = Not saved
setting-from-environment = From the server's environment
setting-waits = Waits for a restart
setting-unreadable = The Depot can no longer open this saved secret. Type it again, or remove it.
setting-clears = Saving leaves this empty.
setting-clears-to-default = Saving goes back to the default: { $value }.
setting-clears-to-environment = Saving goes back to { $variable } from the server's environment.
setting-environment-stays = { $variable } sets this in the server's environment. Remove it there to leave this empty.
secret-set = Set and hidden
log-level-error = Errors only
log-level-warn = Warnings and errors
log-level-info = Normal
log-level-debug = Detailed
log-level-trace = Everything
action-replace = Replace
action-replace-named = Replace { $name }
action-remove = Remove
action-remove-named = Remove { $name }
action-keep-secret = Keep the current one
action-show-secret = Show what you type
action-hide-secret = Hide what you type
action-clear-setting = Clear
action-use-environment = Use the environment's value
action-use-address = Use { $address }
proxy-seen = A proxy has reached the Depot from this address.
proxy-found = A device on your network passed on requests to the Depot from this address. If it is your proxy, use it.
proxy-find = If the Depot is behind a proxy, open its public address once in another tab, even if it shows an error. The address the proxy uses then shows here.
proxy-not-seen = No proxy has reached the Depot from { $address }. If this address is wrong, nobody can open the Depot, you included, until it undoes the change after { $minutes } minutes.
proxy-page-stops = The Depot then answers through the proxy only: { $address } stops working. Use the public address instead.
proxy-only = The Depot then answers through this proxy only.
action-discard = Discard
action-copy-address = Copy

# Services
service-set-up = Set up
service-incomplete = Incomplete
service-not-set-up = Not set up
service-how-to-key = How to get this key
service-how-to-set-up = How to set this up
service-open-page = Open { $host }
service-testing = Asking the service.
service-test-typed = Tests what you typed, with the saved values for the rest. Nothing is saved.
service-test-fields = Correct the marked fields first.
service-version = Version { $version }.
action-test = Test { $service }
discord-sign-in = Sign in with Discord
discord-sign-in-help = People can link a launcher with their Discord account once you let them in.
discord-sign-in-step-1 = In the Discord developer portal, open your application, or create one. The bot can use the same one.
discord-sign-in-step-2 = Open OAuth2 and add this address as a redirect:
discord-sign-in-step-2-no-address = Open OAuth2 and add the Depot's redirect address, which needs the public address.
discord-sign-in-step-3 = Copy the client ID and the client secret from the same page.
discord-sign-in-step-4 = This address is only for Discord. To link a launcher, create a link under People, or sign in with Discord from the launcher's Settings, Depot.
discord-set-address = Set the public address
discord-open-portal = Open the Discord developer portal
discord-open-page = Let people in and choose the bot's channels
discord-open-settings = Open its settings
storage-choose-folder = Choose a folder
backups-choose-folder = Choose a folder
imports-choose-folder = Choose the import folder

# Restart
restart-title = Restart the Depot
restart-needed = Some changes wait for a restart
restart-under-way = The Depot is restarting
restart-description = The Depot closes its connections, then starts again with the saved settings. This takes a few seconds, and launchers reconnect by themselves.
restart-unsaved = Changes you typed and did not save are not part of this restart. Save them first in:
restart-anytime-help = Also useful after mending something on the server, such as a folder that was not mounted.
restart-ended-badly = The restart did not go as planned.
restart-stops-downloads = { $count ->
    [one] 1 file is being downloaded. It stops, and the launcher goes on afterwards.
   *[other] { $count } files are being downloaded. They stop, and launchers go on afterwards.
}
restart-stops-uploads = { $count ->
    [one] 1 upload is running. It stops and has to be sent again.
   *[other] { $count } uploads are running. They stop and have to be sent again.
}
restart-stops-imports = { $count ->
    [one] 1 import is running. The restart waits until it is done.
   *[other] { $count } imports are running. The restart waits until they are done.
}
restart-became-busy = A download, an upload or an import has just started. Wait for it, or restart anyway.
restart-confirm-after = You changed who can reach the Depot. After the restart, open this page within { $minutes } minutes, at the address you will use from now on. Otherwise the Depot goes back to what worked before.
restart-waiting = Waiting for the Depot to come back.
restart-waits-imports = { $count ->
    [one] Waiting for 1 import to finish. The Depot restarts right after.
   *[other] Waiting for { $count } imports to finish. The Depot restarts right after.
}
restart-waiting-help = This page goes on by itself. You can close this window meanwhile.
restart-done = The Depot is back.
restart-all-well = All checks passed.
restart-look = Diagnostics found something to look at
restart-checking = Checking that all is well.
restart-late = The Depot has not answered this page for a while.
restart-shut-out = The Depot is back, but it no longer accepts connections from here.
restart-advice-other-address = You changed who can reach the Depot: open this page at the new address.
restart-advice-undone = If nobody opens it within { $minutes } minutes, the Depot goes back to what worked before.
restart-advice-reload = Reload this page. Your browser may ask you to accept the certificate again.
restart-advice-running = On the server, check that the Depot runs, and read its log.
restart-advice-reset = If a setting is at fault, forget its saved value on the server, then restart the Depot.
restart-advice-reset-names = This restart was to apply: { $names }. Put the one at fault in the command.
restart-advice-reset-all = Without a name at its end, the command forgets every saved setting.
restart-advice-reset-native = Run it with the same PATINA_DEPOT_DATA_DIR as the Depot, then start the Depot again.
restart-advice-log = Read the log, with Docker
action-restart = Restart the Depot
action-restart-anyway = Restart anyway
action-keep-waiting = Keep waiting
action-show = Show

# Diagnostics
nav-diagnostics = Diagnostics
diagnostics-description = Checks folders, disks, backups, the public address and every service, and says how to fix what it finds.
diagnostics-error = The checks could not run
diagnostics-first-run = Running the checks. Asking every service can take a moment.
diagnostics-running = Checking
diagnostics-checked = Checked { $date }
diagnostics-state-ok = Everything works
diagnostics-state-warning = It works, with something to look at
diagnostics-state-problem = Something needs fixing
diagnostics-problems = { $count ->
    [one] 1 problem
   *[other] { $count } problems
}
diagnostics-warnings = { $count ->
    [one] 1 warning
   *[other] { $count } warnings
}
diagnostics-passed = { $count ->
    [one] 1 check passed
   *[other] { $count } checks passed
}
diagnostics-open-settings = Open settings
diagnostics-open-named = Open where to fix: { $name }
diagnostics-details-named = Details of { $name }
diagnostics-report-copied = Report copied
diagnostics-copy-by-hand = The browser did not allow copying. Select the text and copy it. It holds no secrets, names or addresses.
check-state-ok = Works
check-state-warning = Warning
check-state-problem = Problem
action-run-again = Run again
action-copy-report = Copy report
action-details = Details
log-title = Recent warnings and errors
log-description = The last 200, since the Depot started. Secrets are left out.
log-search = Search the log
log-level = Level
log-show-all = Warnings and errors
log-show-warning = Warnings
log-show-error = Errors
log-level-name-warning = Warning
log-level-name-error = Error
log-error = The log could not be loaded
log-empty = No warnings or errors
log-no-match = No line matches
log-show-more = Show { $count } more

# Setup checklist
setup-title = Set up your Depot
setup-progress = { $done } of { $total } done
setup-error = The setup list could not be loaded.
setup-optional = Optional
setup-step-done = Done
setup-step-open = To do
setup-step-public_address = Set the public address
setup-step-public_address-help = The address other devices use. It goes into every link you send.
setup-step-games = Add your games
setup-step-games-help = Choose the folder that holds them. In Docker, mount it in compose.yaml and use the path inside the container.
setup-step-games-layout = Your folder is set. On the server, put games in it by platform and format, such as pc/native/My game or ps2/iso/My game, then press Scan library at the top of this page. Games on another disk or share go in by themselves: add their folder in Import from a disk.
setup-step-backups = Turn on backups
setup-step-backups-help = Choose a folder on another disk for copies of the database.
setup-step-people = Invite someone
setup-step-people-help = Add a person, create a key and send them its link. Start with yourself.
setup-step-services = Connect services
setup-step-services-help = Artwork, achievements, mods and prices for every linked launcher.
setup-show = Show the setup list on the dashboard
setup-show-help = It goes away by itself once everything is done.
action-hide = Hide

# No owner account yet
owner-title = Create the owner account
owner-description = This Depot has no owner yet. Only someone with access to the server can create the account, so run one of these commands there.
owner-username-rule = Use 2 to 32 letters, digits, dots, dashes or underscores.
owner-with-docker = With Docker, in the folder of compose.yaml
owner-without-docker = Without Docker
owner-without-docker-help = Run it with the same PATINA_DEPOT_DATA_DIR as the Depot.
owner-password-help = The command asks for the password. Type it, then press Enter.
owner-waiting = Waiting for the account. The sign-in form then appears here.
action-copy-command = Copy
action-copy-command-named = Copy the command: { $name }
copy-by-hand = The browser did not allow copying. Select the command and copy it.

games-all-platforms = All platforms
games-sort = Sort by
games-sort-title = Name
games-sort-added = Recently added
games-sort-size = Largest first
game-edit-label = Edit { $title }
tools-title = Tools
tools-help = Everything in the tools folder. Everyone who has a Depot key can download it.
tools-error = Could not load the tools.
tools-empty = No tools yet. Import one, or put it in the tools folder and scan the library.
imports-what-tool = A tool
imports-dialog-title-tool = Import a tool
imports-tool-help = It goes to the tools folder as it is. Everyone who has a Depot key can download it.
imports-inbox-help-finished = Uploads and finished downloads. Games the Depot recognises for certain go in by themselves: tell it what the others are.
imports-finished-badge = Finished download
imports-matches = Which game is it?
imports-not-recognised = The Depot did not recognise this name. Type the game's name and choose its platform.
action-add-magnet = Add a magnet link
magnet-title = Download a magnet link
magnet-help = The Depot sends it to qBittorrent, then imports the game when it is finished.
magnet-needs-client = Connect qBittorrent first.
magnet-open-settings = Open its settings
field-magnet = Magnet link
requests-search = Search requests
requests-no-match = No request matches
releases-filter = Words in the name
releases-source = Source
releases-all-sources = All sources
releases-only-accepted = Hide rejected
releases-no-match = No release matches these filters
releases-sort-best = Best match
releases-sort-seeders = Most seeders
releases-sort-newest = Newest
releases-sort-smallest = Smallest

# Navigation on a phone
action-open-menu = Open the menu
action-close-menu = Close the menu

# Import from a disk
nav-disks = Import from a disk
disks-description = Add a folder full of games. The Depot looks through it, moves each game it knows to its place in the library and finds its pictures and description, all by itself. It goes on with what you add later.
disks-error = Could not load the disks
disks-empty = No disk yet
disks-empty-help = Choose a folder on your shares. The import starts by itself.
disks-promises = How it works
disks-promise-automatic = Games known for certain are moved by themselves. Only the others wait for your answer.
disks-promise-checked = A game leaves the disk only once its copy in the library is checked. Undo puts it back.
disks-promise-saves = Saves, memory cards and console backups are never touched.
disks-promise-pause = Pause a disk whenever you like. What is already imported stays in the library.
action-add-disk = Add a folder
action-notify-disk = Notify me when it is done

# Import from a disk: first start
disk-start-title = Show your shares to the Depot, once
disk-start-why = The Depot runs in a container and sees only what you give it. Add the folder that holds all your shares to compose.yaml once. After that, every folder is chosen in this page.
disk-start-folder = Folder on the server that holds your shares
disk-start-folder-help = The Depot reads only the folders you then add. The rest is never opened: this page shows folder names, no file names.
disk-start-volume = Add this under volumes in compose.yaml
disk-start-volume-help = With rslave, shares that are mounted later or on demand show up too.
disk-start-apply = Apply it
disk-start-apply-help = Run this in the folder of compose.yaml, then reload this page.
disk-start-rights = To move games, the user with the ID 10001 needs write access to the folders. With read access only, games are copied.
disk-start-imports-off = Imported games need a folder to go to first.

# Choosing a folder
folders-top = Shares
folders-place = Where you are
folders-search = Search this folder
folders-loading = Opening the folder. A share that was asleep can take a moment.
folders-count = { $count ->
    [one] 1 folder.
   *[other] { $count } folders.
}
folders-count-matching = { $count ->
    [one] 1 folder matches.
   *[other] { $count } folders match.
}
folders-free = { $size } free.
folders-error = This folder cannot be opened
folders-empty = No folder in here
folders-no-match = No folder matches
folders-truncated = There are more folders than can be shown here.
folders-unreadable = Not readable
folder-use-library = Library
folder-use-tools = Tools
folder-use-import = Import folder
folder-use-finished = Finished downloads
folder-use-backup = Backups
folder-use-data = The Depot's data
folder-use-disk = Added as { $name }
action-folder-up = Go up
action-browse = Browse
action-browse-add = Browse and add
action-browse-named = Browse: { $name }
action-use-this-folder = Use this folder
folder-not-writable = The Depot cannot write here. Give the user with the ID 10001 write access, or choose another folder.
folder-is-disk = Games are imported from this folder. Choose another one, or the Depot would import its own games.
folder-change-storage_paths = No file is moved. Games in a folder you take off this list stay on the disk and show as missing until you put the folder back.
folder-change-released_dir = New games go to the new folder. The ones already in the old folder stay there and stay in the library: saving adds that folder to the storage folders.
folder-change-import_dir = What waits in the old inbox stays there and is no longer listed. Games already imported stay in the library: saving adds their folder to the storage folders if it is needed.
folder-change-tools_dir = Tools and system files already in the old folder stay there and are no longer listed. Move them to the new folder to keep them.

# Adding a disk
add-disk-title = Add a folder full of games
add-disk-help = Open the folder that holds the games, then add it. The import starts right away.
add-disk-open-first = Open a folder first.
add-disk-used = The Depot already uses this folder.
add-disk-refused = This folder cannot be added. The Depot cannot read it, or it holds, or is inside, a folder that is already used.
add-disk-starts-move = Games known for certain are moved to the library by themselves, starting now.
add-disk-starts-copy = Games known for certain are copied to the library by themselves, starting now.
add-disk-left-alone = This folder holds things that will be left alone:
add-disk-name = Name of the disk
add-disk-name-help = If another disk has the same name, give this one its own.
action-add-this-folder = Add this folder

# One disk
disk-unavailable = Not reachable
disk-paused = Paused
disk-moves = Moves games
disk-copies = Copies games
disk-read-only = Read only
disk-read-only-help = The Depot can read this folder but not write to it. It cannot take games off it, so it copies them.
disk-now-unavailable = This folder cannot be read right now. The import goes on by itself once it is back.
disk-now-scanning = { $count ->
    [one] Looking through the folder: 1 file so far
   *[other] Looking through the folder: { $count } files so far
}
disk-now-moving = Moving { $title }
disk-now-copying = Copying { $title }
disk-now-paused = Paused. Nothing is moved until you continue.
disk-now-starting = About to start
disk-now-ready = { $count ->
    [one] 1 game goes in next
   *[other] { $count } games go in next
}
disk-now-done = Up to date. Last looked through: { $date }.
disk-next-scan = Next look: { $date }.
disk-progress = { $done } of { $total }, { $size } of { $all }
disk-count-imported = { $count ->
    [one] 1 imported
   *[other] { $count } imported
}
disk-count-questions = { $count ->
    [one] 1 question
   *[other] { $count } questions
}
disk-count-failed = { $count ->
    [one] 1 failed
   *[other] { $count } failed
}
disk-count-duplicates = { $count ->
    [one] 1 extra copy
   *[other] { $count } extra copies
}
disk-count-left-alone = { $count } left alone
action-pause = Pause
action-continue = Continue
action-stop = Stop
action-look-again = Look now
action-disk-options = Options

# Options of a disk
disk-options-title = Options for { $name }
disk-mode = What happens to the games
disk-mode-move = Move them
disk-mode-move-help = A game leaves this folder once its copy in the library is checked.
disk-mode-copy = Copy them
disk-mode-copy-help = This folder stays as it is. The games take space twice.
disk-skipped = Folders to skip
disk-skipped-help = The Depot never looks in these.
action-skip-folder = Choose a folder to skip
action-stop-skipping = Stop skipping { $folder }
skip-folder-title = Skip a folder
skip-folder-help = Open the folder in { $name } that the Depot must not look in.
skip-folder-open-first = Open the folder to skip first.
action-skip-this-folder = Skip this folder
disk-forget-help = Forgetting the disk stops its import. No file is touched, and imported games stay in the library.
action-forget-disk = Forget this disk
action-forget-disk-confirm = Press again to forget it

# What was found on a disk
disk-items-search = Search by name
disk-items-error = Could not load this list
disk-items-none = Nothing here.
action-show-more = Show more
disk-kind-game = Game
disk-kind-update = Update
disk-kind-dlc = DLC
disk-kind-system = System files
disk-kind-tool = Tool
disk-goes-with = for { $title }
disk-questions-title = { $count ->
    [one] 1 item needs an answer
   *[other] { $count } items need an answer
}
disk-questions-help = Answer whenever you like: nothing else waits for it. What you name is imported right away.
disk-question-folder = { $count ->
    [one] { $folder }, 1 item
   *[other] { $folder }, { $count } items
}
disk-question-select = Select { $name }
action-it-is = It is { $title }
action-something-else = It is something else
action-say-what = Say what it is
action-leave-alone = Leave alone
disk-answer-system-help = The files go to the platform's system folder. Launchers can download them when they can play that platform. System files that are there already are never replaced.
disk-answer-title = What is it?
disk-answer-help = Say what { $name } is. It is then imported right away.
format-folder = Folder
disk-selected = { $count } selected
action-use-suggested = { $count ->
    [one] Import 1 with its suggested name
   *[other] Import { $count } with their suggested names
}
action-clear-selection = Clear the selection
disk-selected-unknown = { $count ->
    [one] 1 of them needs its own answer, or a platform.
   *[other] { $count } of them need their own answer, or a platform.
}
disk-failures-title = { $count ->
    [one] 1 could not be imported
   *[other] { $count } could not be imported
}
disk-failures-help = Their files are still on the disk, as they were.
disk-duplicates-title = { $count ->
    [one] 1 is there more than once
   *[other] { $count } are there more than once
}
disk-duplicates-help = Already in the library, or several copies on the disk. None is deleted.
disk-already-there = The library already has this game. If this is another one, say what it is.
disk-same-as = Other copies on the disk:
action-import-this-copy = Import this copy
disk-left-alone-title = { $count } left alone
disk-left-alone-help = These stay on the disk as they are.
action-ask-again = Ask me again
action-it-is-a-game = It is a game
left-alone-console_backup = Console backups, memory cards, keys and saves
left-alone-console_backup-help = They belong to a console. The Depot never moves or opens them.
left-alone-media = Films, series and music
left-alone-media-help = Not games.
left-alone-game_missing = Updates, DLC and licences without their game
left-alone-game_missing-help = They go in by themselves once their game is here.
left-alone-not_finished = Files that are not complete
left-alone-not_finished-help = Still being written, or damaged. The Depot looks at them again by itself.
left-alone-program = Emulators and other programs
left-alone-program-help = Not games.
left-alone-in_parts = Games cut in several files
left-alone-in_parts-help = Join the parts into one file, and the game goes in by itself.
left-alone-not_playable = Games no emulator can start
left-alone-not_playable-help = Encrypted, for example. A decrypted copy goes in by itself.
left-alone-by_owner = Left alone by you
left-alone-by_owner-help = You said to leave these.

# History of a disk
disk-history-title = What was imported
disk-history-help = Where each game came from and where it is now. Undo puts it back.
disk-history-empty = Nothing imported yet
disk-history-empty-help = Games show up here as they arrive.
disk-history-filter = Disk
disk-history-all = All disks
disk-move-moving = On its way
disk-move-undoing = Going back
disk-move-undone = Put back
disk-move-failed = Failed
disk-move-copied = Original kept
disk-move-from = From
disk-move-to = to
action-undo = Undo
action-undo-named = Undo the import of { $title }

# Disks elsewhere
pending-disk-questions = { $count ->
    [one] { $name }: 1 game needs a name
   *[other] { $name }: { $count } games need a name
}
pending-disk-failures = { $count ->
    [one] { $name }: 1 item could not be imported
   *[other] { $name }: { $count } items could not be imported
}
disk-notice-title = { $name } is up to date
disk-notice-imported = { $count ->
    [one] 1 more in the library.
   *[other] { $count } more in the library.
}
disk-notice-questions = { $count ->
    [one] 1 question waits.
   *[other] { $count } questions wait.
}

# Metadata
metadata-title = Pictures and descriptions
metadata-help = Found by the Depot itself for every game that arrives.
metadata-error = Could not load the state of the descriptions.
metadata-loading = Loading
metadata-running = Looking up games
metadata-described = { $count } of { $total } described
metadata-pictures = { $count } of { $total } with pictures
metadata-unrecognised = { $count } not recognised
metadata-failed = { $count ->
    [one] A service did not answer for 1 game. The Depot asks again by itself.
   *[other] A service did not answer for { $count } games. The Depot asks again by itself.
}
metadata-finished = Last look: { $date }.
action-scan-metadata = Look up what is missing
action-scan-metadata-whole = Look up every game again
games-filter-unrecognised = Not recognised
games-all-recognised = Every game is recognised
games-unrecognised-first = { $count ->
    [one] Only the first is shown.
   *[other] Only the first { $count } are shown.
}
pending-unrecognised = { $count ->
    [one] 1 game was not recognised
   *[other] { $count } games were not recognised
}
metadata-about = About the game
metadata-state-waiting = Waiting to be looked up
metadata-state-recognised = Recognised
metadata-state-chosen = Chosen by you
metadata-state-unrecognised = Not recognised
metadata-state-failed = A service did not answer
metadata-next-try = The Depot asks again on { $date }.
metadata-nothing = No description yet.
metadata-release-date = Released
metadata-genres = Genres
metadata-genres-en = Genres in English
metadata-genres-fr = Genres in French
metadata-developers = Developers
metadata-publishers = Publishers
metadata-rating = Critics
metadata-age-ratings = Age rating
metadata-description-en = Description in English
metadata-description-fr = Description in French
metadata-own-help = What you type replaces what was found. An empty field shows what was found, and no lookup changes your words.
metadata-lists-help = Separate genres and names with commas.
metadata-game-error = Could not load what is known about this game
metadata-service-steam = Steam
metadata-service-igdb = IGDB
metadata-service-steamgriddb = SteamGridDB, pictures only
action-wrong-game = Wrong game?
wrong-game-title = Which game is { $title }?
wrong-game-tabs = How to correct it
wrong-game-tab-match = Choose the game
wrong-game-tab-edit = Edit by hand
wrong-game-help = Choose the right one. Its pictures and description replace the current ones, and the files stay where they are.
wrong-game-search = Name to look for
wrong-game-no-match = No game with a name like this. Try another spelling, or edit by hand.
wrong-game-current = Current
action-search = Search
action-choose = Choose
action-choose-named = Choose { $title }
action-no-match = None of these
action-automatic-match = Let the Depot choose
disk-conflict = The Depot cannot do this right now: the disk may be away, or a game is on its way. Try again in a moment.
folders-conflict = This folder is not there now, or the Depot may not read it. Its share may be asleep: try again in a moment.
add-disk-conflict = This folder cannot be used. Another disk may have the same name, or the Depot already uses this folder or can no longer reach it.
disk-pausing = Paused. The game on its way is finished first.
alert-disk-import_failed = Some games of { $subject } could not be imported. The page Import from a disk says why.
disk-undo-conflict = This cannot be put back now: its disk is away, something else is in its place, or the game got updates or DLC since. Undo those first.
metadata-needs-igdb = Without an IGDB key, Nintendo's own games and those of older consoles are rarely recognised. The key is free.
action-add-igdb-key = Add the key

# Why a disk or one of its games waits, and what to do
disk-problem-no_space = The library's disk is full. Free some space, and the import goes on by itself.
disk-problem-library_away = The library's folder is not there, or its share is not mounted. Nothing is moved until it is back. This folder is fine.
disk-problem-torrent_client_away = qBittorrent does not answer, and it may still be writing to these files. The import goes on once it is back.
disk-problem-torrent_paths = The Depot cannot tell which files qBittorrent uses here. Games that are still downloading wait, and games being shared are copied. Check the qBittorrent folders in Settings.
disk-problem-destination_taken = The library already has something under this name. Give this game another name, or leave it alone.
disk-problem-source_changed = The files changed on the way. The Depot looks at them again by itself.
disk-problem-source_taken = Something else is now where the files were on the disk. Move it away, then try again.
disk-problem-file_missing = A file is no longer there. Look through the folder again.
disk-problem-copy_differs = The copy was not the same as the original, so nothing was moved. One of the disks may be failing.
disk-problem-not_writable = The Depot may not write in the library or on this disk. Give the user with the ID 10001 write access.
disk-problem-protected = The archive holds a console's backup or keys. The Depot never takes those.
disk-problem-archive_damaged = The archive is damaged, or cannot be unpacked safely.
disk-problem-library_changed = The files in the library are not the ones that were put there. Nothing was removed.
disk-problem-has_more = This game got updates or DLC since. Undo those first.
disk-problem-files_kept = Some files could not go back to the disk. They are safe in a hidden folder of the library, listed on this page.
disk-problem-interrupted = The Depot was stopped on the way. The files are back, and go in again by themselves.
disk-problem-disk_silent = The disk stopped answering. The Depot tries again by itself.
disk-problem-unreadable = The Depot may not read this folder. Give the user with the ID 10001 read access.
disk-problem-folder_taken = The Depot now uses this folder for something else. Forget this disk, or change that folder in Settings.
disk-problem-other = A disk did not answer as it should. The log in Diagnostics says more.
disk-now-asked = { $count ->
    [one] 1 item you chose goes in next
   *[other] { $count } items you chose go in next
}
disk-options-away = This folder cannot be reached right now. Your choices are saved, and count once it is back.
disk-history-search = Search by game or folder
disk-question-shown = { $count } of { $total } shown. Selecting the folder selects all { $total }.
disk-question-loading = Loading the rest: { $count } of { $total }
action-import-as = Import as { $kind }
disk-bulk-progress = Saving the answers
disk-bulk-answered = { $count ->
    [one] 1 answer saved.
   *[other] { $count } answers saved.
}
disk-bulk-refused = { $count ->
    [one] 1 could not be answered: it is on its way, or no longer there.
   *[other] { $count } could not be answered: they are on their way, or no longer there.
}
disk-bulk-more = and { $count } more
disk-leftovers = { $count ->
    [one] 1 hidden folder of an interrupted move is in the library
   *[other] { $count } hidden folders of interrupted moves are in the library
}
disk-leftovers-help = The Depot does not know what they belong to, and never removes them. They may hold the only copy of a file: look inside before you delete anything.
metadata-starting = Starting
metadata-progress = { $done } of { $total } looked up
metadata-paused = A service is not answering. Next try: { $date }.
metadata-key-refused = { $service } refuses your key, so games only it knows are not recognised.
action-correct-key = Correct the key
metadata-service-name-steam = Steam
metadata-service-name-igdb = IGDB
metadata-service-name-steamgriddb = SteamGridDB

## A game's page
game-open-label = { $title }, show its information
game-format = Format
game-size = Size
game-files = Files
game-added = Added
game-location = Folder
game-details = Details
game-hidden = Hidden
game-needs-update = Update missing
game-online-fix = Online fix
game-contents-count = { $updates ->
    [0] No update
    [one] 1 update
   *[other] { $updates } updates
}, { $dlc } DLC
game-hide-title = Hide this game
game-hidden-title = This game is hidden. Nobody can see or download it.
game-hide-help = Its files stay on the disk. Copies people already installed keep working.
action-hide-game = Hide
action-show-game = Show again
action-show-information = Back to the information
games-filter-outdated = Something missing
games-filter-hidden = Hidden
contents-error = Cannot read what this game holds.
contents-empty = This game has no files.
contents-title = On your disk
contents-newer = Compared with what was released
contents-whole = You have the newest update and every known DLC.
contents-missing-update = The newest update is missing: { $version }.
contents-missing-update-dated = The newest update is missing: { $version }, released { $date }.
contents-outdated = { $count ->
    [one] 1 file here has a newer version.
   *[other] { $count } files here have a newer version.
}
contents-missing-dlc = { $count ->
    [one] 1 DLC is missing.
   *[other] { $count } DLC are missing.
} Some may be sold in another region only.
contents-unnamed-dlc = { $count ->
    [one] 1 more DLC is listed without a name. It is often for another region.
   *[other] { $count } more DLC are listed without a name. They are often for another region.
}
contents-checked = List of releases from titledb, checked { $date }.
contents-no-list = There is no list of releases for this console, so newer updates and DLC cannot be told.
contents-not-listed = This game is not in the list of releases, or its files do not say which game they are.
contents-list-pending = The list of Switch releases is not here yet. The Depot fetches it by itself.
contents-online = Online play
contents-online-fix = An online fix is included. People play together when they have the same one.
contents-online-lan = No online fix, but it can play over a local network.
contents-online-none = No online fix was found in its files.
contents-part-base = { $count ->
    [one] Game
   *[other] Game, { $count } files
}
contents-part-update = { $count ->
    [one] Update
   *[other] { $count } updates
}
contents-part-dlc = { $count } DLC
contents-part-licence = { $count ->
    [one] Licence
   *[other] { $count } licences
}
contents-part-other = Other files
contents-whole-folder = The whole folder
contents-version = Version { $version }
contents-version-step = Version { $version }, update { $number }
contents-files = { $count } files
contents-checking = Being checked
contents-superseded = Replaced by a newer one
contents-item-outdated = Newer one exists
