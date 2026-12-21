# SPDX-License-Identifier: GPL-3.0-only
"""Sublarr asking GitHub for its newest release never, and for its plugin registry only on refresh."""

import pathlib
import py_compile
import sys

ROOT = pathlib.Path("/app")
HEALTH = "routes/system/health.py"
MARKETPLACE = "services/marketplace.py"
BROWSE = "routes/marketplace/browse.py"

CHANGES = (
    (
        HEALTH,
        """    fallback = {"available": False, "latest": None, "current": __version__, "url": None}
    try:
        import requests as _req

        resp = _req.get(
            f"https://api.github.com/repos/{_GITHUB_REPO}/releases/latest",
            timeout=5,
            headers={"Accept": "application/vnd.github+json", "X-GitHub-Api-Version": "2022-11-28"},
        )
        if resp.status_code == 200:
            data = resp.json()
            tag = data.get("tag_name", "")
            url = data.get("html_url", "")
            # Skip pre-releases (the /releases/latest endpoint already excludes them,
            # but guard explicitly in case that changes)
            if tag and not data.get("prerelease", False):
                result: dict = {
                    "available": _is_newer_version(tag, __version__),
                    "latest": tag,
                    "current": __version__,
                    "url": url,
                }
            else:
                result = fallback
        else:
            result = fallback
    except Exception:
        result = fallback
""",
        """    result = {"available": False, "latest": None, "current": __version__, "url": None}
""",
    ),
    (
        MARKETPLACE,
        '''    def fetch_registry(self) -> dict:
        """Fetch plugin registry from GitHub.

        Returns:
            Dict with plugin registry data

        Raises:
            RuntimeError: If registry fetch fails
        """
        if self.registry_cache:
            return self.registry_cache

        ok, reason = validate_service_url(self.registry_url)''',
        '''    def fetch_registry(self) -> dict:
        """The plugin registry the last refresh fetched, empty before the first."""
        return self.registry_cache or {}

    def refresh_registry(self) -> dict:
        """Fetch the plugin registry from GitHub.

        Returns:
            Dict with plugin registry data

        Raises:
            RuntimeError: If registry fetch fails
        """
        self.registry_cache = None
        ok, reason = validate_service_url(self.registry_url)''',
    ),
    (
        BROWSE,
        """        registry = GitHubRegistry(github_token=github_token)
        plugins = registry.search(force_refresh=True)
""",
        """        try:
            get_marketplace().refresh_registry()
        except RuntimeError as e:
            logger.warning("Marketplace registry unavailable: %s", e)
        registry = GitHubRegistry(github_token=github_token)
        plugins = registry.search(force_refresh=True)
""",
    ),
)


def main(root: pathlib.Path = ROOT) -> int:
    texts = {name: (root / name).read_text(encoding="utf-8") for name, _, _ in CHANGES}
    for name, old, new in CHANGES:
        found = texts[name].count(old)
        if found != 1:
            print(f"{name}: the lines this patch replaces are there {found} times, not once", file=sys.stderr)
            return 1
        texts[name] = texts[name].replace(old, new)
    for name, text in texts.items():
        (root / name).write_text(text, encoding="utf-8")
        py_compile.compile(str(root / name), doraise=True)
    return 0


if __name__ == "__main__":
    sys.exit(main())
