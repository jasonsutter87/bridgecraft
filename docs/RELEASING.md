# Releasing, for the owner

GitHub builds and tries everything. You sign it, on your own Mac. Nobody sees anything before you choose **Publish**.

- For 0.1.0, start at [The first release](#the-first-release-010).
- For later ones, start at [A release](#a-release). `1.2.3` stands for your version there.
- If you only want to tick things off, go to the [checklist](#checklist).

## The first release, 0.1.0

This is done already: both keys are made and in the app, the version and the text of the release are written, and the settings on GitHub are on. This is what is left.

Open the Terminal and go to the project's folder: the main copy, not a worktree or another copy beside it. Type `cd`, a space, and drag the folder from the Finder into the window. Then press Enter. In the commands below, that is the line `cd path/to/bridgecraft`. Type one line at a time.

**Before the day**

1. **Your backups.** Open them wherever you keep the two copies. In each there must be the two files `main.key` and `spare.key`, not only their passwords: a password without its file can't sign anything, and a file without its password can't either. `spare.key` shouldn't be on your computer any more.
2. **Two-step sign-in.** On GitHub, under [Settings > Password and authentication](https://github.com/settings/security), it should say that two-factor authentication is on. Whoever gets into your account could offer people a false download, so this matters.
3. **No key on GitHub.** This lists what GitHub holds for releases:
   ```
   gh secret list --env release --repo jasonsutter87/bridgecraft
   ```
   It should print nothing, or `no secrets found`. If it shows `UPDATE_KEY`, [SIGNING.md](SIGNING.md#5-settings-on-github) says how to take it out.

**On the day**

4. **Merge** the pull request for 0.1.0, once everything in it is green.
5. **Get exactly that**, and see which commit it is:
   ```
   cd path/to/bridgecraft
   git switch main && git pull
   git rev-parse HEAD
   ```
   The last line is a number of 40 letters and digits: the merged commit. **Keep it**, because the next steps ask for it. It is *not* the number that was reviewed, and that is right: merging always makes a new commit, with a new number. What has to be the same is what is in it. So put the reviewed number in the place of `REVIEWED` here:
   ```
   git diff REVIEWED HEAD
   ```
   It has to print nothing. If it prints anything, something was changed after the review: stop, and ask why.
6. **Keep the signing scripts** outside the project:
   ```
   cd path/to/bridgecraft
   packaging/sign-at-home.py install
   ```
   It prints `Kept in …/BridgeCraft-signing, from this commit:` and the number of step 5.
7. **Make the tag.** With this, GitHub starts to build:
   ```
   cd path/to/bridgecraft
   git tag v0.1.0
   git push origin v0.1.0
   ```
   It may print `Bypassed rule violations`. That is right: a rule says that nobody makes such tags, except you. At the end it says `[new tag]`.
8. **Wait** about half an hour for the [Release run](https://github.com/jasonsutter87/bridgecraft/actions/workflows/release.yml) to become green. Then there is a draft on the [releases page](https://github.com/jasonsutter87/bridgecraft/releases), and its title ends with **(not signed yet)**. Only you can see it. Don't publish it yet.
9. **Sign it:**
   ```
   cd path/to/bridgecraft
   git switch --detach v0.1.0
   ~/BridgeCraft-signing/sign-at-home.py v0.1.0
   ```
   It counts from 1 to 9, and asks you four things:

   | It asks | You |
   |---|---|
   | `Type its number to go on:` | type `0.1.0` |
   | `… lines follow. … Press Enter:` | press Enter, look, and press `q`. This is every change since the project began, so it is long. You don't have to read it |
   | `Is it the same one? Type yes:` | compare the number above it with the one of step 5, and type `yes` if they are the same |
   | `Password:`, twice | type the password of your main key. Nothing shows while you type |

   It downloads everything twice, so it takes some minutes. The end is `v0.1.0 is signed, and is still a draft.`, with a link. If it says `STOPPED`, nothing is lost: it says why, and what to do.
10. **Go back:**
    ```
    cd path/to/bridgecraft
    git switch main
    ```
11. **Try it.** Open the link, download the file for your own computer, and install it. Your computer warns you, because Apple and Microsoft don't know the app yet: [this is how to open it](UPDATES.md#the-first-time-you-open-it).
12. **Publish.** On the page of the draft choose the pencil (**Edit**), keep **Set as the latest release** ticked, and choose **Publish release**. After this its files can't be changed any more.
13. **Look once more** at what people get now. This downloads it again:
    ```
    gh release download v0.1.0 --repo jasonsutter87/bridgecraft --dir ~/Downloads/BridgeCraft-0.1.0
    cd ~/Downloads/BridgeCraft-0.1.0
    minisign -V -p ~/BridgeCraft-keys/main.pub -m SHA256SUMS
    shasum -a 256 -c SHA256SUMS
    cd path/to/bridgecraft
    ```
    The third line has to say `Signature and comment signature verified`, and the fourth `OK` for each file. The last one takes you back to the project. Otherwise do what [When something is wrong](#when-something-is-wrong) says.
14. **The website.** In the website's folder: `node scripts/sync.mjs`. Then try its download buttons.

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
5. Wait for the **Release** run on the [Actions page](https://github.com/jasonsutter87/bridgecraft/actions/workflows/release.yml), about half an hour. It ends with a draft whose title says **not signed yet**. Don't publish that one: no copy could update to it, and its signatures couldn't be added later.
6. Sign it, in the same folder:
   ```
   cd path/to/bridgecraft
   git switch --detach v1.2.3
   ~/BridgeCraft-signing/sign-at-home.py v1.2.3
   git switch main
   ```
   It asks you to type the version, whether you know all the changes, and twice for the password of your main key. See [below](#what-the-signing-checks). When it is done, the title no longer says that it isn't signed. Open the draft with the link that it prints, download the file for your own computer and [try it](UPDATES.md#the-first-time-you-open-it).
7. Choose **Edit**, keep **Set as the latest release** ticked, and **Publish release**. From now on people get it. Look once more at what they get, as in step 13 of the first release.
8. In the website's folder: `node scripts/sync.mjs`.

## What the signing checks

One command does all of it, and stops at the first thing that isn't right. Then it says what to do. It never publishes. It is your own copy, and runs nothing from the project. If the project's script is another one, it says so and shows the difference. [SIGNING.md](SIGNING.md#1-keep-the-signing-scripts-on-your-mac) says how to take that.

1. The commit that you tagged, the tag on GitHub and your folder are the same, it is on `main`, and no ready-made programs are hidden in it.
2. The version is the one you type, and higher than the last release. If your computer has a tag of a later one than GitHub, it stops: a release may have been deleted there. It also stops if immutable releases are off.
3. You know what changed. It lists every change since the last release, however many, and shows you line by line what is new in how releases are built, signed and updated. **Do read that.** Whether a change is yours is the one thing that it can't know. Long lists come page by page: Space goes on, `q` ends it. For a first release it gives you the commit instead, to compare with the one that was reviewed.
4. There is one draft, with the thirteen files of a release and nothing else.
5. GitHub confirms that it built each file from that very commit.
6. It signs them, on your Mac. minisign itself asks for the password.
7. It looks again whether GitHub's tag is still the same, and adds four small files to the draft: the signatures, and the lists that they are for.
8. It downloads the draft again. Every file must be the one that you signed. Then it takes "not signed yet" out of the title.
9. It looks once more at the tag, the draft and all its files, and leaves the last click to you.

It opens and runs none of the downloads. If it was cut off after step 7, delete `update.json`, `SHA256SUMS` and their `.minisig` files from the draft, and start again.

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

For 1.2.3, in the project's folder. For the first release, use `0.1.0` and also do the lines with a star.

- [ ] * Both backups opened, each with `main.key` and `spare.key`, and `spare.key` not on this computer
- [ ] * Two-step sign-in is on
- [ ] * `gh secret list --env release --repo jasonsutter87/bridgecraft` shows no `UPDATE_KEY`
- [ ] `Cargo.toml`, `Cargo.lock` and `CHANGELOG.md` have the new version
- [ ] The pull request is green, and merged
- [ ] `cd path/to/bridgecraft`, the main copy, and `git switch main && git pull`
- [ ] * `git rev-parse HEAD` gives a number to keep, and `git diff REVIEWED HEAD` prints nothing
- [ ] * `packaging/sign-at-home.py install` prints the same number
- [ ] `git tag v1.2.3 && git push origin v1.2.3`
- [ ] The **Release** run is green, and the draft says **(not signed yet)**
- [ ] `git switch --detach v1.2.3`
- [ ] `~/BridgeCraft-signing/sign-at-home.py v1.2.3` ends with **is signed, and is still a draft**
- [ ] `git switch main`
- [ ] The download for this computer opens and works
- [ ] **Edit**, **Set as the latest release** ticked, **Publish release**
- [ ] Downloaded again: `minisign -V` says **verified**, and `shasum` says **OK** for each file
- [ ] In the website's folder: `node scripts/sync.mjs`, and its buttons work

**STOPPED**, or anything else than this? Don't publish. Read what it says, and then [When something is wrong](#when-something-is-wrong).
