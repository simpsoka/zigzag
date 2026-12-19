# Commits, versions and release notes

ZigZag's changelog is built from the commit history. So every commit on
`main` is also a line someone may read in the release notes, and its type
decides the next version number.

## Conventional commits

Every commit message follows [Conventional Commits 1.0.0](https://www.conventionalcommits.org/en/v1.0.0/):

```text
type(scope): what changed, for the person using ZigZag

Why, if it isn't obvious. Wrap at 72 characters.

BREAKING CHANGE: what stops working, and what to do instead.
```

| Type | For | In the changelog |
|---|---|---|
| `feat` | something new a person can do | New |
| `fix` | something that didn't work and now does | Fixed |
| `perf` | the same result, faster or lighter | Faster |
| `docs` | documentation only | no |
| `refactor` | code changed, behaviour the same | no |
| `test` | tests only | no |
| `build` | Cargo, dependencies, packaging | no |
| `ci` | GitHub workflows | no |
| `chore` | anything else that changes nothing for people | no |
| `revert` | undoing an earlier commit | no |

- **Scope** is the part of ZigZag it touches, in one word: `satin`,
  `fill`, `lettering`, `pes`, `dst`, `skitch`, `wlan`, `studio`, `mcp`,
  `cli`, `i18n`, `wasm`. Leave it out when no one word fits.
- **The description** is the changelog line. Write it for the person who
  sews, in plain words, starting lower case, no full stop:
  `fix(satin): flat stem ends are sewn corner to corner`, not
  `fix(satin): handle degenerate fan in end cap`.
- **Breaking changes** get a `!` after the type or scope and a
  `BREAKING CHANGE:` footer: `feat(mcp)!: set_object takes angle in
  degrees`. A change is breaking when something people rely on stops
  working as before: a saved design opens differently, a command-line
  option or MCP tool argument is renamed or removed, a machine file comes
  out different for the same design and settings.
- One commit, one change. A commit that does two things gets split.

## Only what you made

The commits in a pull request are what ends up in the history and the
changelog, so they must describe the finished change, not how it came
about.

- Working on a design with a person usually goes back and forth: a
  feature added, changed, taken out again. Before the pull request is
  merged, rewrite the branch so that it holds only the final result. A
  commit that adds something and a later one that removes it both go.
  Fix-ups ("fix typo", "address review") are folded into the commit they
  fix.
- The simplest way, when the pull request is one change: squash the
  branch into one commit.

  ```sh
  git fetch origin
  git reset --soft $(git merge-base HEAD origin/main)
  git commit       # one conventional commit message for the whole change
  git push --force-with-lease
  ```

  For several commits, use `git commit --fixup=<commit>` while working
  and `git rebase --autosquash origin/main` before review.
- Rewrite only your own branch, never `main` or someone else's, and
  always push with `--force-with-lease`.
- Don't push work that isn't part of the change (stray files, debugging
  code, formatting of lines you didn't touch).

## Semantic versioning

The version is `MAJOR.MINOR.PATCH` in `Cargo.toml`, following
[Semantic Versioning 2.0.0](https://semver.org/). It's set when a release
is made (see [RELEASE.md](../../RELEASE.md)), never in a feature or fix
pull request.

The next version follows from the commits since the last release tag:

| Commits since the last release | From 1.0.0 on | While still 0.x |
|---|---|---|
| any breaking change (`!`) | MAJOR | MINOR |
| any `feat` | MINOR | PATCH |
| only `fix`, `perf` and others | PATCH | PATCH |

`git cliff --bumped-version` works this out from the history.

## Release notes from the commits

The changelog is generated with [git-cliff](https://git-cliff.org) and
the configuration in [`cliff.toml`](../../cliff.toml): `feat`, `fix` and
`perf` commits, grouped as New, Fixed and Faster, breaking changes marked.
Other types are left out, and so are commits that don't follow
Conventional Commits, such as the history from before this rule.

```sh
cargo install git-cliff
git cliff --unreleased                                  # what the next release would say
git cliff --bumped-version                              # the next version number
git cliff --unreleased --bump --prepend CHANGELOG.md    # add the release to the changelog
```

So don't edit `CHANGELOG.md` by hand in a pull request: write a good
commit message and the changelog follows from it.
