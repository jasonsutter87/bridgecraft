# Keys and signing, for the owner

BridgeCraft updates itself, and it only believes an update that one of your two keys signed. This page is how you make those keys and where each one goes. You do it once, and it takes about ten minutes. [RELEASING.md](RELEASING.md) is about using them.

**The keys are made already** and are in the app, so parts 2 to 4 are done.

There are two, so that one accident isn't the end:

- **main** signs every release. GitHub holds it, in the environment `release`, and uses it only for the tag of a version and only after you approve.
- **spare** is for the day the main one is lost or stolen. It is never on GitHub, and not on your computer either.

Each has two halves. The **private** half (`.key`) signs: whoever has it and its password can sign an update. The **public** half (`.pub`) only checks, is part of the app, and may be seen by anyone.

What this means: whoever gets into your GitHub account could approve and sign a false update. So protect that account well, see [below](#5-settings-on-github). The spare is what gets you out of it: copies of the app accept it as well, and it isn't there to be stolen. If you would rather keep the main key on your Mac, [signing at home](RELEASING.md#signing-at-home) does that.

Besides GitHub, as part 5 says, nobody needs your private keys or passwords: no helper, no AI assistant, no form. If someone asks for them, say no.

## 1. Keep the signing scripts on your Mac

You need this to make keys and to [sign at home](RELEASING.md#signing-at-home), not for a usual release. When GitHub signs, the scripts that run beside the key come from the version that you tagged. So there, reading what changed before you approve is what protects the key.

The script that signs also checks the release, and another one sees the password when you make a key. If they came with each release, someone who changed the release could change them as well. So you keep a copy outside the project.

1. Install the tool that makes keys, and GitHub's own, if they aren't there yet:
   ```
   brew install minisign gh
   ```
2. In the project's folder, see which commit you have:
   ```
   cd path/to/bridgecraft
   git rev-parse HEAD
   ```
   Compare the number with the commit that was reviewed. If it was merged after that, the number is another one: then `git diff REVIEWED HEAD` has to print nothing, with the reviewed number in the place of `REVIEWED`. Go on only if one of these is so. This is the one time that you have to trust what is in the folder.
3. Make the copy:
   ```
   packaging/sign-at-home.py install
   ```
   It goes to `BridgeCraft-signing` in your home folder. The command prints the commit again, and how to sign. From then on only that copy signs and makes keys, and it runs nothing from the project.

If the project has newer scripts one day, your copy says so when you sign, shows every line that differs, and goes on as it was. To take the new ones, run this in the project's folder. It shows the differences and asks first:

```
~/BridgeCraft-signing/sign-at-home.py install
```

If you don't know why a script changed, say no, and find out who changed it.

## 2. Make the two keys

Do this in the project's folder, on a new branch.

1. Think of two different, long passwords and save both in your password manager first. An update can't be signed without them, and nobody can reset them.
2. Make the main key. It asks for its password twice, and shows nothing while you type:
   ```
   ~/BridgeCraft-signing/make-key.sh main
   ```
3. Make the spare, with the other password:
   ```
   ~/BridgeCraft-signing/make-key.sh spare
   ```
4. Check that both are there:
   ```
   python3 packaging/release.py keys core/keys && echo Good
   ```

The private halves are now in `BridgeCraft-keys` in your home folder. The public halves are in the project, in `core/keys/`.

## 3. Back them up

1. Copy the whole `BridgeCraft-keys` folder to a USB stick and put it somewhere safe, away from your computer.
2. Attach `main.key` and `spare.key` to their entries in your password manager, if it can hold files. That is a second copy.
3. Delete `spare.key` from your computer once you have opened both copies and seen that it is there.

`main.key` stays in `~/BridgeCraft-keys`, where signing looks for it. Without its password it is of no use to anyone.

Don't put the folder in Dropbox, iCloud or an email, and never in the project.

## 4. Put the public halves in the app

On that branch, and then through a pull request, like every change:

```
git add core/keys/main.pub core/keys/spare.pub
git commit -m "The public keys for updates"
git push -u origin HEAD
```

`git status` must not show any `.key` file. Until both public keys are in, the app never looks for updates and a release stops with a message that says so.

The first public version must already have both. A copy without them can't update itself, and people would have to download the next one by hand.

## 5. Settings on GitHub

These are on, and should stay on. They are on the [settings page](https://github.com/jasonsutter87/bridgecraft/settings):

- **Immutable releases**, under General > Releases. The files and the tag of a published release can't be changed any more. Signing at home looks whether this is on. Signing on GitHub can't, so look here now and then.
- **`main`, `staging` and `develop` are protected**, under Rules (`main` also under Branches). Every change comes in through a pull request, also yours, and nobody can overwrite what is there.
- **Only you make, move or delete tags** that start with `v`, under Rules.
- **Private vulnerability reporting**, under Advanced Security. People can tell you about a security fault without telling everyone.

- **The environment `release`**, under Environments, has you as the only reviewer, is only for tags like `v*`, and doesn't let administrators skip that. Every run of the Release workflow looks whether this is so.

Someone who has your login can change them back. So two things are left for you, once:

1. **The main key on GitHub**, in that environment and not among the secrets of the repository, which every workflow could read. The second command asks for the key's password, and shows nothing while you type:
   ```
   gh secret set UPDATE_KEY --env release --repo jasonsutter87/bridgecraft < ~/BridgeCraft-keys/main.key
   gh secret set UPDATE_KEY_PASSWORD --env release --repo jasonsutter87/bridgecraft
   ```
   Nobody can read them there again, also not you, so keep your backups. This shows only their names:
   ```
   gh secret list --env release --repo jasonsutter87/bridgecraft
   ```
   And this must not show them, because every workflow could read those:
   ```
   gh secret list --repo jasonsutter87/bridgecraft
   ```
   Never do this with the spare. The signing refuses it.
2. **Your own account.** Sign in with two steps, and delete [tokens](https://github.com/settings/tokens) that you don't need. The `gh` command on your Mac has one that can do nearly everything: also make a tag, approve it and publish, without any password. So whatever runs as you on your Mac could release a version. Lock it, and be careful what you run there.

## Apple and Microsoft signing (off for 0.1.0)

This is something else: it takes away the warning when someone first opens the app. One switch turns on both, so that Mac and Windows get it together. If it is on and any of these is missing, the release stops.

**Leave it off for now.** Before anything is signed, the release compares every download with what was built. It can't do that yet for programs that Apple or Microsoft signed, because signing changes them. So a release stops at once if the switch is on. First `packaging/check.py` has to compare the programs without their signature, and every other file as it is.

These can't be used from home as easily, so GitHub holds them, in the `release` environment. That only works for a version tag, and only after you approve. For each one:

```
gh secret set NAME --env release --repo jasonsutter87/bridgecraft
```

| Secret | What it is |
|---|---|
| `APPLE_CERTIFICATE` | Your "Developer ID Application" certificate, exported as .p12, as text: `base64 -i certificate.p12` |
| `APPLE_CERTIFICATE_PASSWORD` | The password you chose for the .p12 |
| `APPLE_SIGNING_IDENTITY` | Its full name, such as `Developer ID Application: Your Name (TEAMID)` |
| `APPLE_ID` | The email address of your Apple developer account |
| `APPLE_PASSWORD` | An app-specific password from account.apple.com, not your real one |
| `APPLE_TEAM_ID` | The ten letters and digits of your team |
| `AZURE_TENANT_ID`, `AZURE_CLIENT_ID`, `AZURE_CLIENT_SECRET` | The app registration that may sign with Artifact Signing |

And these, which aren't secret, as variables of the same environment (`gh variable set NAME --env release …`):

| Variable | What it is |
|---|---|
| `AZURE_SIGNING_ENDPOINT` | Such as `https://eus.codesigning.azure.net` |
| `AZURE_SIGNING_ACCOUNT` | The name of the Artifact Signing account |
| `AZURE_SIGNING_PROFILE` | The name of the certificate profile |

Then, once `check.py` can do that, turn it on for the whole repository:

```
gh variable set SIGNING --body on --repo jasonsutter87/bridgecraft
```

With the switch on, GitHub asks you during each release, before it signs the apps for Apple and Microsoft: open the run on the Actions page, choose **Review deployments**, tick **release**, then **Approve and deploy**. If you didn't start a release and get asked, choose **Reject**. It asks once more before it signs the updates.

## If something happens to a key

**The main key or its password is lost.** Nobody else has it, so there is no hurry.

1. Delete `main.key` and `main.pub` from `~/BridgeCraft-keys`, and make a new one as in step 2.2, with your own copy of the script.
2. Copy `spare.key` from your backup to `~/BridgeCraft-keys`.
3. Release a new version with the new `main.pub`, and [sign it at home](RELEASING.md#signing-at-home) with the spare. Do all its steps, beginning with the switch. The command is then:
   ```
   ~/BridgeCraft-signing/sign-at-home.py v1.2.3 --key ~/BridgeCraft-keys/spare.key
   ```
   Copies everywhere accept it, because they know the spare.
4. Delete `spare.key` from your computer again. Releases after that are signed with the new main key, which you put on GitHub as in part 5.

A copy that is still older than that release doesn't know the new key. Those people download the newest version by hand.

**The main key is stolen, or may be.** Take it off GitHub first, with `gh secret delete UPDATE_KEY --env release --repo jasonsutter87/bridgecraft`. Then do the same, today. The project may have been changed too, so use only the scripts in `~/BridgeCraft-signing`, and say no to newer ones until you know what happened. Change your GitHub password as well, look at who has access to the repository, and delete releases you didn't make. The thief can't lock the spare out: whatever version they signed with the old key, copies still accept what the spare signs. Until people have the new version, though, their copies believe the stolen key too.

**The spare is lost.** Make a new one, and release a version with the new `spare.pub`, signed with the main key as usual.

**The spare is stolen.** The same, today.

**Both are gone.** No copy can be updated any more. Make two new keys, release, and tell people to download it by hand.
