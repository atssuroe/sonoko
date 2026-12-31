"""Builds docs/assets/source/feature-slides.html: six README slides that are not in the video, one scene after another.

It reuses explainer.html's fonts and styles, so build that first. Then, from this folder:

    python3 build-feature-slides.py
    node render-explainer.js feature-slides.html frames-features 24 60
    sh cut-feature-slides.sh frames-features

Each scene has ten seconds of the timeline; its slide is cut from the start to `LENGTH` seconds, before anything fades.
"""
import os
import re

HERE = os.path.dirname(os.path.abspath(__file__))
explainer = open(os.path.join(HERE, 'explainer.html')).read()
base = re.search(r'<style>(.*?)</style>', explainer, re.S).group(1)
# Only the shared rules: drop the explainer's own scene timings and keyframes for its elements.
base = '\n'.join(line for line in base.splitlines() if not re.match(r'(#s\d|@keyframes (mv|go|token|mvbad|mvdup))', line))
petals = re.search(r'<svg class="petals".*?</svg>', explainer, re.S).group(0).replace(' style="animation:drift 51s linear 0s both"', '')
# Not the petal behind the captions.
petals = re.sub(r'<path transform="translate\(\d{1,2} [^>]*/>', '', petals)

SLOT = 10
css = []
html = []
start = 0.0


def an(kind, delay, duration=0.6, ease='cubic-bezier(.2,.8,.2,1)', fill='both'):
    return f'{kind} {duration}s {ease} {start + delay:.2f}s {fill}'


def at(delay, kind='up', duration=0.6, extra=''):
    return f'style="animation:{an(kind, delay, duration)};{extra}"'


def move(name, points, delay, duration, ease='cubic-bezier(.65,0,.35,1)'):
    """Keyframes along `points` (x, y), and the animation that runs them."""
    steps = ''.join(f'{100 * i / (len(points) - 1):.1f}%{{transform:translate({x}px,{y}px)}}' for i, (x, y) in enumerate(points))
    css.append(f'@keyframes {name}{{{steps}}}')
    return an(name, delay, duration, ease)


def scene(number, title, body):
    global start
    css.append(f'#f{number}{{animation:show 0s {start:.2f}s both,hide 0s {start + SLOT - 0.01:.2f}s forwards}}')
    html.append(f'<section id="f{number}" class="scene"><h2 {at(0.15)}>{title}</h2>{body}</section>')
    start += SLOT


# ── 7: release times by audio ────────────────────────────────────────────────
def lane(top, cls, title, sub, events, delay):
    out = f'<div class="lane {cls}" style="top:{top}px;animation:{an("up", delay)}"><div class="lane-t">{title}</div><div class="lane-s">{sub}</div></div>'
    out += f'<div class="rail" style="top:{top + 47}px;animation:{an("grow", delay + .3, .8)}"></div>'
    for x, label, kind, when in events:
        out += f'<div class="mark {kind}" style="left:{x}px;top:{top + 34}px;animation:{an("pop", when, .4)}"><i></i><span>{label}</span></div>'
    return out


body = f'''
<div class="days" {at(0.5)}><span style="left:420px">Day 1</span><span style="left:950px">Weeks later</span></div>
{lane(236, 'ja', 'Japanese or any audio', 'Follows the subbed release', [(420, 'Airs in Japan', 'plain', 1.4), (590, 'Subbed release', 'go', 2.2)], 0.8)}
{lane(406, 'en', 'English audio', 'Follows the dub', [(420, 'Airs in Japan', 'off', 3.6), (590, 'Subbed release', 'off', 4.0), (950, 'Dub release', 'go', 5.4)], 3.0)}
<div class="got" style="left:660px;top:264px;animation:{an('pop', 2.8, .5)}">✓ Grabbed</div>
<div class="wait" style="left:640px;top:434px;animation:{an('fade', 4.4, .5)}">Not taken: no English audio</div>
<div class="got" style="left:1008px;top:434px;animation:{an('pop', 6.0, .5)}">✓ Grabbed</div>
<p class="note pinkless" {at(6.8)}>A late dub is still followed after the show has ended in Japan.</p>
'''
scene(7, 'The release that matches your audio', body)

