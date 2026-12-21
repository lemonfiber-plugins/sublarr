# AGENTS.md — lemonfiber-plugins/sublarr

> **Start at the roadmap and board on [lemonfiber.app](https://lemonfiber.app),
> rendered from the report of where every unreleased version stands. Then the
> rules** every repository shares:
> [working in the repositories](https://github.com/lemonfiber/spec/blob/main/50-governance/working-in-the-repositories.md)
> and [the rules for agents](https://github.com/lemonfiber/spec/blob/main/50-governance/ai-contributors.md).
> This file holds only what is true of this repository.

## What this repo is

Sublarr as a first-party lemonfiber plugin, the substitute that proves
`subtitles.fetch` in Bazarr's stead: `plugin.toml` and the adapter that speaks the
`subtitles.fetch@1.2` contract in front of it. The adapter is the Rust crate at the
root, built on `lemonfiber-adapter-kit` from the core at the commit `Cargo.toml` pins,
into the image the `Dockerfile` builds. `release.yml` publishes that image from every
commit on `main` and from the train's tag.

## The rules you cannot break

- **The plugin id is the service's id** (`ARCH-R266`).
- **Translation stays off.** The adapter never switches Sublarr's translation on and
  never answers anything that offers it: translating sends subtitle text to a model.
  A language Sublarr finds no subtitle in stays missing.
- **Watching a curator makes Sublarr subtitle all of it:** the adapter switches off
  Sublarr's anime-only settings and, where Sublarr scans never, has it scan every
  six hours, the interval Sublarr's own task list falls back to.
- **The household's languages are one profile**, named `lemonfiber household`, made
  the default for every title; its first language is its source language.
- **No language means no searching of Sublarr's own.** Held to none, the adapter
  switches off `wanted_search_interval_hours`, `webhook_auto_search` and
  `webhook_auto_translate`, keeping what each held before in `sublarr-searching.json`
  in its configuration folder, and answers no language held; held to some again, it
  puts each back as it was. Those three are every path by which Sublarr 1.24.0
  searches its providers unasked and on by default.
- **Every service declares `reaches` and `asks_for`** (`ARCH-R270`).
- **No Python here.** The reader is spec's `first-party-plugin` workflow's.
- **No `unwrap`, `expect`, `panic` or indexing** outside tests. The lints in
  `Cargo.toml` are the core's.
- **The core's crates move with the train.** The `rev` in `Cargo.toml` is the core
  commit `targets.toml` names, the same for every `lemonfiber-*` crate.
- **Moving Sublarr's digest** means recording every response again against the new
  image, moving its `tag` and `built_on` with it.
