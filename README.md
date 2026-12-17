# Skills

An opinionated set of agent skills, and `skillctl`, the tool that installs them
and keeps them current.

A skill is a folder with a `SKILL.md` that tells a coding agent how to do one
kind of task. This repository holds two kinds:

- **Authored skills** are written here. Each is a folder at the repository root.
- **Managed skills** come from other repositories. [`deps.yaml`](deps.yaml)
  lists them, and `skillctl sync` downloads them into `_managed/`.

Everything follows the [Agent Skills](https://agentskills.io) format, so it
works with Claude Code, Codex, and any other runtime that reads `SKILL.md`
folders.

## Quick start

You need Git and [Rust](https://rustup.rs).

```sh
git clone https://github.com/kellen-miller/skills.git
cd skills
cargo install --path . --locked
skillctl sync
```

`skillctl sync` downloads the managed skills, then copies every skill into
`~/.claude/skills` for Claude Code.

Codex and other runtimes read `~/.agents/skills`. Link the checkout there:

```sh
mkdir -p ~/.agents
ln -s "$PWD" ~/.agents/skills
```

Check first that `~/.agents/skills` does not already exist. On Windows, create
`%USERPROFILE%\.agents\skills` as a junction or symlink to the checkout.

To update later, run `git pull` and `skillctl sync` again. Reinstall with
`cargo install` when `skillctl` itself has changed.

## What's included

Authored skills:

| Skill | What it does |
| --- | --- |
| [`grill-plan-build`](grill-plan-build/SKILL.md) | Takes a complex change from design interview to plan, task graph, execution, review, and PR. |
| [`dispatch-tickets`](dispatch-tickets/SKILL.md) | Runs an approved task graph with CLI agent workers in isolated Git worktrees. |
| [`adversarial-review`](adversarial-review/SKILL.md) | Gets one independent, read-only critique of a plan or diff, from a different provider when possible. |
| [`explain-implementation`](explain-implementation/SKILL.md) | Explains a finished change in its PR with a diagram, evidence, and merge risk. |
| [`frontend-design`](frontend-design/SKILL.md) | Reviews and guides UI work: layout, states, accessibility, design-system fit. |
| [`write-like-me`](write-like-me/SKILL.md) | Drafts chat replies and other short messages in your own voice, from your real messages kept outside the repo. |

Managed skills, as selected in `deps.yaml`:

- Engineering workflow: [obra/superpowers](https://github.com/obra/superpowers),
  [mattpocock/skills](https://github.com/mattpocock/skills), and
  [grp06/useful-codex-skills](https://github.com/grp06/useful-codex-skills).
- Single tools: Deburr, Terraform, OpenFGA, unsafe-rust, and unslop-ai-text.
- Platforms, each installed as one router skill: Anneal, AWS, Azure,
  Cloudflare, Datadog, Google Workspace, and Grafana.

## Commands

```sh
skillctl sync --dry-run    # show what a sync would add, update, or remove
skillctl sync              # update _managed/, then install into Claude Code
skillctl install-claude    # only copy skills into ~/.claude/skills
skillctl package-plugin    # bundle the authored skills as a plugin in dist/
```

`skillctl` looks for `deps.yaml` in the current directory and its parents, then
in `~/.agents/skills`. Pass `--root PATH` to use a different checkout.

`_managed/` is generated. Don't edit it: the next sync overwrites your changes.
Edit `deps.yaml` or the upstream repository instead.

## Choosing managed skills

Each entry in `deps.yaml` names a GitHub repository and the skills to take
from it.

Use `explicit` to pick specific skills:

```yaml
- id: example-tools
  url: https://github.com/example/agent-skills.git
  ref: v1.2.3        # optional: pin a tag, branch, or commit
  sparse: [skills]   # optional: check out only these paths
  selection:
    mode: explicit
    include:
      - source: skills/reviewing
        destination: reviewing
```

Use `discovery` to take every skill folder directly under one directory:

```yaml
- id: example-collection
  url: https://github.com/example/agent-skills.git
  selection:
    mode: discovery
    root: skills
    exclude: [experimental-skill]
```

Prefer `discovery` when you want everything under a directory: an explicit
list fails the sync as soon as upstream renames or deletes one listed skill.

Use `roots` when the skills sit under several directories. Each root may set a
`prefix`, prepended to the folder name to form the destination, and its own
`exclude`:

```yaml
- id: example-monorepo
  url: https://github.com/example/monorepo.git
  selection:
    mode: discovery
    roots:
      - path: apps/web/.claude/skills
        prefix: web-
        exclude: [experimental-skill]
      - path: apps/api/.claude/skills
        prefix: api-
```

`root` with a sibling `prefix` and `exclude` is shorthand for a single entry in
`roots`. Two roots that produce the same destination fail the sync.

A managed skill is installed under its `destination` and renamed to match, so
upstream skills with the same name can coexist.

### Routers

An agent loads the name and description of every installed skill into each
session, so a collection of dozens crowds out the rest. Add a `router` to
install the whole collection as a single skill:

```yaml
- id: example-collection
  url: https://github.com/example/agent-skills.git
  router:
    name: example-skills
    description: >-
      Use for Example work: deploys, debugging, and billing questions.
  selection:
    mode: discovery
    root: skills
```

The agent sees only `example-skills`. When it loads that skill, it gets an
index of the collection and reads the one guide it needs. Write the description
to cover everything the collection handles, because that is all the agent sees
up front. Routed skills cannot be invoked directly by name.

Add `after` to a router to hold it back until the collection outgrows that
count: with `after: 10`, ten skills install directly and the eleventh puts all
of them behind the router.

#### Automatic routers

Discovery can grow without anyone touching the manifest, so a discovery entry
with no `router` gets one automatically once it finds more than five skills.
The router is named after the entry's `id`. Change the threshold for every
entry under `defaults`, or for one entry with `router_after`; `false` turns it
off:

```yaml
version: 1
defaults:
  router_after: 8        # default 5
dependencies:
  - id: example-collection
    url: https://github.com/example/agent-skills.git
    router_after: false  # never route this one
    selection:
      mode: discovery
      root: skills
```

`defaults` in `deps.local.yaml` overrides `deps.yaml`. Explicit entries are
never routed automatically, because their size only changes when you edit
them.

Crossing the threshold changes how the skills are reached: they stop being
top-level skills and can no longer be invoked by name.

An automatic router has no written description, so the sync builds one from the
skill names and prints a `NOTE`. For a better one, give the sync a command that
runs a small model:

```sh
skillctl sync --describe-command 'your-model-cli'
```

The command receives a prompt on standard input, listing each skill's name and
description, and prints one sentence. The answer is stored in the git-ignored
`router-descriptions.local.yaml` and reused until that entry's skills change,
so the model runs only when a collection changes. If the command fails, the
sync keeps the previous description and prints a `WARN`. A `router` block you
write yourself is never replaced.

To run a command on every sync without the flag, name it in `deps.local.yaml`.
This is the place for a model your organisation has approved, since the
summaries of private entries go to whatever the command calls:

```yaml
version: 1
defaults:
  describe_command: codex exec --model gpt-6-luna --ephemeral --skip-git-repo-check --sandbox read-only -c model_reasoning_effort=low -
```

`deps.yaml` cannot set it, so a reviewed manifest never runs a command on
your machine. `--describe-command` overrides it.

This repository ships `scripts/describe-router`, which asks a small model on
[OpenRouter](https://openrouter.ai) and only uses providers that do not keep
prompts. It needs `curl`, `jq` and an API key:

```sh
export OPENROUTER_API_KEY=...
skillctl sync --describe-command "$PWD/scripts/describe-router"
```

Set `DESCRIBE_MODEL` to use a different model. The `Router descriptions`
workflow runs the same script weekly and whenever `deps.yaml` changes on
`main`. When a description changes, it pushes a `chore/router-descriptions`
branch and links a pull request to open from the run summary; `main` only
takes reviewed pull requests, so nothing lands without you.

Where there is no `deps.local.yaml`, such as CI, add `--publish-descriptions`
to store the answers in the committed `router-descriptions.yaml` instead. The
flag is refused in a checkout that has a local overlay, so private entries
never reach Git. A machine uses a published description until its own skills
for that router differ.

### Keeping a dependency out of Claude Code

Set `claude: false` on an entry to sync its skills without copying them into
`~/.claude/skills`. This suits skills that a project already ships in its own
`.claude/skills`. It works with any selection: the sync records which folders
each dependency installed, and `install-claude` skips those.

## Local-only changes

`deps.local.yaml` changes the skill set on one machine without touching
`deps.yaml`. It is git-ignored, so back it up yourself.

```yaml
version: 1
add:      # a new dependency; private HTTPS and SSH repositories are allowed
  - id: team-skills
    url: ssh://git@example.test/team/skills.git
    selection:
      mode: discovery
      root: skills
  - id: rex       # a local directory instead of a repository
    path: ~/.config/rex/skills
    selection:
      mode: explicit
      include:
        - source: rex
          destination: rex
extend:   # more skills from an explicit dependency in deps.yaml
  - id: terraform-skill
    include:
      - source: skills/another-skill
        destination: another-skill
remove:   # dependencies from deps.yaml to skip
  - googleworkspace-cli
```

A `path` entry reads a local directory in place, for skills a tool generates
on the machine with no Git repository behind them. The path must be absolute or
start with `~/`. It cannot set `ref` or `sparse`, and `deps.yaml` cannot use it.
Edits to the selected folders are picked up on the next sync.

## Claude Code

Claude Code reads `~/.claude/skills` and only looks one folder deep, so it
cannot see `_managed/`. `skillctl` copies each authored and managed skill there
as its own folder.

- Run `skillctl install-claude` after editing an authored skill.
- Pass `--claude-target PATH` to install somewhere else, or `sync --no-claude`
  to skip the copy.
- `skillctl` records what it installed in `.skillctl-owned` and only replaces
  or removes those folders. If a folder it did not install has the same name
  as a skill, it stops without changing anything.

## Writing a skill

Add a folder at the repository root:

```text
my-skill/
  SKILL.md
  references/   # optional: documents the skill links to
  scripts/      # optional: tools the skill runs
```

`SKILL.md` starts with YAML frontmatter:

```yaml
---
name: my-skill
description: Use when <the situations that should load this skill>.
---
```

Use a lowercase, hyphenated name that matches the folder. The description
decides when an agent loads the skill, so describe when to use it rather than
what it contains.

## Sharing skills without `skillctl`

Copy any authored skill folder into another skills directory, or bundle them
all as a plugin:

```sh
skillctl package-plugin
```

The plugin is written to `dist/<name>/`, where `<name>` comes from
[`plugin.json`](plugin.json). It contains only Git-tracked files from the
authored skills, so stage new files first. An existing output folder is never
overwritten; move or delete it before packaging again.

`dispatch-tickets` includes its own Rust source. Its launcher, `scripts/run`
(`scripts/run.ps1` on Windows), builds it on first use, so it needs Rust
wherever it runs. No prebuilt binaries are downloaded.

## How sync works

- Both manifests are validated before anything is fetched. Unsafe paths,
  duplicate IDs or destinations, and clashes with authored skills are errors.
- The new `_managed/` tree is built in a staging directory and swapped in only
  when it is complete. If anything fails, the existing tree stays in place.
- Every run checks upstream, and a failed fetch never falls back to old
  content. Set `ref` to hold a dependency at one version.
- Clones are cached in `~/.cache/skillctl` (`$XDG_CACHE_HOME/skillctl` when
  set, `%LOCALAPPDATA%\skillctl` on Windows). Deleting the cache is safe.
- `.skillctl.lock` records the commit each dependency resolved to and stops two
  syncs from running at once. It is git-ignored and safe to delete between
  runs.

## Troubleshooting

| Symptom | What to do |
| --- | --- |
| `another sync is in progress` | Look for a running `skillctl` process. The `.skillctl.lock` file stays on disk between runs and is not the problem. |
| An edit under `_managed/` disappeared | That folder is regenerated. Make the change in an authored skill, a manifest, or the upstream repository. |
| Sync failed | Fix the first error reported and run `skillctl sync --dry-run`. The previous `_managed/` tree is still installed. |
| `exists and is not managed by skillctl` | A folder in `~/.claude/skills` has the same name as a skill being installed. Move or rename it. |

## Development

Install [mise](https://mise.jdx.dev) and run `mise install`; it reads the Rust version from
`rust-toolchain.toml` (the root and `dispatch-tickets/` each have one).

`skillctl` lives in `src/`, with its output templates in `templates/` and
tests in `tests/`. `dispatch-tickets` is a separate crate. Run both sets of
checks before opening a pull request:

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo test --locked --workspace --all-targets --all-features

cargo fmt --manifest-path dispatch-tickets/Cargo.toml -- --check
cargo clippy --manifest-path dispatch-tickets/Cargo.toml --locked --all-targets -- -D warnings
cargo test --manifest-path dispatch-tickets/Cargo.toml --locked --all-targets
```

CI also runs a duplication check. To run it locally:

```sh
cargo install jscpd --version 5.4.3 --locked
cpd --config .jscpd.json --no-tips --no-colors
```

## License

[MIT](LICENSE)