# ── 8: how a torrent reaches Shoko ───────────────────────────────────────────
rows = [
    ('Hardlink', 'link', 'At once', 'Yes', 'One copy on disk', 'Same drive and mount'),
    ('Move and keep seeding', 'seedmove', 'At once', 'Yes', 'One copy on disk', 'Works across drives'),
    ('Move', 'move', 'At once', 'Stops', 'One copy on disk', 'Works across drives'),
    ('Seed, then move', 'late', 'After seeding', 'To its limits', 'One copy on disk', 'Works across drives'),
]
body = f'<div class="heads" {at(0.4)}><span style="left:350px">Downloads</span><span style="left:636px">Shoko</span><span style="left:792px">In Shoko</span><span style="left:946px">Seeding</span><span style="left:1090px">Needs</span></div>'
for i, (name, kind, when, seeds, _, needs) in enumerate(rows):
    top = 206 + i * 104
    d = 0.7 + i * 1.7
    body += f'<div class="way" style="top:{top}px;animation:{an("up", d)}"><b>{name}</b></div>'
    body += f'<div class="slot" style="left:350px;top:{top + 13}px;animation:{an("fade", d + .1)}"></div><div class="slot shoko" style="left:624px;top:{top + 13}px;animation:{an("fade", d + .1)}"></div>'
    y = top + 24
    if kind == 'link':
        body += f'<div class="film" style="left:374px;top:{y}px;animation:{an("pop", d + .3, .4)}"></div><div class="film" style="left:648px;top:{y}px;animation:{an("pop", d + .9, .4)}"></div><div class="tie" style="top:{y + 21}px;animation:{an("grow", d + .6, .5)}"></div>'
        pulse = [(374, d + 1.1)]
    elif kind == 'late':
        run = move(f'film{i}', [(0, 0), (274, 0)], d + 1.5, .6)
        body += f'<div class="film" style="left:374px;top:{y}px;animation:{an("pop", d + .3, .4)}, {run}"></div>'
        pulse = [(374, d + .6)]
    else:
        run = move(f'film{i}', [(0, 0), (274, 0)], d + .7, .6)
        body += f'<div class="film" style="left:374px;top:{y}px;animation:{an("pop", d + .3, .4)}, {run}"></div>'
        pulse = [(648, d + 1.4)] if kind == 'seedmove' else []
    for x, when_p in pulse:
        fade = f', {an("fadeOut", d + 1.4, .2, fill="forwards")}' if kind == 'late' else ''
        body += f'<div class="up" style="left:{x + 58}px;top:{y - 14}px;animation:{an("pop", when_p, .4)}{fade}">↑</div>'
    tone = 'good' if when == 'At once' else 'slow'
    tone2 = {'Yes': 'good', 'Stops': 'slow'}.get(seeds, 'mid')
    body += f'<div class="chip {tone}" style="left:780px;top:{top + 24}px;animation:{an("pop", d + 1.2, .4)}">{when}</div>'
    body += f'<div class="chip {tone2}" style="left:936px;top:{top + 24}px;animation:{an("pop", d + 1.35, .4)}">{seeds}</div>'
    body += f'<div class="needs" style="left:1090px;top:{top + 20}px;animation:{an("fade", d + 1.5, .4)}">{needs}</div>'
scene(8, 'Four ways a torrent reaches Shoko', body)

# ── 9: artwork ───────────────────────────────────────────────────────────────
sources = ['Shoko', 'MediUX', 'TMDB', 'fanart.tv', 'TheTVDB', 'Your own file']
body = f'<div class="col-h" style="left:64px;animation:{an("fade", .4)}">Pictures from</div>'
for i, name in enumerate(sources):
    body += f'<div class="src{" on" if name == "MediUX" else ""}" style="left:64px;top:{222 + i * 62}px;animation:{an("up", .5 + i * .12)}{", " + an("srcOn", 1.9, .4) if name == "MediUX" else ""}">{name}</div>'
