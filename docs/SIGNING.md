# Keys and signing, for the owner

BridgeCraft updates itself, and it only believes an update that one of your two keys signed. This page is how you make those keys and where each one goes. You do it once, and it takes about ten minutes.

There are two, so that one accident isn't the end:

- **main** signs every release. GitHub holds it, and uses it only after you approve.
- **spare** is for the day the main one is lost or stolen. It never goes on GitHub.

Each has two halves. The **private** half (`.key`) signs: whoever has it and its password can sign an update. The **public** half (`.pub`) only checks, is part of the app, and may be seen by anyone.

Nobody else needs your private keys or passwords: no helper, no AI assistant, no form. If someone asks for them, say no.

## 1. Make the two keys

Do this on your own computer, in the BridgeCraft folder, on the branch that is to be released.

1. Install the tool that makes them, if it isn't there yet:
   ```
   brew install minisign
   ```
2. Think of two different, long passwords and save both in your password manager first. An update can't be signed without them, and nobody can reset them.
3. Make the main key. It asks for its password twice, and shows nothing while you type:
   ```
   packaging/make-key.sh main
   ```
4. Make the spare, with the other password:
   ```
   packaging/make-key.sh spare
   ```
5. Check that both are there:
   ```
   python3 packaging/release.py keys core/keys && echo Good
   ```

The private halves are now in `BridgeCraft-keys` in your home folder. The public halves are in the project, in `core/keys/`.

## 2. Back them up

1. Copy the whole `BridgeCraft-keys` folder to a USB stick and put it somewhere safe, away from your computer.
2. Attach `main.key` and `spare.key` to their entries in your password manager, if it can hold files. That is a second copy.
3. Delete `spare.key` from your computer once you have opened both copies and seen that it is there.

Don't put the folder in Dropbox, iCloud or an email, and never in the project.

## 3. Give GitHub the main key

It goes in the `release` environment, which only works for a version tag and only after you approve.

1. The key itself:
   ```
   gh secret set UPDATE_KEY --env release --repo jasonsutter87/bridgecraft < ~/BridgeCraft-keys/main.key
   ```
2. Its password. This asks for it, so that it doesn't stay in your Terminal's history:
   ```
   gh secret set UPDATE_KEY_PASSWORD --env release --repo jasonsutter87/bridgecraft
   ```
3. Look whether both names are listed:
   ```
   gh secret list --env release --repo jasonsutter87/bridgecraft
   ```

## 4. Put the public halves in the app

```
git add core/keys/main.pub core/keys/spare.pub
git commit -m "The public keys for updates"
git push
```

`git status` must not show any `.key` file. Until both public keys are in, the app never looks for updates and a release stops with a message that says so.

The first public version must already have both. A copy without them can't update itself, and people would have to download the next one by hand.

## 5. Approve a release

[RELEASING.md](RELEASING.md) has the whole release. When GitHub has built and tried everything, it waits for you:

1. Open the run on the Actions page. It says "Waiting for review".
2. Check that the tag is the one that you made, and that the jobs before it are green.
3. Choose **Review deployments**, tick **release**, then **Approve and deploy**.

If you didn't start a release and get asked, choose **Reject**.

## Apple and Microsoft signing (off for 0.1.0)

This is something else: it takes away the warning when someone first opens the app. One switch turns on both, so that Mac and Windows get it together. If it is on and any of these is missing, the release stops.

**Leave it off for now.** Before anything is signed, the release compares every download with what was built. It can't do that yet for programs that Apple or Microsoft signed, because signing changes them. So a release stops at once if the switch is on. First `packaging/check.py` has to compare the programs without their signature, and every other file as it is.

Put the secrets in the `release` environment the same way as above (`gh secret set NAME --env release …`):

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

With the switch on, GitHub asks you twice for each release: before it signs the apps, and before it signs the updates.

## If something happens to a key

**The main key or its password is lost.** Nobody else has it, so there is no hurry.

1. Delete `main.key` and `main.pub` from `~/BridgeCraft-keys`, and make a new one as in step 1.3.
2. Put the **spare** private key and its password in `UPDATE_KEY` and `UPDATE_KEY_PASSWORD`, as in step 3.
3. Release a new version with the new `main.pub`. Copies everywhere accept it, because the spare signed it.
4. Put the new main key and its password in `UPDATE_KEY` and `UPDATE_KEY_PASSWORD`. Releases after that are signed with it.

A copy that is still older than the release of step 3 doesn't know the new key. Those people download the newest version by hand.

**The main key is stolen, or may be.** Do the same, today. Change your GitHub password as well, look at who has access to the repository, and delete releases you didn't make. The thief can't lock the spare out: whatever version they signed with the old key, copies still accept what the spare signs. Until people have the new version, though, their copies believe the stolen key too.

**The spare is lost.** Make a new one, and release a version with the new `spare.pub`, signed with the main key as usual.

**The spare is stolen.** The same, today.

**Both are gone.** No copy can be updated any more. Make two new keys, release, and tell people to download it by hand.
