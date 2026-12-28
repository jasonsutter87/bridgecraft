# Updates

BridgeCraft can look for a new version of itself, so that you get fixes without going back to the website.

## What it does

- **When.** Between ten seconds and a minute after it starts, and then once a day while it is open. If GitHub can't be reached or the download fails, it tries again after an hour. A download that fails twice waits for the next day. **Help > Check for updates** looks right away.
- **What it asks for.** Two small files from the [releases page](https://github.com/jasonsutter87/bridgecraft/releases) of this project on GitHub: the number of the newest version, and its signature. Only if there is something newer does it download that.
- **What it sends.** The question itself, with the name BridgeCraft and its version. As with any website, GitHub also sees your internet address. Nothing about you, your computer or your files is sent, and nobody counts who asks.
- **What you see.** Nothing, until a new version is ready. Then the bar at the bottom has a button, **Restart to update**. It is up to you when you press it. Nothing is installed before that, and never while something is being saved or downloaded.

When you press it, the new version opens on the same folder and the old window closes. If the new version doesn't start, the old one comes back by itself, with [one exception](#if-it-is-cut-off). The old one is only cleared away after the new one has shown its window. If a new version turns out to have a fault and is withdrawn before you installed it, the button goes away the next time BridgeCraft looks. Your settings, collections and photos aren't touched.

## If it is cut off

The old window puts the old version back, so it has to be running still. If the computer goes off, or someone ends BridgeCraft by force, in the few seconds while the new version starts for the first time, the new one stays. Nearly always it just works the next time you open it.

If it doesn't start, [download the newest version](https://github.com/jasonsutter87/bridgecraft/releases) and install it like the first time, over the one that is there. Your settings, collections and photos aren't touched.

## Turning it off

Untick **Help > Check once a day**. BridgeCraft then never asks by itself, also not after a restart. If it is looking right then, it asks for nothing more. **Help > Check for updates** still works when you choose it.

## Which copies update themselves

| How you got it | What happens |
|---|---|
| Mac, `.dmg` | Updates itself. Move it to Applications first: a copy opened from the disk image or straight from Downloads can't, and says so |
| Windows, setup program | Updates itself, without asking for an administrator |
| Windows, portable `.zip` | Updates itself in the folder it is in |
| Linux, AppImage | Tells you that there is a new version, and opens the page to download it. Programs that manage AppImages can update it too: they trust GitHub for that, and don't check our signature |
| Linux, `.deb` or `.rpm` | The same. Install the new package over the old one. BridgeCraft never changes what your system's package manager put there |
| Built from the source | With `--release` it tells you, like on Linux. Otherwise it never looks |

Only one copy of BridgeCraft at a time installs or clears away an update, also when two people on one computer share it. A window that is still open from before an update can't install another one: close it and open BridgeCraft again. What anyone else leaves beside the app is never put in.

On a Mac, the app has to be on a disk in the APFS format, like every Mac's own disk since 2017. On another one it says that it can't replace itself, and leads you to the download.

If BridgeCraft may not change the folder it is in, it says so and leads you to the download.

An AI assistant that is using `bridgecraft-mcp` during an update goes on with the old one until the assistant is started again.

## Why you can trust an update

Every update is signed by the makers of BridgeCraft, with a private key. GitHub holds that key apart from everything that builds the app, and uses it only for a new version and only after the owner approved that one. A second key, for the day something happens to the first, isn't on GitHub at all. Before anything is unpacked, and again just before it is installed, BridgeCraft checks the signature against two keys that are built into it. The signature covers the version, the name and the size, so an update can't be swapped for another one, or for an older one with known faults. Whatever doesn't fit is thrown away, and the version you have stays.

[SIGNING.md](SIGNING.md) says how the keys are kept.

## The first time you open it

For now the downloads aren't signed with Apple or Microsoft, which costs money every year. So your computer warns you once, for the first copy that you download:

- **Mac.** It says that Apple couldn't check BridgeCraft for malware. Choose **Done**, then open **System Settings > Privacy & Security**, scroll down, and choose **Open Anyway** beside BridgeCraft.
- **Windows.** A blue window says that Windows protected your PC. Choose **More info**, then **Run anyway**.

Only do this with a file from this project's releases page. Updates that BridgeCraft installs itself don't bring the warning back. After an update, a Mac may ask again whether BridgeCraft may see your Desktop, Documents or Downloads.

### Checking a download yourself

This is the check to use if you want to be sure. Compare the file with `SHA256SUMS` on the same page. That list is signed with the same key as the updates, in `SHA256SUMS.minisig`. With [minisign](https://jedisct1.github.io/minisign/) and [main.pub](../core/keys/main.pub) you can check both:

```
minisign -V -p main.pub -m SHA256SUMS
shasum -a 256 --ignore-missing -c SHA256SUMS
```

Keep your `main.pub`, and use the one you have the next time. Someone who could change files in this project could change the one that is here as well, but not make a signature that fits yours: for that they would have to get into the owner's account.

You can also ask GitHub about a file:

```
gh attestation verify BridgeCraft-1.2.3-mac-universal.dmg --repo jasonsutter87/bridgecraft
```

That proves that GitHub built the file in this project. It doesn't prove that it was built from the right code, or that the owner wanted it: anyone who may start a build there gets that. So take it as an extra, and the signature as the answer, because that needs the owner's approval.
