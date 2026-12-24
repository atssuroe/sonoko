"""Builds docs/assets/source/explainer.html: the "How Sonoko works" animation, 1280x720, 51 s.

    python3 build-explainer.py <@fontsource/m-plus-rounded-1c/files folder>
    node render-explainer.js explainer.html frames 30
    ffmpeg -framerate 30 -i frames/f%05d.png -c:v libx264 -crf 20 -pix_fmt yuv420p -movflags +faststart ../how-sonoko-works.mp4

The README's slides are the scenes, each cut from its start to just before its fade-out (seconds: 0-4.5, 5.2-10.7,
11.4-17.9, 18.6-26.7, 27.4-37.7, 38.4-44.7, 45.4-50.3), played once:

    ffmpeg -framerate 30 -start_number <start*30> -t <length> -i frames/f%05d.png \
      -vf "fps=12,scale=960:-1:flags=lanczos,split[a][b];[a]palettegen=max_colors=112:stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=4:diff_mode=rectangle" \
      -loop -1 ../slides/slide-<n>.gif

Every animation is a CSS animation with an absolute delay on one timeline; the renderer pauses them all and sets
each frame's time, so the output is exact frame by frame.
"""
import base64
import os
import re
import sys

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')
FONTS = sys.argv[1]  # the @fontsource files folder

def b64(path):
    return base64.b64encode(open(path, 'rb').read()).decode()

banner = open(f'{ROOT}/source/banner.html').read()
jp_fonts = re.findall(r'@font-face\{[^}]*\}', banner)
jp_fonts = [f.replace('font-family:MR', 'font-family:MRJ') for f in jp_fonts]
latin = [
    f"@font-face{{font-family:MR;font-weight:{w};src:url(data:font/woff2;base64,{b64(f'{FONTS}/m-plus-rounded-1c-latin-{w}-normal.woff2')}) format('woff2')}}"
    for w in (500, 800)
]
logo = open(f'{ROOT}/logo.svg').read()
logo = re.sub(r'<title>.*?</title>', '', logo)
logo = logo.replace('width="512" height="512"', 'width="100%" height="100%"')

def logo_svg(prefix):
    # Unique gradient ids per copy.
    text = logo
    for gid in ('bg', 'gold', 'badge'):
        text = text.replace(f'id="{gid}"', f'id="{prefix}{gid}"').replace(f'url(#{gid})', f'url(#{prefix}{gid})')
    return text

BLUE, BLUE_D = '#79cdf2', '#2f86b5'
PINK, GOLD, GREY = '#f7a8c4', '#f4c34f', '#b8bdd6'

css = []
html = []

def scene(name, start, end, body):
    css.append(f'#{name}{{animation:sceneIn .6s {start}s both, sceneOut .6s {end - 0.6:.2f}s forwards}}')
    html.append(f'<section id="{name}" class="scene">{body}</section>')

def at(delay, kind='up', duration=0.6):
    return f'style="animation:{kind} {duration}s cubic-bezier(.2,.8,.2,1) {delay:.2f}s both"'

# ── Scene 1: title ───────────────────────────────────────────────────────────
s1 = f'''
<div class="logo big" {at(0.3, 'pop', 0.9)}>{logo_svg('a')}</div>
<div class="title-block">
  <h1 {at(0.9)}>Sonoko<small>ソノコ</small></h1>
  <p class="lead" {at(1.4)}>Automated acquisition for anime<br>libraries managed by <em class="shoko">Shoko Server</em></p>
  <p class="kicker" {at(2.0)}>AniDB franchises · Sonarr's interface</p>
</div>
<img class="girl" src="character.png" alt="" {at(1.2, 'slideLeft', 1.0)}>
'''
scene('s1', 0, 5.2, s1)

