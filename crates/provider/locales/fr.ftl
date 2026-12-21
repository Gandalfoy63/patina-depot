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
