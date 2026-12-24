"""Builds docs/assets/source/language-slide.html: the README's "Audio language preferences" slide (not in the video).

It reuses explainer.html's fonts and styles, so build that first. Then, from this folder:

    python3 build-language-slide.py
    node render-explainer.js language-slide.html frames-language 30 8.4
    ffmpeg -framerate 30 -t 8.4 -i frames-language/f%05d.png \\
      -vf "fps=12,scale=960:-1:flags=lanczos,split[a][b];[a]palettegen=max_colors=112:stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=4:diff_mode=rectangle" \\
      -loop -1 ../slides/slide-5.gif
"""
import os
import re

HERE = os.path.dirname(os.path.abspath(__file__))
explainer = open(os.path.join(HERE, 'explainer.html')).read()
base = re.search(r'<style>(.*?)</style>', explainer, re.S).group(1)
# Only the shared rules: drop the explainer's own scene timings and keyframes for its elements.
base = '\n'.join(line for line in base.splitlines() if not re.match(r'(#s\d|@keyframes (mv|go|token|mvbad|mvdup))', line))
petals = re.search(r'<svg class="petals".*?</svg>', explainer, re.S).group(0).replace(' style="animation:drift 51s linear 0s both"', '')


def at(delay, kind='up', duration=0.6):
    return f'style="animation:{kind} {duration}s cubic-bezier(.2,.8,.2,1) {delay:.2f}s both"'


rules = [
    ('any', 'Any audio', 'No preference'),
    ('english', 'English audio required', 'A dub or dual audio'),
    ('japanese', 'Japanese audio', 'English-only dubs refused'),
]
cards = ''
for i, (key, title, sub) in enumerate(rules):
    selected = key == 'english'
    extra = ', pick .5s ease-out 1.7s both' if selected else ''
    badge = f'<span class="chosen" {at(1.9, "pop", 0.4)}>Selected</span>' if selected else ''
    cards += (
        f'<div class="rule{" sel" if selected else ""}" style="left:{64 + i * 392}px;animation:up .6s cubic-bezier(.2,.8,.2,1) {0.5 + i * 0.2:.2f}s both{extra}">'
        f'<span class="radio"></span><div><div class="rule-t">{title}</div><div class="rule-s">{sub}</div></div>{badge}</div>'
    )

releases = [
    ('[Group A] Title - 05 [Dual Audio] [1080p]', 'ok', 'Accepted', 'dual-audio tag in the name'),
    ('[Dub Group] Title - 05 [1080p]', 'ok', 'Accepted', 'known dub group'),
    ('[Group B] Title - 05 [1080p]', 'bad', 'Rejected', 'audio tracks: Japanese only'),
]
rows = ''
for i, (name, state, verdict, why) in enumerate(releases):
    rows += (
        f'<div class="rel" style="top:{432 + i * 64}px;animation:up .5s cubic-bezier(.2,.8,.2,1) {2.8 + i * 0.45:.2f}s both">'
        f'<span class="rname">{name}</span>'
        f'<span class="verdict {state}" {at(4.4 + i * 0.6, "pop", 0.4)}>{"✓" if state == "ok" else "✕"} {verdict}<em>{why}</em></span></div>'
    )

style = r'''
@keyframes pick{from{box-shadow:none}to{box-shadow:0 0 0 3px #f4c34f,0 0 34px rgba(244,195,79,.55);background:rgba(244,195,79,.14);border-color:#f4c34f}}
@keyframes dotOn{from{background:transparent}to{background:#f4c34f;box-shadow:inset 0 0 0 4px #262c4d}}
.scene{opacity:1}
.rule{position:absolute;top:176px;width:360px;height:104px;box-sizing:border-box;border-radius:20px;border:2px solid rgba(247,168,196,.6);background:rgba(255,255,255,.06);display:flex;align-items:center;gap:16px;padding:0 22px}
.radio{width:26px;height:26px;border-radius:50%;border:3px solid #f7a8c4;box-sizing:border-box;flex:none}
.rule.sel .radio{border-color:#f4c34f;animation:dotOn .4s ease-out 1.7s both}
.rule-t{font-size:23px;font-weight:800}
.rule-s{font-size:17px;color:#b8bdd6;margin-top:4px}
.chosen{position:absolute;right:14px;top:-14px;background:#f4c34f;color:#2b2000;font-size:15px;font-weight:800;border-radius:10px;padding:3px 10px}
.scope{position:absolute;left:64px;top:300px;font-size:20px;color:#dcd8f5}
.scope b{color:#f4c34f;font-weight:800}
.panel-h{position:absolute;left:64px;top:384px;font-size:21px;font-weight:800;color:#b8bdd6;letter-spacing:.5px}
.rel{position:absolute;left:64px;width:1152px;height:52px;box-sizing:border-box;border-radius:14px;background:rgba(255,255,255,.07);border:2px solid rgba(184,189,214,.3);display:flex;align-items:center;justify-content:space-between;padding:0 10px 0 18px}
.rname{font-size:19px;font-family:MR,monospace;color:#ece9fb}
.verdict{border-radius:10px;padding:5px 12px;font-size:17px;font-weight:800}
.verdict em{font-style:normal;font-weight:500;margin-left:10px;opacity:.85}
.verdict.ok{background:rgba(121,205,242,.2);color:#79cdf2;border:2px solid #79cdf2}
.verdict.bad{background:rgba(255,122,144,.18);color:#ff9aaa;border:2px solid #ff9aaa}
.evidence{position:absolute;left:64px;bottom:40px;font-size:18px;color:#b8bdd6}
.evidence b{color:#f7a8c4;font-weight:800}
'''

page = f'''<!doctype html><html><head><meta charset="utf-8"><title>Audio language preferences</title><style>
{base}
{style}
</style></head><body>
{petals}
<section class="scene">
<h2 {at(0.2)}>Audio language preferences</h2>
{cards}
<div class="scope" {at(2.2)}>Set once for the <b>whole library</b>, or for a <b>single franchise</b> in its Edit window.</div>
<div class="panel-h" {at(2.6)}>Each release is checked against the rule before it is grabbed</div>
{rows}
<div class="evidence" {at(6.6)}><b>Evidence used:</b> dub terms · dual-audio tags · known dub groups · audio tracks read from Anime Tosho · groups learned from your files</div>
</section>
</body></html>
'''
open(os.path.join(HERE, 'language-slide.html'), 'w').write(page)
print('wrote', len(page), 'bytes')