# ── Scene 2: why seasons fail ────────────────────────────────────────────────
rows = [
    ('Season 2', 'A sequel released under its own title'),
    ('Specials', 'A feature film released between seasons'),
    ('Season 3', 'A recap and a side story, not a new season'),
]
row_html = ''.join(
    f'''<div class="row" {at(6.0 + i * 0.5)}><span class="pill grey">{a}</span><span class="strike" {at(7.6 + i * 0.35, 'strike', 0.5)}></span><span class="why">{b}</span></div>'''
    for i, (a, b) in enumerate(rows)
)
s2 = f'''
<h2 {at(5.4)}>Television seasons misrepresent anime</h2>
<div class="cols2">
  <div class="card" {at(5.8)}><div class="card-h">Season-based listing</div>{row_html}</div>
  <div class="card accent" {at(8.8)}>
    <div class="card-h gold">AniDB relation data</div>
    <p class="body">Every title is linked to the others as a <b>sequel</b>, <b>prequel</b>, <b>side story</b>, <b>summary</b> or <b>full story</b>.</p>
    <p class="body">Sonoko uses these links, not season numbers, to decide what belongs together.</p>
  </div>
</div>
'''
scene('s2', 5.2, 11.4, s2)

# ── Scene 3: graph to franchise ──────────────────────────────────────────────
# Graph positions (centre x, y) then timeline positions.
nodes = [
    ('n1', 'Series', 'TV', (360, 330), (215, 400)),
    ('n2', 'Sequel', 'TV', (640, 250), (495, 400)),
    ('n3', 'Feature film', 'Movie', (900, 340), (775, 400)),
    ('n4', 'Side story', 'OVA', (640, 470), (1055, 400)),
]
node_html = ''
for nid, label, kind, (gx, gy), (tx, ty) in nodes:
    css.append(
        f'@keyframes mv{nid}{{0%,100%{{transform:translate({gx - 110}px,{gy - 42}px)}}}}'
        f'@keyframes go{nid}{{from{{transform:translate({gx - 110}px,{gy - 42}px)}}to{{transform:translate({tx - 110}px,{ty - 42}px)}}}}'
    )
    i = int(nid[1])
    node_html += (
        f'<div class="node" style="animation:pop .6s cubic-bezier(.2,.8,.2,1) {11.8 + i * 0.3:.2f}s both, '
        f'go{nid} 1.1s cubic-bezier(.65,0,.35,1) 15.0s both"><b>{kind}</b>{label}</div>'
    )
edges = [((360, 330), (640, 250), 'sequel', (486, 324)), ((640, 250), (900, 340), 'sequel', (762, 280)), ((640, 250), (640, 470), 'side story', (654, 372))]
edge_svg = ''
for k, ((x1, y1), (x2, y2), lab, (lx, ly)) in enumerate(edges):
    edge_svg += (
        f'<line x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}" class="edge" pathLength="1" '
        f'style="animation:draw .7s ease-out {13.0 + k * 0.35:.2f}s both"/>'
        f'<text x="{lx}" y="{ly}" class="elab" style="animation:fade .5s {13.3 + k * 0.35:.2f}s both">{lab}</text>'
    )
s3 = f'''
<h2 {at(11.6)}>Related titles become one franchise</h2>
<svg class="graph" viewBox="0 0 1280 720" style="animation:fadeOut .5s 14.7s forwards">
  {edge_svg}
  <line x1="900" y1="340" x2="1120" y2="230" class="edge cut" pathLength="1" style="animation:draw .7s ease-out 14.0s both"/>
</svg>
<div class="node ghost" style="left:1010px;top:190px;animation:pop .5s 13.9s both, fadeOut .4s 14.6s forwards"><b>Unrelated</b>Shared setting only</div>
<div class="excluded" style="animation:fade .4s 14.2s both, fadeOut .4s 14.6s forwards">Loosely related titles are excluded</div>
{node_html}
<div class="arrows" style="animation:fade .5s 16.1s both">{''.join(f'<span style="left:{x}px">→</span>' for x in (355, 635, 915))}</div>
<p class="caption" {at(16.3)}>Ordered by release date, with no invented season numbers</p>
'''
scene('s3', 11.4, 18.6, s3)

# ── Scene 4: responsibilities ────────────────────────────────────────────────
def col(cls, title, sub, items, start):
    lis = ''.join(f'<li {at(start + 0.5 + i * 0.35)}>{item}</li>' for i, item in enumerate(items))
    return f'<div class="role {cls}" {at(start)}><div class="role-h"><span class="dot"></span>{title}</div><div class="role-sub">{sub}</div><ul>{lis}</ul></div>'