body += f'''
<div class="arrow" style="left:290px;top:370px;animation:{an('fade', 2.2)}">→</div>
<div class="keep" style="left:352px;top:300px;animation:{an('up', 1.3)}"><b>Sonoko</b>Keeps your choice, and can undo it</div>
<div class="keep blue" style="left:352px;top:440px;animation:{an('up', 1.5)}"><b>Shoko</b>Stores it as the preferred picture</div>
<div class="arrow" style="left:648px;top:370px;animation:{an('fade', 2.8)}">→</div>
<div class="screen" {at(0.9)}><div class="screen-h">Jellyfin</div>'''
posters = [('Show', 'p1'), ('Season 1', 'p2'), ('Season 2', 'p3')]
for i, (name, cls) in enumerate(posters):
    body += f'<div class="poster" style="left:{26 + i * 160}px"><div class="art {cls}" style="animation:{an("fade", 3.1 + i * .25, .5)}"></div><span>{name}</span></div>'
body += f'''<div class="sweep" style="animation:{an('sweep', 4.9, 1.5, 'linear')}"></div></div>
<div class="scan" style="animation:{an('fade', 4.8, .3)}, {an('fadeOut', 6.4, .3, fill='forwards')}">Library scan…</div>
<div class="scan done" style="animation:{an('pop', 6.8, .4)}">✓ Still yours after the scan</div>
'''
scene(9, 'Artwork you choose, and keep', body)

# ── 10: collections ──────────────────────────────────────────────────────────
def tile(name, kind, cls, x, y, delay, extra=''):
    return f'<div class="tile" style="left:{x}px;top:{y}px;animation:{an("pop", delay, .5)}{extra}"><div class="art {cls}"></div><b>{name}</b><span>{kind}</span></div>'


body = f'''
<div class="panel" style="left:64px;width:470px;animation:{an('up', .5)}"><div class="card-h">One show, invented seasons</div>
{''.join(f'<div class="season" style="animation:{an("up", 1.0 + i * .3)}"><b>{a}</b>{b}</div>' for i, (a, b) in enumerate([('Season 1', 'Series'), ('Season 2', 'Sequel'), ('Season 3', 'A film')]))}
</div>
<div class="arrow" style="left:566px;top:370px;animation:{an('fade', 2.4)}">→</div>
<div class="panel gold" style="left:640px;width:576px;animation:{an('up', 2.4)}"><div class="card-h gold">A collection for the franchise</div></div>
{tile('Series', 'Show', 'p1', 672, 270, 3.0)}
{tile('Sequel', 'Show', 'p2', 854, 270, 3.4)}
{tile('Film', 'Movie', 'p3', 1036, 270, 3.8)}
<p class="note pinkless" {at(5.0)}>Each stays a show or movie of its own. Sonoko only changes collections it made.</p>
'''
scene(10, 'Each franchise, one collection in Jellyfin', body)

# ── 11: audit ────────────────────────────────────────────────────────────────
def member(name, x, y, delay, cls='', extra=''):
    return f'<div class="mem {cls}" style="left:{x}px;top:{y}px;animation:{an("pop", delay, .5)}{extra}">{name}</div>'


