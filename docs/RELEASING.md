# Releasing, for the owner

GitHub builds and tries everything. You sign it, on your own Mac. Nobody sees anything before you choose **Publish**.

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
5. Wait for the **Release** run on the [Actions page](https://github.com/jasonsutter87/bridgecraft/actions/workflows/release.yml), about half an hour. It ends with a draft that isn't signed yet.
6. Sign it, in the same folder:
   ```
   git switch --detach v0.1.1
   packaging/sign-at-home.py v0.1.1
   git switch main
   ```
   It asks you to type the version, whether you know all the changes, and twice for the password of your main key. See [below](#what-the-signing-checks). When it is done, open the draft on the [releases page](https://github.com/jasonsutter87/bridgecraft/releases), download the file for your own computer and try it.
7. Choose **Edit**, keep **Set as the latest release** ticked, and **Publish release**. From now on people get it.
8. In the website's folder: `node scripts/sync.mjs`.

## What the signing checks

One command does all of it, and stops at the first thing that isn't right. Then nothing is published, and it says what to do.

1. The commit that you tagged, the tag on GitHub and your folder are the same, and it is on `main`.
2. The version is the one you type, and higher than the last release.
3. You know what changed. It lists the changes since the last release, and which of them are about building and signing. **Read those.** They are what stops someone who got into your GitHub account: the command you run came from there as well.
4. The draft has the eleven files of a release, and nothing else.
5. GitHub confirms that it built each file from that very commit.
6. It signs them, on your Mac. minisign itself asks for the password.
7. It adds four small files to the draft: the signatures, and the lists that they are for.
8. It downloads the draft again. Every file must be the one that you signed.
9. It leaves the last click to you.

It opens and runs none of the downloads. If it was cut off after step 7, delete `update.json`, `SHA256SUMS` and their `.minisig` files from the draft, and start again.

If it says that something **isn't what you tagged**, **isn't what you signed**, or wasn't built by GitHub, don't publish. Change your GitHub password, look at who has access, and delete the draft.

## A trial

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