s4 = f'''
<h2 {at(18.8)}>A clear division of responsibility</h2>
<div class="roles">
  {col('shoko', 'Shoko Server', 'Knows your files', ['Hashes and identifies every file', 'Organises the library', 'Holds anime metadata and media info'], 19.3)}
  {col('plugin', 'Sonoko plugin', 'Runs inside Shoko', ['Retrieves franchise relations from AniDB', 'Skips loosely related titles'], 20.6)}
  {col('sonoko', 'Sonoko', 'Finds what is missing', ['Tracks monitored and missing episodes', 'Searches indexers and selects releases', 'Sends downloads and hands files to Shoko', 'Verifies audio and reviews duplicates'], 21.9)}
</div>
<div class="others" {at(24.2)}><span class="dot grey"></span>Connected services: Prowlarr · Anime Tosho · qBittorrent · SABnzbd · AniDB</div>
'''
scene('s4', 18.6, 27.4, s4)

# ── Scene 5: the pipeline ────────────────────────────────────────────────────
stations = [
    ('sonoko', 'Sonoko', 'Missing episode detected', 'Monitored, not in the library'),
    ('other', 'Indexers', 'Releases found', 'Prowlarr · Anime Tosho'),
    ('sonoko', 'Sonoko', 'Best release selected', 'Quality · formats · audio'),
    ('other', 'Download client', 'Downloaded', 'qBittorrent · SABnzbd'),
    ('shoko', 'Shoko', 'Identified and filed', 'File hash · AniDB match'),
    ('sonoko', 'Sonoko', 'Episode complete', 'Status and history updated'),
]
W, GAP, X0, Y = 180, 24, 52, 270
st_html = ''
t0 = 28.2
step = 1.35
for i, (cls, owner, label, sub) in enumerate(stations):
    x = X0 + i * (W + GAP)
    arrive = t0 + 0.8 + i * step
    st_html += (
        f'<div class="station {cls}" style="left:{x}px;top:{Y}px;animation:up .6s cubic-bezier(.2,.8,.2,1) {27.8 + i * 0.12:.2f}s both, '
        f'lit .5s ease-out {arrive:.2f}s both"><div class="owner">{owner}</div><div class="slabel">{label}</div><div class="ssub">{sub}</div></div>'
    )
    if i < len(stations) - 1:
        st_html += f'<div class="link" style="left:{x + W + 2}px;top:{Y + 62}px;animation:fade .4s {27.9 + i * 0.12:.2f}s both"></div>'
handoff_x = X0 + 4 * (W + GAP) - GAP / 2
st_html += f'<div class="handoff" style="left:{handoff_x - 90}px;top:{Y + 186}px;animation:fade .4s {t0 + 0.8 + 3.6 * step:.2f}s both">Hand-off to Shoko\'s drop folder</div>'
# The travelling token.
frames = []
for i in range(len(stations)):
    cx = X0 + i * (W + GAP) + W / 2
    frames.append(cx)
kf = []
n = len(frames)
total = step * (n - 1)
for i, cx in enumerate(frames):
    pct_arrive = (i * step) / total * 100
    kf.append(f'{pct_arrive:.2f}%{{transform:translate({cx - 14:.0f}px,{Y - 46}px)}}')
css.append('@keyframes token{' + ''.join(kf) + '}')
st_html += f'<div class="token" style="animation:fade .3s {t0 + 0.6:.2f}s both, token {total:.2f}s cubic-bezier(.45,0,.55,1) {t0 + 0.8:.2f}s both"></div>'
legend = ''.join(f'<span><i class="dot {c}"></i>{t}</span>' for c, t in [('shoko', 'Shoko'), ('sonoko', 'Sonoko'), ('grey', 'Connected service')])
s5 = f'''
<h2 {at(27.6)}>From missing episode to complete</h2>
{st_html}
<div class="legend" {at(28.4)}>{legend}</div>
'''
scene('s5', 27.4, 38.4, s5)

