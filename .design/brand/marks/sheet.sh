#!/bin/sh
# Contact sheet of every mark: sheet.sh <out.png>. Needs rsvg-convert and ImageMagick.
cd "$(dirname "$0")"; T=$(mktemp -d)
for a in octopus pelican retriever; do
  (rsvg-convert -w 560 $a.svg -o $T/$a-1.png; rsvg-convert -w 128 $a-16.svg -o $T/$a-2.png; rsvg-convert -w 16 $a-16.svg -o $T/$a-3.png; rsvg-convert -w 64 $a.svg -o $T/$a-4.png
   magick $T/$a-2.png $T/$a-4.png $T/$a-3.png -background '#ddd' -gravity center +smush 24 $T/$a-s.png
   magick $T/$a-1.png $T/$a-s.png -background '#ddd' -gravity center -smush 16 $T/$a.png) &
done; wait
magick $T/octopus.png $T/pelican.png $T/retriever.png -background '#ddd' +smush 20 -bordercolor '#ddd' -border 20 "$1"
rm -r "$T"
