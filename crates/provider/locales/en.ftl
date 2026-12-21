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
