# Sublarr for lemonfiber

**Finds and downloads subtitles, in Bazarr's stead.** This plugin adds
[Sublarr](https://github.com/Abrechen2/sublarr) as the stack's subtitle finder. The
bundle neither ships nor offers it: you install it from this repository.

## How lemonfiber carries it

This repository holds Sublarr's manifest and the adapter that speaks lemonfiber's
`subtitles.fetch` contract in front of it: a Rust crate built on the core's adapter
kit, into the image `ghcr.io/lemonfiber-plugins/sublarr`, published from every commit
on `main` and from each tag the release train cuts.

Sublarr runs from an image this repository builds under `images/sublarr/`,
`ghcr.io/lemonfiber-plugins/sublarr/sublarr`: Sublarr's image at the release and digest its
`Dockerfile` pins, with `patch.py` changing three of Sublarr's files, and started as a user
of its own rather than by Sublarr's entrypoint, which starts as root. Asked whether an update
is out, Sublarr answers that none is known and asks `api.github.com` nothing; it fetches its
plugin registry from `raw.githubusercontent.com` only when its marketplace is refreshed, and
answers from what that refresh fetched otherwise. The build fails where a line the patch
replaces is gone. A pull request changing `images/` builds it on both platforms; each commit
on `main` changing it publishes it under `main-<commit>` and `<release>-<commit>`. Those
changes are under the GNU General Public License, version 3, as Sublarr is
(`images/sublarr/NOTICE.md`).

Sublarr starts with the key lemonfiber minted for its API in its environment, and with
the library mounted where the curators file it. Watching a curator points Sublarr at
it, switches off the settings that hold Sublarr to anime alone, and, where Sublarr
scans never, has it scan for what lacks subtitles every six hours, then scans once.

The household's languages are written into one language profile, `lemonfiber
household`, made the default for every title, its first language its source language.
Sublarr holds no profile without a language, so while the household names none the
adapter switches off Sublarr's own searching, answers that it seeks no language, and
keeps in its configuration folder, readable by its owner alone, what each switch held
before: the wanted search's interval, whose `0` also stops the search it makes on
starting, and a webhook's searching and translating, the second of which searches the
providers too. Named languages again, it puts back each switch still off as it was
before, and leaves one turned on by hand meanwhile as it is.
Translation stays off: the adapter never switches it on, so a language no provider has
a subtitle in stays missing. Sublarr searches in the background, so a fetch waits for
it a while and answers a language still being searched for as unfound, saying so; a
flagged subtitle is kept from Sublarr, moved to its trash, and fetched again once
Sublarr lists its language as missing.

What the adapter removes, for a flag or for a title the curator no longer holds, is only
what Sublarr's history says it fetched from a provider for that video, under the name Sublarr
gives it, and only while the file is as Sublarr left it: last written no later than the
history says it was fetched, and at most half a minute before. A subtitle a person put beside
the media or uploaded through Sublarr, one changed since, by a person or by Sublarr itself,
and any file the history does not mention stay where they are, and none of them is answered
as placed. What it removes goes to Sublarr's trash, which Sublarr empties after 30 days
unless told otherwise.

## What is here

| Path | What it is |
| --- | --- |
| `plugin.toml` | The plugin's manifest |
| `Cargo.toml`, `src/` | The adapter, built on `lemonfiber-adapter-kit` |
| `Dockerfile` | The adapter's image |
| `images/sublarr/` | Sublarr's own image: Sublarr's, patched |
| `recordings/` | What the pinned Sublarr answered each proof |
| `conformance/subtitles.fetch@1/` | The adapter's answer to each conformance case, in front of the pinned Sublarr |
| `targets.toml` | The lemonfiber its checks run against, and the core the adapter is built on |
| `proofs.json` | What those checks said, committed |
| `status.toml` | The requirements this repository holds |

## Checks

The plugin verdict is one job of spec's
[`first-party-plugin`](https://github.com/lemonfiber/spec/blob/main/.github/workflows/first-party-plugin.yml)
workflow: the manifest as the lemonfiber `targets.toml` names reads it, every proof
against its recording, and every pinned digest. `rust.yml` holds the adapter to its
format, lints, tests, every line covered and its dependency policy. This repository
holds no Python of its own but `images/sublarr/patch.py`, which the image's build runs. `just ci` runs the gates that need nothing but this tree.

## Licence

The adapter and the data in this repository are under the licence in `LICENSE`.
Sublarr itself is under the GNU General Public License v3.0. This repository holds none of
Sublarr's source: `images/sublarr/` holds the changes its own image makes to Sublarr's,
under the same licence (`images/sublarr/LICENSE`).