travel = move('auditmove', [(0, 0), (300, -60), (642, 0)], 5.2, 1.1)
body = f'''
<div class="panel" style="left:64px;width:510px;animation:{an('up', .4)}"><div class="card-h">Franchise A</div></div>
<div class="panel" style="left:706px;width:510px;animation:{an('up', .6)}"><div class="card-h">Franchise B</div></div>
{member('Series', 100, 270, 1.0)}{member('Sequel', 330, 270, 1.15)}
{member('Series', 742, 270, 1.3)}{member('Feature film', 972, 270, 1.45)}
{member('Side story', 100, 356, 1.6, 'odd', ', ' + an('flag', 2.8, .4) + ', ' + travel + ', ' + an('calm', 6.3, .4, fill='forwards'))}
<div class="why2" style="animation:{an('up', 3.2)}, {an('fadeOut', 5.0, .3, fill='forwards')}"><b>Out of place</b>AniDB lists it as a side story of Franchise B</div>
<div class="btns" style="animation:{an('up', 3.8)}, {an('fadeOut', 5.0, .3, fill='forwards')}"><span class="btn main">Move</span><span class="btn">Keep Here</span></div>
<p class="note pinkless" {at(6.7)}>Nothing moves until you say so, and files are never touched.</p>
'''
scene(11, 'Franchise Audit: is everything in its place?', body)

# ── 12: timings ──────────────────────────────────────────────────────────────
steps = [('Published', 15, 'c1'), ('Found and grabbed', 6, 'c2'), ('Downloaded', 8, 'c3'), ('Handed to Shoko', 1, 'c4'), ('Identified by Shoko', 12, 'c5')]
total = sum(minutes for _, minutes, _ in steps)
x = 64.0
bar = legend = ''
for i, (name, minutes, cls) in enumerate(steps):
    width = 1152 * minutes / total
    bar += f'<div class="seg {cls}" style="left:{x:.1f}px;width:{width - 4:.1f}px;animation:{an("grow", 1.2 + i * .7, .7, "ease-out")}"></div>'
    legend += f'<div class="step" style="left:{64 + i * 232}px;animation:{an("up", 1.3 + i * .7)}"><i class="{cls}"></i><b>{minutes} min</b>{name}</div>'
    x += width
body = f'''
<div class="ends" {at(0.5)}><span>Episode released</span><span style="right:0">Ready in Shoko</span></div>
{bar}{legend}
<div class="total" style="animation:{an('pop', 5.4, .5)}"><b>{total} min</b> from release to identified</div>
<p class="note pinkless" {at(6.2)}>Example figures. Yours are on Activity &gt; Timings, with the settings that add a wait.</p>
'''
scene(12, 'See where the time goes', body)

