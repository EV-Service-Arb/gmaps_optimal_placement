```sh
# Every Places answer bought is kept in one sqlite file.
#   queries_cache = "<path>";
# A study run in the GUI is bought of Google Places.
#   places_key = "...";
# The GUI draws on Google Maps.
#   maps_key = "...";

# Refit the ranking model over every ordering the work dir holds.
gmaps_optimal_placement fit

# Show the schema of a country's base.
gmaps_optimal_placement schema base

# Find the towns in a country that are worth a study. Count what a cadastre draws, per commune, and
# divide by a column of the grid. Towns below the floor are not counted, and not downloaded.
gmaps_optimal_placement misc france pool --per ind --floor 2000
```

From a checkout, the GUI on 127.0.0.1:52850: pick a category and a location side by side, `t` for
another as a tab, `f` to find an open one; Run buys the pair, or updates it. Right-click the map for a pin and its report.

```sh
nix run .#dev                # every location under every category the work dir carries
nix run .#dev -- -c gcid:plumber
nix run .#dev -- --spend-real-quota-i-am-human # Run asks nothing first; the panel pulls what is lacking, refreshes what is old
nix run .#dev -- --open      # in the browser: closing it there ends the server, ^C closes it there
nix run .#help
```
