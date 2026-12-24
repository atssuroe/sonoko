# Images

- `logo.svg`: the logo: the navy badge with its rays, pink ring, sparkle, dot and petal, around the character's face
  (`source/logo-face.png`, supplied by the repository owner, embedded in the SVG; its closed eyes are filled black and
  the other enclosed gaps in the face white). `logo.png` is it at 512 × 512. The app's copy is
  `ui/frontend/src/Content/Images/logo.svg`, and its favicons, touch and tile icons in `Content/Images/Icons` are
  rendered from it (the 70 px and smaller ones scaled down from `logo.png`).
- `banner.jpg`: the README's banner (2560 × 840).
- `social-preview.jpg`: GitHub's social preview (1280 × 640), set in the repository's Settings > General > Social
  preview.

The banner and the social preview are rendered from `source/banner.html` and `source/social-preview.html` (the logo
from `logo.svg`, the text in M PLUS Rounded 1c, OFL, embedded) with a headless browser, at 2× and 1×. The character in both
is `source/character.png`, supplied by the repository owner.
- `how-sonoko-works.mp4` (1920 × 1080, 51 s): the explainer animation. The README plays a copy uploaded through
  GitHub's editor (a `user-attachments` link, the only kind GitHub plays inline); upload a new copy the same way when
  the video changes.
- `slides/slide-1.gif` … `slide-6.gif` (960 × 540, 12 fps): shown in the README below the video, each with its text.
  Each plays once and holds its last frame. Slides 1-4 and 6 are scenes two to six of the animation; slide 5, audio
  language preferences, is not in the video: it is built by `source/build-language-slide.py` (into
  `source/language-slide.html`, with the explainer's styles) and rendered the same way.
- `source/explainer.html` is the animation itself: CSS animations on one timeline, in the banner's style.
  `source/render-explainer.js` pauses them and captures each frame with Playwright; ffmpeg encodes the frames.
  `source/build-explainer.py` writes `explainer.html` (edit the scenes there), with the full M PLUS Rounded 1c Latin
  set from `@fontsource/m-plus-rounded-1c` embedded; its docstring has the commands, including the slide cuts.