# ── Scene 6: library maintenance ─────────────────────────────────────────────
files = [
    ('Series · Episode 01', 'EN · JA', 'ok', None),
    ('Series · Episode 02', 'JA only', 'bad', 'Audio rule: English'),
    ('Series · Episode 03', 'EN · JA', 'ok', None),
    ('Series · Episode 03', 'Lower quality copy', 'dup', 'Duplicate'),
]
fl = ''
for i, (name, tracks, state, flag) in enumerate(files):
    y = 230 + i * 78
    move = ''
    if state == 'bad':
        css.append(f'@keyframes mvbad{{from{{transform:translate(0,0)}}to{{transform:translate(696px,{-y + 301}px) scale(.8)}}}}')
        move = ', mvbad 1.0s cubic-bezier(.65,0,.35,1) 42.4s both'
    if state == 'dup':
        css.append(f'@keyframes mvdup{{from{{transform:translate(0,0)}}to{{transform:translate(696px,{-y + 489}px) scale(.8)}}}}')
        move = ', mvdup 1.0s cubic-bezier(.65,0,.35,1) 42.9s both'
    badge = ''
    if flag:
        badge = f'<span class="flag {state}" style="animation:pop .4s {40.6 + i * 0.3:.2f}s both">{flag}</span>'
    check = f'<span class="tick {state}" style="animation:pop .4s {40.2 + i * 0.3:.2f}s both">{"✓" if state == "ok" else "!"}</span>'
    fl += f'<div class="file" style="top:{y}px;animation:up .5s cubic-bezier(.2,.8,.2,1) {39.2 + i * 0.2:.2f}s both{move}">{check}<span class="fname">{name}</span><span class="tracks">{tracks}</span>{badge}</div>'
s6 = f'''
<h2 {at(38.6)}>Library maintenance</h2>
<div class="libhead" {at(38.9)}>Library · audio read from Shoko's media info</div>
{fl}
<div class="bin" style="top:215px;animation:up .5s 41.6s both"><div class="bin-h">/wronglanguage</div><div class="bin-s">Moved for review</div></div>
<div class="bin dup" style="top:403px;animation:up .5s 41.8s both"><div class="bin-h">/duplicates</div><div class="bin-s">Moved for review</div></div>
<p class="note" {at(43.7)}>Hardlinked torrents are unlinked instead; the download client keeps its copy.</p>
'''
scene('s6', 38.4, 45.4, s6)

# ── Scene 7: outro ───────────────────────────────────────────────────────────
s7 = f'''
<div class="logo big" {at(45.7, 'pop', 0.9)}>{logo_svg('b')}</div>
<div class="title-block">
  <h1 {at(46.1)}>Sonoko<small>ソノコ</small></h1>
  <p class="lead" {at(46.5)}>Self-hosted · Docker (amd64, arm64)<br>Open source under GPL-3.0</p>
  <p class="url" {at(47.0)}>github.com/atssuroe/sonoko</p>
</div>
<img class="girl" src="character.png" alt="" {at(46.3, 'slideLeft', 1.0)}>
'''
scene('s7', 45.4, 51.0, s7)

