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
