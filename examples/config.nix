#:schema gmaps_optimal_placement.module.nix
{
  age = {
    communes = "1y";
    inventory = "1w";
    ordering = "1y";
  };
  maps_key = { env = "GOOGLE_MAPS_KEY"; };
  places_key = { env = "GOOGLE_MAPS_KEY_EVINVEST"; }; # buys a study run in the GUI
  queries_cache = "/home/v/.local/share/gmaps_optimal_placement/queries.db";
}