style = '''
@keyframes show{from{opacity:0}to{opacity:1}}
@keyframes hide{to{opacity:0;visibility:hidden}}
@keyframes grow{from{transform:scaleX(0)}to{transform:scaleX(1)}}
@keyframes srcOn{to{background:rgba(244,195,79,.2);border-color:#f4c34f;color:#ffe9ad}}
@keyframes sweep{from{transform:translateX(-120px);opacity:1}99%{opacity:1}to{transform:translateX(520px);opacity:0}}
@keyframes calm{to{border-color:#79cdf2;background:#33547d;box-shadow:none}}
@keyframes flag{to{border-color:#ff7a90;background:#5b3150;box-shadow:0 0 0 3px rgba(255,122,144,.4)}}
.pinkless{color:#dcd8f5}
.days span{position:absolute;top:176px;font-size:18px;color:#b8bdd6}
.lane{position:absolute;left:64px;width:1152px;height:100px;box-sizing:border-box;border-radius:20px;border:2px solid var(--c);background:rgba(255,255,255,.05);padding:22px 24px}
.lane.ja{--c:#79cdf2}.lane.en{--c:#f4c34f}
.lane-t{font-size:23px;font-weight:800;color:var(--c)}.lane-s{font-size:17px;color:#b8bdd6;margin-top:3px}
.rail{position:absolute;left:400px;width:780px;height:4px;border-radius:2px;background:rgba(184,189,214,.35);transform-origin:left}
.mark{position:absolute;width:0}.mark i{position:absolute;left:0;top:0;width:30px;height:30px;border-radius:50%;box-sizing:border-box;border:4px solid #b8bdd6;background:#262c4d}
.mark span{position:absolute;top:70px;left:15px;transform:translateX(-50%);white-space:nowrap;font-size:17px;color:#dcd8f5}
.mark.go i{border-color:#f4c34f;background:#f4c34f;box-shadow:0 0 22px rgba(244,195,79,.7)}
.mark.off i{border-color:#6d7298}.mark.off span{color:#8a8fb0}
.mark:nth-of-type(odd) span{}
.got{position:absolute;padding:8px 16px;border-radius:12px;font-size:19px;font-weight:800;background:#2f4a72;color:#8fd8f8;border:2px solid #79cdf2;z-index:2}
.wait{position:absolute;padding:8px 16px;border-radius:12px;font-size:18px;background:#33385a;color:#b8bdd6;border:2px dashed #6d7298;z-index:2}
.heads span{position:absolute;top:172px;font-size:18px;color:#b8bdd6}
.way{position:absolute;left:64px;width:1152px;height:90px;box-sizing:border-box;border-radius:18px;background:rgba(255,255,255,.06);border:2px solid rgba(184,189,214,.3);display:flex;align-items:center;padding-left:24px;font-size:22px}
.way b{width:240px;line-height:1.2}
.slot{position:absolute;width:112px;height:64px;box-sizing:border-box;border-radius:14px;border:2px dashed #b8bdd6}
.slot.shoko{border-color:#79cdf2}
.film{position:absolute;width:64px;height:42px;border-radius:9px;background:linear-gradient(135deg,#f7a8c4,#f4c34f);box-shadow:0 6px 18px rgba(0,0,0,.35);z-index:1}
.film::after{content:"";position:absolute;left:25px;top:12px;border-left:16px solid #2b2000;border-top:9px solid transparent;border-bottom:9px solid transparent}
.tie{position:absolute;left:440px;width:206px;border-top:3px dashed #f4c34f;transform-origin:left}
.up{position:absolute;width:26px;height:26px;border-radius:50%;background:#79cdf2;color:#12203a;font-weight:800;font-size:18px;display:flex;align-items:center;justify-content:center;z-index:2}
.chip{position:absolute;padding:6px 12px;border-radius:10px;font-size:17px;font-weight:800;white-space:nowrap;border:2px solid var(--c);color:var(--c)}
.chip.good{--c:#79cdf2;background:rgba(121,205,242,.16)}.chip.mid{--c:#f4c34f;background:rgba(244,195,79,.14)}.chip.slow{--c:#f7a8c4;background:rgba(247,168,196,.14)}
.needs{position:absolute;width:112px;font-size:16px;line-height:1.3;color:#dcd8f5}
.col-h{position:absolute;top:178px;font-size:20px;color:#b8bdd6}
.src{position:absolute;width:206px;height:50px;box-sizing:border-box;border-radius:14px;border:2px solid rgba(184,189,214,.4);background:rgba(255,255,255,.06);display:flex;align-items:center;padding-left:18px;font-size:20px;font-weight:800}
.arrow{position:absolute;font-size:44px;color:#f7a8c4}
.keep{position:absolute;width:276px;height:112px;box-sizing:border-box;border-radius:18px;border:2px solid #f7a8c4;background:rgba(247,168,196,.09);padding:16px 20px;font-size:17px;line-height:1.35;color:#ece9fb}
.keep b{display:block;font-size:23px;color:#f7a8c4;margin-bottom:4px}.keep.blue{border-color:#79cdf2;background:rgba(121,205,242,.09)}.keep.blue b{color:#79cdf2}
.screen{position:absolute;left:712px;top:200px;width:504px;height:340px;box-sizing:border-box;border-radius:20px;border:2px solid rgba(184,189,214,.4);background:#1b2040;overflow:hidden}
.screen-h{position:absolute;left:26px;top:18px;font-size:20px;font-weight:800;color:#dcd8f5}
.poster{position:absolute;top:62px;width:140px;height:210px;border-radius:12px;background:#33385a}
.poster .art{width:100%;height:100%;border-radius:12px}.poster span{position:absolute;top:222px;left:0;font-size:17px;color:#dcd8f5}
.art.p1{background:radial-gradient(circle at 70% 28%,#fff6d6 0 14%,transparent 15%),linear-gradient(160deg,#f7a8c4,#7a5bb5 70%,#2b2450)}
.art.p2{background:radial-gradient(circle at 30% 34%,#ffe08a 0 12%,transparent 13%),linear-gradient(200deg,#79cdf2,#2f6fa8 65%,#142647)}
.art.p3{background:linear-gradient(135deg,transparent 48%,rgba(255,246,214,.85) 49% 52%,transparent 53%),linear-gradient(170deg,#f4c34f,#c9603f 70%,#3a1d2f)}
.sweep{position:absolute;top:0;bottom:0;left:0;width:90px;background:linear-gradient(90deg,transparent,rgba(121,205,242,.45),transparent);opacity:0}
.scan{position:absolute;left:712px;width:504px;top:562px;text-align:center;font-size:21px;color:#b8bdd6}.scan.done{color:#79cdf2;font-weight:800}
.panel{position:absolute;top:186px;height:330px;box-sizing:border-box;border-radius:22px;border:2px solid rgba(184,189,214,.35);background:rgba(255,255,255,.06);padding:24px 32px}
.panel.gold{border-color:rgba(244,195,79,.7);background:rgba(244,195,79,.07)}
.season{display:flex;align-items:center;gap:20px;height:58px;margin-bottom:14px;border-radius:14px;background:rgba(184,189,214,.14);padding:0 20px;font-size:20px;color:#dcd8f5}.season b{width:110px}
.tile{position:absolute;width:148px}.tile .art{width:148px;height:166px;border-radius:14px}
.tile b{display:block;font-size:20px;margin-top:8px}.tile span{font-size:16px;color:#f4c34f}
.mem{position:absolute;width:206px;height:66px;box-sizing:border-box;border-radius:16px;border:2px solid #f7a8c4;background:#4a4166;display:flex;align-items:center;justify-content:center;font-size:21px;font-weight:800;z-index:1}
.why2{position:absolute;left:330px;top:352px;width:230px;font-size:17px;line-height:1.35;color:#ff9aaa}.why2 b{display:block;font-size:19px}
.btns{position:absolute;left:100px;top:446px;display:flex;gap:12px}
.btn{border-radius:12px;border:2px solid #b8bdd6;padding:8px 18px;font-size:18px;font-weight:800;color:#dcd8f5}.btn.main{background:#f4c34f;border-color:#f4c34f;color:#2b2000}
.ends span{position:absolute;top:0}.ends{position:absolute;left:64px;right:64px;top:196px;font-size:20px;color:#b8bdd6}
.seg{position:absolute;top:238px;height:84px;border-radius:12px;transform-origin:left}
.c1{background:#79cdf2}.c2{background:#f7a8c4}.c3{background:#f4c34f}.c4{background:#dcd8f5}.c5{background:#9d86e0}
.step{position:absolute;top:356px;width:214px;font-size:19px;line-height:1.35;color:#dcd8f5}.step b{display:block;font-size:27px;color:#fff}
.step i{display:block;width:44px;height:8px;border-radius:4px;margin-bottom:12px}
.total{position:absolute;left:0;right:0;top:500px;text-align:center;font-size:27px;color:#dcd8f5}.total b{color:#f4c34f;font-size:38px}
'''
page = f'''<!doctype html><html><head><meta charset="utf-8"><title>What Sonoko does, slide by slide</title><style>
{base}
{style}
{chr(10).join(css)}
</style></head><body>
{petals}
{chr(10).join(html)}
</body></html>
'''
open(os.path.join(HERE, 'feature-slides.html'), 'w').write(page)
print('wrote', len(page), 'bytes')
