# Releasing, for the owner

GitHub builds, tries and signs everything. You decide three times: with the tag, with **Approve**, and with **Publish**. Nobody sees anything before the last one.

The first time, do [SIGNING.md](SIGNING.md) first: both keys must be in place.

## A release

1. On a branch, put the new version in `Cargo.toml` (the line `version = "0.1.1"`, which is the only place), and run `cargo update --workspace` so that `Cargo.lock` follows.
2. In `CHANGELOG.md`, add a section `## 0.1.1` that says what changes for people. It becomes the text of the release.
3. Open a pull request. Besides the usual tests, the **Release** workflow makes a trial of the whole release with throwaway keys. It installs and removes every package, and updates an older version on a Mac and on Windows. Merge when all is green.
4. On `main`, make the tag:
   ```
   git switch main && git pull
   git tag v0.1.1 && git push origin v0.1.1
   ```
5. Open the **Release** run on the [Actions page](https://github.com/jasonsutter87/bridgecraft/actions/workflows/release.yml). After about half an hour it waits for you. Choose **Review deployments**, tick **release**, and **Approve and deploy**. By then every download was opened and compared with what was built. Now it signs exactly those files.
6. Open the draft on the [releases page](https://github.com/jasonsutter87/bridgecraft/releases). Download the file for your own computer and try it.
7. Choose **Edit**, keep **Set as the latest release** ticked, and **Publish release**. From now on people get it.
8. In the website's folder: `node scripts/sync.mjs`.

To try it all without releasing: Actions > Release > **Run workflow**, on any branch.

## When something is wrong

**Before you published it.** Delete the draft and the tag (`git push --delete origin v0.1.1`), fix it, and tag again.

**After.** Withdraw it first: edit the release before it, tick **Set as the latest release**, and save. Copies that haven't installed the bad one then drop it the next time they look, which is within a day, even if they had already downloaded it, and wait for a higher one. If someone looks by hand, theirs says that the newest release is older than one that was here before.

Copies that have installed it stay on it, because no copy ever goes back to an older version. So release a higher one, such as 0.1.2, with the fault fixed or the change taken out. If the bad one was the first release, there is none before it: release the higher one right away.

**A copy that doesn't start after an update** puts the version before back by itself. Nothing is needed on that computer. There is one exception: if the update was cut off while the new version started for the first time, for example because the computer went off, the new one stays. Whoever has that downloads the newest version that works and installs it over the one that is there. No pictures or settings are touched.

**A key is lost or stolen:** see [SIGNING.md](SIGNING.md#if-something-happens-to-a-key).

## What is in a release

| File | For |
|---|---|
| `BridgeCraft-…-mac-universal.dmg` | Macs from macOS 11, both kinds |
| `BridgeCraft-…-windows-x64-setup.exe` | Windows, for one person, without an administrator |
| `BridgeCraft-…-windows-x64-portable.zip` | Windows, to unpack anywhere |
| `BridgeCraft-…-linux-x64` and `-arm64`, each `.AppImage`, `.deb`, `.rpm` | Linux from 2022 or later |
| `…update.tar.gz`, `update.json`, `update.json.minisig` | The app's own updater. The names must stay as they are |
| `SHA256SUMS`, `SHA256SUMS.minisig` | To check a download |

Each has the app, `bridgecraft-mcp` and the licences.
