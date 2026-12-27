# Helping with BridgeCraft

Thank you! Bug reports and ideas help as much as code. [Open an issue](https://github.com/jasonsutter87/bridgecraft/issues/new/choose)
for either. They are public, so leave out anything private. For a security problem, see [SECURITY.md](SECURITY.md).

## Changing the code

1. For anything bigger than a small fix, open an issue first, so that nobody works for nothing.
2. Make a branch from `develop`, such as `feature/color-mode-filter` or `fix/version-on-windows`.
3. Add a test that fails without your change. Then run what GitHub will run:
   ```sh
   cargo clippy --locked --all-targets -- -D warnings
   cargo test --locked
   ```
4. Open a pull request into `develop`. When it is green and has been looked at, it is squashed into one commit.

## The branches

```
feature/*  ->  develop  ->  staging  ->  main  ->  tag v1.2.3
```

| Branch | What it is for |
| --- | --- |
| `develop` | The next version. Every change begins here |
| `staging` | A version that is nearly ready. GitHub also tries the whole release here: it builds, installs, updates and removes it on every system. Then it gets a security test |
| `main` | What has been released, or is about to be |

All three take pull requests only. `staging` takes them from `develop`, and `main` from `staging`; the **flow** check sees to that.
[How a release is made](docs/RELEASING.md)

## Translations

Each language is one plain text file, `app/lang/<code>.txt`: a line in English, the same in that language, and an empty line.
To correct something, change the second line and open a pull request, or tell us in an issue. You don't need to know Rust.

- Leave names in braces such as `{folder}` as they are. You can move them in the sentence
- ` | ` divides the forms for one and for many, such as `{n} Datei | {n} Dateien`
- Texts about privacy, deleting and replacing must say exactly what the English says

`cargo test every_language` finds missing texts and broken braces. After a change to Japanese, Korean, Chinese, Thai or Lao,
`cargo test browser_version_brings` says whether the browser version needs more letters. If so, run `web/fonts.sh`.

## Two rules

- **Clean-room.** Don't use code, icons, texts or pictures from Adobe's apps, or code under the GPL or AGPL.
- **No real people's photos or folder names** in the code, tests or pictures. The [samples](web/samples/SOURCES.md) are free to use.
