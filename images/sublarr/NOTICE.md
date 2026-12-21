# What this image changes in Sublarr's image

This image is `ghcr.io/abrechen2/sublarr` at the release and digest its `Dockerfile` names,
as Sublarr ships it, with three of Sublarr's files changed by `patch.py` beside this file,
and started as a user of its own:

- `routes/system/health.py`: asked whether an update is out, Sublarr answers that none is
  known, as it does when GitHub cannot be reached, and asks `api.github.com` nothing;
- `services/marketplace.py`: reading its plugin registry, Sublarr reads the one its last
  refresh fetched, and none before the first, rather than fetching it from
  `raw.githubusercontent.com` itself;
- `routes/marketplace/browse.py`: a refresh of the marketplace fetches that registry, and
  searches GitHub for plugins as it did before;
- Sublarr's `gunicorn` is started as the container's command, as the user the container runs
  as, `1000:1000` unless it is given another. Sublarr's entrypoint, which starts as root,
  hands `/config` to its own user and drops to it, is not run.

The build fails where any line `patch.py` replaces is not there exactly once, or where a
changed file no longer compiles. Nothing else of Sublarr's is changed.

Sublarr is under the GNU General Public License, version 3, and so are these changes and
`patch.py`: see `LICENSE` beside this file. Each change's date is the commit that made it in
<https://github.com/lemonfiber-plugins/sublarr>, which holds their source and the
`Dockerfile`; Sublarr's is at <https://github.com/Abrechen2/sublarr>.
