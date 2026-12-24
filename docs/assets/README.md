# Images

- `logo.svg`: the logo (source); `logo.png` is it at 512 × 512.
- `banner.jpg`: the README's banner (2560 × 840).
- `social-preview.jpg`: GitHub's social preview (1280 × 640), set in the repository's Settings > General > Social
  preview.

The banner and the social preview are rendered from `source/banner.html` and `source/social-preview.html` (the logo
inlined, the text in M PLUS Rounded 1c, OFL, embedded) with a headless browser, at 2× and 1×. The character in both
is `source/character.png`, supplied by the repository owner.
- `how-sonoko-works.mp4` (1920 × 1080, 51 s) and `how-sonoko-works.gif` (960 × 540, 12 fps, shown in the README): the
  explainer animation.
- `slides/slide-1.gif` … `slide-6.gif` (960 × 540, 12 fps): its first six scenes, shown in the README below the
  animation, each with its text. Each plays once and holds its last frame.
- `source/explainer.html` is the animation itself: CSS animations on one timeline, in the banner's style.
  `source/render-explainer.js` pauses them and captures each frame with Playwright; ffmpeg encodes the frames.
  `source/build-explainer.py` writes `explainer.html` (edit the scenes there), with the full M PLUS Rounded 1c Latin
  set from `@fontsource/m-plus-rounded-1c` embedded; its docstring has the commands, including the slide cuts.
