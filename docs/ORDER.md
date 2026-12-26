# Your own order

Drag photos to where you want them. A line shows where they will go. You can select several
first, and Alt with the left or right arrow moves them one place at a time. This works in
folders and in collections.

- Sort by "Your own order" shows it again after you have sorted another way.
- Batch rename numbers the files in the order you see, so arranging first and renaming
  after gives them names in that order.
- New files come last until you move them. Renaming in BridgeCraft keeps a file's place.

## Where it is kept

A folder's order is in a hidden file called `.BridgeSort` in that folder, the way Adobe
Bridge does it. BridgeCraft reads an order made in Bridge. Adobe doesn't describe the
file, so this follows what people have found in theirs. We haven't tried it with Bridge
itself yet: please tell us if an order from one doesn't show in the other.

- Nothing is written until you move something. Your photos aren't changed.
- If the file is there and can't be read, or is online only, BridgeCraft leaves it alone
  and says that your order couldn't be saved.
- The file has the names of your files, so whoever gets the folder can read them. A photo that you
  move away or put in the trash with BridgeCraft leaves the list. One that you delete with another
  program stays in it until you arrange the folder again. BridgeCraft doesn't write down when a photo
  was made. Bridge does.
- A collection's order is in BridgeCraft's own library.
