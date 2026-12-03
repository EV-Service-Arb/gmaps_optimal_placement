The binary `gmaps_optimal_placement`: the GUI, refit and cross-validate the ranking model,
reconnoitre a country. Its [`Held`](gmaps_optimal_placement::Held) is the queries cache (settings'
`queries_cache`, a sqlite file): every Places answer bought, as of when it was fetched. A study run in
the GUI is bought of Google Places (settings' `places_key`) into it; nothing else buys.

```sh
gmaps_optimal_placement view     [-c <category>] --port <p> --site <dir> [-o] # the GUI; --spend-real-quota-i-am-human: a run asks nothing first, the panel pulls and refreshes
gmaps_optimal_placement fit      [-c <category>]                         # refit rank::COEF
gmaps_optimal_placement strength [-c <category>]                         # cross-validate the entrants
gmaps_optimal_placement misc <country> <tally>                           # which towns are worth a study
gmaps_optimal_placement schema base
```

The studies are two axes' product — each area the work dir's definitions are over, under each setting
of each category they carry in its country — and every one of those definitions, each once. `view`
offers the same axes, the categories extended by none, and calls an area by its slug: two different
areas of one slug are refused.

It is the app the library is named for: its settings, their environment and the work dir are named
`gmaps_optimal_placement` (`build.rs`).
