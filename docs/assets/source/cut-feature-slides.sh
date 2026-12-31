#!/bin/sh
# Cuts the README's slides 7 to 12 out of the frames of feature-slides.html (24 a second, ten seconds a slide).
#   sh cut-feature-slides.sh <frames folder>
set -eu
cd "$(dirname "$0")"
for slide in 7 8 9 10 11 12; do
  ffmpeg -y -loglevel error -framerate 24 -start_number $(((slide - 7) * 240)) -t 9 -i "$1/f%05d.png" \
    -vf "fps=12,scale=960:-1:flags=lanczos,split[a][b];[a]palettegen=max_colors=112:stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=4:diff_mode=rectangle" \
    -loop -1 "../slides/slide-$slide.gif"
done