style = r'''
html,body{margin:0;width:1280px;height:720px;overflow:hidden;background:#171b33}
body{font-family:MR,MRJ,sans-serif;color:#f4f1ff;background:radial-gradient(ellipse at 30% 40%,#3d4678 0%,#262c4d 48%,#171b33 100%);position:relative}
.petals{position:absolute;inset:0;pointer-events:none}
.scene{position:absolute;inset:0;opacity:0}
@keyframes sceneIn{from{opacity:0}to{opacity:1}}
@keyframes sceneOut{from{opacity:1}to{opacity:0}}
@keyframes up{from{opacity:0;transform:translateY(26px)}to{opacity:1;transform:none}}
@keyframes pop{from{opacity:0;transform:scale(.6)}to{opacity:1}}
@keyframes fade{from{opacity:0}to{opacity:1}}
@keyframes fadeOut{from{opacity:1}to{opacity:0}}
@keyframes slideLeft{from{opacity:0;transform:translateX(120px)}to{opacity:1;transform:none}}
@keyframes strike{from{transform:scaleX(0)}to{transform:scaleX(1)}}
@keyframes draw{from{stroke-dashoffset:1}to{stroke-dashoffset:0}}
@keyframes lit{from{box-shadow:0 0 0 rgba(0,0,0,0)}to{box-shadow:0 0 0 3px var(--c),0 0 34px var(--c);background:rgba(255,255,255,.16)}}
@keyframes drift{from{transform:translateY(0)}to{transform:translateY(-40px)}}
h1{margin:0;font-weight:800;font-size:88px;line-height:1;letter-spacing:-2px}
h1 small{font-size:30px;font-weight:500;color:#f7a8c4;letter-spacing:4px;margin-left:18px;vertical-align:middle}
h2{position:absolute;left:64px;top:52px;margin:0;font-size:46px;font-weight:800;letter-spacing:-.5px}
h2::after{content:"";display:block;width:84px;height:6px;border-radius:3px;margin-top:14px;background:linear-gradient(90deg,#f7a8c4,#f4c34f)}
em{font-style:normal}em.shoko{color:#79cdf2}
.logo.big{position:absolute;left:70px;top:215px;width:250px;height:250px;filter:drop-shadow(0 18px 40px rgba(0,0,0,.45))}
.title-block{position:absolute;left:360px;top:242px}
.lead{margin:18px 0 0;font-size:27px;line-height:1.35;color:#dcd8f5;font-weight:500}
.kicker,.url{margin:22px 0 0;font-size:21px;color:#f4c34f;letter-spacing:.5px}
.url{font-size:26px;font-weight:800;color:#f7a8c4}
.girl{position:absolute;right:0;bottom:0;height:390px;filter:drop-shadow(0 14px 30px rgba(0,0,0,.45))}
.cols2{position:absolute;left:64px;right:64px;top:190px;display:flex;gap:36px}
.card{flex:1;background:rgba(255,255,255,.07);border:2px solid rgba(184,189,214,.35);border-radius:22px;padding:26px 30px;min-height:330px}
.card.accent{border-color:rgba(244,195,79,.7);background:rgba(244,195,79,.08)}
.card-h{font-size:24px;font-weight:800;color:#b8bdd6;margin-bottom:22px;letter-spacing:.5px}
.card-h.gold{color:#f4c34f}
.row{position:relative;display:flex;align-items:center;gap:18px;margin:20px 0}
.pill{border-radius:12px;padding:8px 14px;font-size:20px;font-weight:800;min-width:96px;text-align:center}
.pill.grey{background:rgba(184,189,214,.18);color:#dcd8f5}
.strike{position:absolute;left:0;width:124px;height:4px;top:50%;background:#ff7a90;border-radius:2px;transform-origin:left;margin-top:-2px}
.why{font-size:21px;color:#dcd8f5}
.body{font-size:24px;line-height:1.5;color:#e6e3fa;margin:0 0 18px}.body b{color:#f7a8c4}
.graph{position:absolute;inset:0}
.edge{stroke:#f4c34f;stroke-width:4;stroke-dasharray:1;stroke-dashoffset:1;stroke-linecap:round}
.edge.cut{stroke:#ff7a90;stroke-dasharray:1}
.elab{fill:#f4c34f;font-size:18px;font-family:MR,sans-serif}
.node{position:absolute;left:0;top:0;width:220px;height:84px;box-sizing:border-box;border-radius:18px;background:#4a4166;border:2px solid #f7a8c4;display:flex;flex-direction:column;align-items:center;justify-content:center;font-size:22px}
.node b{font-size:16px;color:#f4c34f;letter-spacing:1px;text-transform:uppercase}
.node.ghost{background:#33385a;border:2px dashed #8a8fb0;color:#b8bdd6}
.node.ghost b{color:#b8bdd6}
.excluded{position:absolute;left:930px;top:300px;font-size:19px;color:#ff9aaa}
.arrows span{position:absolute;top:378px;font-size:34px;color:#f7a8c4}
.caption{position:absolute;left:0;right:0;top:500px;text-align:center;font-size:26px;color:#dcd8f5;margin:0}
.roles{position:absolute;left:64px;right:64px;top:180px;display:flex;gap:28px}
.role{flex:1;border-radius:22px;padding:24px 26px;background:rgba(255,255,255,.06);border:2px solid var(--c)}
.role.shoko{--c:#79cdf2;background:rgba(121,205,242,.09)}
.role.plugin{--c:#f4c34f;background:rgba(244,195,79,.08)}
.role.sonoko{--c:#f7a8c4;background:rgba(247,168,196,.09)}
.role-h{display:flex;align-items:center;gap:12px;font-size:28px;font-weight:800;color:var(--c)}
.role-sub{font-size:19px;color:#b8bdd6;margin:6px 0 14px 34px}
.role ul{margin:0;padding:0;list-style:none}
.role li{font-size:21px;line-height:1.35;margin:12px 0;padding-left:34px;position:relative;color:#ece9fb}
.role li::before{content:"";position:absolute;left:8px;top:11px;width:10px;height:10px;border-radius:50%;background:var(--c)}
.dot{display:inline-block;width:20px;height:20px;border-radius:50%;background:var(--c,#f7a8c4);flex:none}
.dot.shoko{background:#79cdf2}.dot.sonoko{background:#f7a8c4}.dot.plugin{background:#f4c34f}.dot.grey{background:#b8bdd6}
.others{position:absolute;left:64px;bottom:58px;display:flex;align-items:center;gap:12px;font-size:21px;color:#b8bdd6}
.station{position:absolute;width:180px;height:172px;box-sizing:border-box;border-radius:18px;padding:14px 14px;background:rgba(255,255,255,.07);border:2px solid var(--c);text-align:left}
.station.shoko{--c:#79cdf2}.station.sonoko{--c:#f7a8c4}.station.other{--c:#b8bdd6}
.owner{font-size:15px;font-weight:800;color:var(--c);letter-spacing:1px;text-transform:uppercase}
.slabel{font-size:21px;font-weight:800;margin:8px 0 6px;line-height:1.15}
.ssub{font-size:15px;color:#b8bdd6;line-height:1.3}
.link{position:absolute;width:20px;height:4px;background:rgba(244,195,79,.6);border-radius:2px}
.handoff{position:absolute;width:180px;text-align:center;font-size:16px;color:#79cdf2;line-height:1.3}
.token{position:absolute;left:0;top:0;width:28px;height:28px;border-radius:50%;background:radial-gradient(circle at 35% 35%,#fff6d6,#f4c34f 55%,#e79b2e);box-shadow:0 0 22px #f4c34f}
.legend{position:absolute;left:64px;bottom:64px;display:flex;gap:34px;font-size:20px;color:#dcd8f5}
.legend span{display:flex;align-items:center;gap:10px}.legend .dot{width:16px;height:16px}
.libhead{position:absolute;left:64px;top:180px;font-size:20px;color:#b8bdd6}
.file{position:absolute;left:64px;width:560px;transform-origin:left top;height:62px;box-sizing:border-box;border-radius:14px;background:rgba(255,255,255,.07);border:2px solid rgba(184,189,214,.35);display:flex;align-items:center;gap:14px;padding:0 16px;font-size:20px}
.fname{font-weight:800;flex:none}.tracks{color:#b8bdd6;font-size:18px;flex:1}
.tick{width:30px;height:30px;border-radius:50%;display:flex;align-items:center;justify-content:center;font-weight:800;font-size:18px;flex:none}
.tick.ok{background:rgba(121,205,242,.25);color:#79cdf2}.tick.bad,.tick.dup{background:rgba(255,122,144,.25);color:#ff9aaa}
.flag{border-radius:10px;padding:4px 10px;font-size:15px;font-weight:800;flex:none}
.flag.bad{background:#f7a8c4;color:#2b1020}.flag.dup{background:#f4c34f;color:#2b2000}
.bin{position:absolute;left:744px;width:470px;height:162px;box-sizing:border-box;border-radius:20px;border:3px dashed #f7a8c4;padding:16px 22px;background:rgba(247,168,196,.06)}
.bin.dup{border-color:#f4c34f;background:rgba(244,195,79,.06)}
.bin-h{font-size:26px;font-weight:800;color:#f7a8c4}.bin.dup .bin-h{color:#f4c34f}
.bin-s{font-size:17px;color:#b8bdd6;margin-top:4px}
.note{position:absolute;left:64px;bottom:56px;margin:0;font-size:21px;color:#79cdf2}
'''

petals = ''.join(
    f'<path transform="translate({x} {y}) rotate({r}) scale({s})" d="M0 12 C-8 6 -9 -4 -4 -10 L0 -6 L4 -10 C9 -4 8 6 0 12Z" fill="#f7a8c4" opacity="{o}"/>'
    for x, y, r, s, o in [(1180, 60, -25, 1.8, .4), (1235, 120, 31, 1.3, .35), (930, 40, -56, 1.4, .3), (60, 660, 20, 1.5, .25), (1110, 680, -40, 1.2, .25)]
)

page = f'''<!doctype html><html><head><meta charset="utf-8"><title>How Sonoko works</title><style>
{chr(10).join(latin)}
{chr(10).join(jp_fonts)}
{style}
{chr(10).join(css)}
</style></head><body>
<svg class="petals" viewBox="0 0 1280 720" style="animation:drift 51s linear 0s both">{petals}</svg>
{chr(10).join(html)}
</body></html>
'''
open(f'{ROOT}/source/explainer.html', 'w').write(page)
print('wrote', len(page), 'bytes')
