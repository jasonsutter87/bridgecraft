# Searching by what's in photos

Type "dog on a beach" and see the photos that show one, whatever they are called and without any keywords.
It understands many languages.

## Turning it on

It is off until you turn it on: Tools, then **Search by what's in photos…**. That downloads about 400 MB from
GitHub, once. You can stop the download, and it goes on where it was. GitHub sees your internet address then, as any
website does, and nothing about you or your photos.

After that, there is an eye in front of the search box. Click it to change between searching by name and keywords, and
searching by what's in photos. The photos that fit best come first, and the other filters still count.

## What it looks at

- BridgeCraft looks at the photos in each folder you open, in the background. The first time that takes a while: some
  hundred photos in a minute or two. You can search meanwhile, and more photos join as it goes on. The bar at the bottom says how far it is.
- It looks at a photo only once, and again when the picture changes. A star or a keyword doesn't count as a change.
- A search is about what is open. With View, "Show files of subfolders" on, that is the folder with all in it.
- Videos aren't looked at, and neither are photos that are [online only](CLOUD.md), because that would download them.

## Photos like one

Select a photo, then choose **Find similar photos** in its menu or under Tools. The most alike come first. Type something, click the
eye, or clear the filters to end it. To find the very same file twice, use Tools, then **Find duplicates…**.

## What to expect

It is good at things, places, light and moods: "foggy forest", "red car", "sunset over water". It is less good
at counting, at small details, and at telling who someone is. It shows the photos that fit well and nothing if none does,
but it is guessing: sometimes one is missing, and sometimes one doesn't belong.

## What stays where

- **All of it happens on your computer.** No photo leaves it, and neither does anything you type.
- **What it saw is kept as numbers**, 800 bytes for each photo, in the `photo-search` folder beside
  BridgeCraft's settings, which only you can read. The names of photos and folders aren't in there. Like a thumbnail, such numbers say something about what is in a photo.
- **What you type isn't saved.**
- AI assistants that you connect can't search this way.
- **Turning it off deletes all of it:** the download and the numbers.

While it looks at photos it needs up to about 1 GB of memory. It gives that back when it has nothing to do.

## The model

It is Google's [SigLIP 2](https://huggingface.co/google/siglip2-base-patch16-224) (base, 224 pixels), under the
[Apache License 2.0](https://www.apache.org/licenses/LICENSE-2.0). We made its numbers smaller, so that it is a quarter of the
size: [`sight/model.py`](../sight/model.py) is how. BridgeCraft only uses the very files we made, and checks
that each time it opens them.

The browser version doesn't have this, because of the size.
