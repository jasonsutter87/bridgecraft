# Releasing, for the owner

GitHub builds and tries everything. Then it waits for you: it signs only after you choose **Approve**, and nobody sees anything before you choose **Publish**. `1.2.3` stands for your version here. If you only want to tick things off, go to the [checklist](#checklist).

## A release

Before the first one with your own keys, do [SIGNING.md](SIGNING.md).

1. On a branch from `develop`, put the new version in `Cargo.toml` (the line `version = "1.2.3"`, which is the only place), and run `cargo update --workspace` so that `Cargo.lock` follows.
2. In `CHANGELOG.md`, add a section `## 1.2.3` that says what changes for people. It becomes the text of the release.
3. Push the branch, and open a pull request into `develop`. When that is merged, open one from `develop` into `staging`, and merge it with **Create a merge commit**. On `staging`, besides the usual tests, the **Release** workflow makes a trial of the whole release with throwaway keys. It installs and removes every package, and updates an older version on a Mac and on Windows. When all is green, and the security test of `staging` found nothing above Info, open a pull request from `staging` into `main`, and merge it the same way.
4. Take the merged `main`, and make the tag. Only the tag is pushed:
   ```
   cd path/to/bridgecraft
   git switch main && git pull
   git tag v1.2.3 && git push origin v1.2.3
   ```
   `Bypassed rule violations` is right here: only you may make such tags.
5. Wait for the **Release** run on the [Actions page](https://github.com/jasonsutter87/bridgecraft/actions/workflows/release.yml), about half an hour. Then it asks for you.
6. **Read what changed.** The commit on the run's page has to be the one that `git rev-parse HEAD` gives you. Below it is every change since the last release, and which files changed in how releases are built, signed and updated. Open **Show it** and read that: it is what will run beside your key. The link shows every line of the rest. Whether a change is yours is the one thing that no check can know.
7. **Approve.** On the same page choose **Review deployments**, tick **release**, then **Approve and deploy**. If you didn't start this release, or don't know a change, choose **Reject**.
8. After some minutes there is a draft on the [releases page](https://github.com/jasonsutter87/bridgecraft/releases). Its title must not say **(not signed yet)**. Download the file for your own computer and [try it](UPDATES.md#the-first-time-you-open-it).
9. **Publish.** Choose the pencil (**Edit**), keep **Set as the latest release** ticked, and **Publish release**. After this its files can't be changed any more.
10. Look once more at what people get now. This downloads it again:
    ```
    gh release download v1.2.3 --repo jasonsutter87/bridgecraft --dir ~/Downloads/BridgeCraft-1.2.3
    cd ~/Downloads/BridgeCraft-1.2.3
    minisign -V -p ~/BridgeCraft-keys/main.pub -m SHA256SUMS
    shasum -a 256 -c SHA256SUMS
    cd path/to/bridgecraft
    ```
    If you signed with the spare, it is `spare.pub`. It has to say `Signature and comment signature verified`, and `OK` for each file. Otherwise do what [When something is wrong](#when-something-is-wrong) says.
11. In the website's folder: `node scripts/sync.mjs`. Then try its download buttons.

## What the signing checks

1. The tag is the version in `Cargo.toml`, higher than every other, and on `main`.
2. The key waits for you, and is only there for the tag of a version. If someone changed that setting, the release stops.
3. Every download was opened, compared with what was built, installed and tried. Only files with the SHA-256 from then are signed.
4. The job that signs compiles nothing, opens no download and can't change a release. It hands over four small files: the signatures, and the lists that they are for.
5. The next job has no key. It checks the signatures with the public keys that are in the app, makes the draft, and compares what GitHub holds with what was signed. Only then does it take "not signed yet" out of the title.

If any of it isn't right, there is no draft, or its title says **(not signed yet)**. Don't publish that one.

## Signing at home

For when the main key is lost or stolen, or you don't want to sign on GitHub. Then the release is signed on your own Mac, by your copy of `packaging/sign-at-home.py`, which runs nothing from the project. [SIGNING.md](SIGNING.md#1-keep-the-signing-scripts-on-your-mac) says how to make that copy.

1. Before you make the tag:
   ```
   gh variable set SIGN_AT_HOME --body on --repo jasonsutter87/bridgecraft
   ```
   GitHub then asks for no approval, and its draft says **(not signed yet)**.
2. Sign that draft:
   ```
   cd path/to/bridgecraft
   git switch --detach v1.2.3
   ~/BridgeCraft-signing/sign-at-home.py v1.2.3
   git switch main
   ```
   With the spare key, add `--key ~/BridgeCraft-keys/spare.key`. It counts from 1 to 9, and asks you to type the version, whether you know all the changes, and twice for the key's password. It ends with **is signed, and is still a draft**. If it says **STOPPED**, nothing is lost: it says why, and what to do. If it was cut off after step 7, delete `update.json`, `SHA256SUMS` and their `.minisig` files from the draft, and start again.
3. Go on with trying and publishing it, as above. To sign on GitHub again the next time:
   ```
   gh variable delete SIGN_AT_HOME --repo jasonsutter87/bridgecraft
   ```

If it says that something **isn't the commit that you tagged**, **isn't what you signed**, is **published already**, or wasn't built by GitHub, don't publish. Change your GitHub password, look at who has access, and delete the draft.

## A trial

To try it all without releasing: Actions > Release > **Run workflow**, on any branch.

## When something is wrong

**Before you published it.** Delete the draft and the tag, on GitHub and here (`git push --delete origin v1.2.3 && git tag -d v1.2.3`), fix it through a pull request, and tag again.

**After.** Withdraw it first: edit the release before it, tick **Set as the latest release**, and save. Copies that haven't installed the bad one then drop it the next time they look, which is within a day, even if they had already downloaded it, and wait for a higher one. If someone looks by hand, theirs says that the newest release is older than one that was here before.

Copies that have installed it stay on it, because no copy ever goes back to an older version. So release a higher one, such as 1.2.4, with the fault fixed or the change taken out. If the bad one was the first release, there is none before it: release the higher one right away.

**A copy that doesn't start after an update** puts the version before back by itself. Nothing is needed on that computer. There is one exception: if the update was cut off while the new version started for the first time, for example because the computer went off, the new one stays. Whoever has that downloads the newest version that works and installs it over the one that is there. No pictures or settings are touched.

**A key is lost or stolen:** see [SIGNING.md](SIGNING.md#if-something-happens-to-a-key).

## What is in a release

| File | For |
|---|---|
| `BridgeCraft-…-mac-universal.dmg` | Macs from macOS 11, both kinds |
| `BridgeCraft-…-windows-x64-setup.exe` | Windows, for one person, without an administrator |
| `BridgeCraft-…-windows-x64-portable.zip` | Windows, to unpack anywhere |
| `BridgeCraft-…-linux-x64` and `-arm64`, each `.AppImage`, `.deb`, `.rpm` | Linux from 2022 or later |
| Beside each `.AppImage`, a `.AppImage.zsync` | AppImage managers, to fetch only what changed. They trust GitHub for it, not our signature |
| `…update.tar.gz`, `update.json`, `update.json.minisig` | The app's own updater. The names must stay as they are |
| `SHA256SUMS`, `SHA256SUMS.minisig` | To check a download |

Each has the app, `bridgecraft-mcp` and the licences.

## Checklist

For 1.2.3, in the project's folder.

- [ ] `Cargo.toml`, `Cargo.lock` and `CHANGELOG.md` have the new version
- [ ] The pull request is green, and merged
- [ ] `cd path/to/bridgecraft`, the main copy, and `git switch main && git pull`
- [ ] `git tag v1.2.3 && git push origin v1.2.3`
- [ ] The **Release** run waits, and I read what changed
- [ ] **Review deployments**, **release**, **Approve and deploy**
- [ ] The run is green, and the draft's title doesn't say **(not signed yet)**
- [ ] The download for this computer opens and works
- [ ] **Edit**, **Set as the latest release** ticked, **Publish release**
- [ ] Downloaded again: `minisign -V` says **verified**, and `shasum` says **OK** for each file
- [ ] In the website's folder: `node scripts/sync.mjs`, and its buttons work

Anything else than this? Don't publish. See [When something is wrong](#when-something-is-wrong).
