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
error-internal = The Depot could not finish this. Check its log, then try again.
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
game-edit-title = Edit game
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
settings-general = General
field-depot-name = Depot name
field-depot-name-help = Shown in launchers linked to this Depot.
settings-access = Access
field-access-mode = Who can reach the Depot
access-mode-lan = Home network
access-mode-tailscale = Tailscale
access-mode-public = Internet
access-mode-lan-help = Only devices on your network. Launchers find the Depot by themselves.
access-mode-tailscale-help = Devices on your tailnet, wherever they are.
access-mode-public-help = Anyone who has a key, from anywhere. Put the Depot behind a domain with a trusted certificate.
access-mode-restart = Restart the Depot to apply this. It still runs as: { $mode }.
settings-saved = Saved

## Alerts and backups
app-title = Patina Depot
panel-alerts = Needs attention
action-notify = Notify me on this computer
alert-disk_low = The disk holding { $subject } is almost full.
alert-storage_unavailable = { $subject } cannot be read. Check that the disk is connected and mounted.
alert-scan_failed = The last library scan could not read some files. The storage panel lists them.
alert-backup_failed = The last backup failed. The Depot log says why.
alert-import_failed = { $subject } could not be imported. The imports page says why.
alert-search_unavailable = The search source { $subject } is not answering. Check that it runs and that its key is right.
alert-downloader_unavailable = qBittorrent is not answering or refused the login. Check that it runs and the Depot's qBittorrent settings.
panel-backups = Backups
backups-schedule = Every { $hours } hours, keeping the last { $keep }.
backups-last = Last backup: { $date }.
backups-none-yet = No backup yet.
backups-off = Off. Set PATINA_DEPOT_BACKUP_DIR to a folder, such as a NAS share, to back up the database and certificate.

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
imports-off-body = Set PATINA_DEPOT_IMPORT_DIR to a folder the Depot can write to, then restart the Depot.
imports-upload = Upload
imports-upload-help = Files up to { $size }. Zip and 7z archives are unpacked when you import them.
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
imports-failed = The import failed. The Depot log says why.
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
acquisition-title = Search and download
acquisition-description = Approved game requests are searched on these sources and downloaded with qBittorrent. Set them in the Depot's environment; see .env.example.
acquisition-off = Not set up. Add Prowlarr or Torznab feeds, qBittorrent and an import folder to the Depot's environment to search and download approved requests.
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
discord-configured = Discord sign-in is on. In the Discord developer portal, this must be the application's OAuth2 redirect:
discord-not-configured = Discord sign-in is off. Set PATINA_DEPOT_DISCORD_CLIENT_ID, PATINA_DEPOT_DISCORD_CLIENT_SECRET and PATINA_DEPOT_PUBLIC_URL, then restart the Depot.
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
discord-bot-not-configured = The bot is off. Set PATINA_DEPOT_DISCORD_BOT_TOKEN, or PATINA_DEPOT_DISCORD_BOT_TOKEN_FILE for a Docker secret, then restart the Depot.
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
