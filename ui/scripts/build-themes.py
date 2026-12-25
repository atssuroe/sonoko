#!/usr/bin/env python3
"""Generates Sonoko's colour themes from small palettes.

    python3 ui/scripts/build-themes.py

Each palette below names a handful of colours (background, sidebar, card, border, text, muted text, accent, and
optionally the header and the success, danger and warning colours). From them this script derives every colour
variable the interface uses, by reading Sonoko's own dark and light themes in Styles/Themes/themes.css as templates,
and writes:

- the generated section of Styles/Themes/themes.css, between the BEGIN/END markers: one shared block per kind (dark
  or light) that maps the interface's variables onto `--t-*` palette variables, then one small block per theme with
  its palette;
- Styles/Themes/palettes.ts: the list the theme picker in Settings > UI shows, with each theme's preview colours.

Besides colours, `extras` can hold `font: 'mono'` (the whole interface in a monospace font) and `vars`, interface
variables the theme sets itself, after the derived ones (such as solid primary buttons with dark text).

Run it again after changing a palette, and commit both files.
"""
import os
import re

HERE = os.path.dirname(os.path.abspath(__file__))
THEMES = os.path.join(HERE, '..', 'frontend', 'src', 'Styles', 'Themes')
CSS = os.path.join(THEMES, 'themes.css')
TS = os.path.join(THEMES, 'palettes.ts')
BEGIN = '/* BEGIN GENERATED THEMES: ui/scripts/build-themes.py */'
END = '/* END GENERATED THEMES */'

# The interface in a monospace font, for themes with `font: 'mono'`.
MONO_FONT = "ui-monospace, 'SF Mono', 'JetBrains Mono', 'Cascadia Mono', 'Fira Code', Menlo, Consolas, 'Ubuntu Mono', monospace"

# id, name, kind, bg, sidebar, card, border, ink, muted, accent, extras
PALETTES = [
    ('lantern', 'Lantern', 'dark', '#121212', '#0d0d0d', '#1a1a1a', '#2c2c2c', '#e6e1d8', '#8c867c', '#e8961c', {}),
    ('wisteria', 'Wisteria', 'dark', '#1b1a21', '#15141a', '#221f29', '#332f3d', '#e4e0ee', '#8d879b', '#a493c9', {}),
    ('sakura-soda', 'Sakura Soda', 'dark', '#1f2128', '#191b21', '#262931', '#363a45', '#f1e9ee', '#9a919a', '#f3a6c8', {'warning': '#f5d999'}),
    ('tape-deck', 'Tape Deck', 'light', '#d4d4d4', '#bdbdbd', '#ffffff', '#a8a8a8', '#111111', '#555555', '#1a237e',
     {'header': '#e3c414', 'headerInk': '#111111'}),
    # Colours after the Catppuccin Mocha scheme.
    ('lavender-mochi', 'Lavender Mochi', 'dark', '#1e1e2e', '#181825', '#26263a', '#45475a', '#cdd6f4', '#9399b2', '#cba6f7',
     {'success': '#a6e3a1', 'danger': '#f38ba8', 'warning': '#f9e2af'}),
    # Colours after the Catppuccin Latte scheme.
    ('cafe-au-lait', 'Café au Lait', 'light', '#eff1f5', '#e6e9ef', '#f6f7fa', '#ccd0da', '#4c4f69', '#6c6f85', '#1e66f5',
     {'success': '#40a02b', 'danger': '#d20f39', 'warning': '#df8e1d'}),
    ('deep-cobalt', 'Deep Cobalt', 'dark', '#1c1f26', '#16181e', '#232731', '#323846', '#e6e9f0', '#8b93a7', '#3f6fe0', {}),
    ('neon-district', 'Neon District', 'dark', '#0d0d1a', '#090912', '#1a1a3a', '#2c2c58', '#f0f0ff', '#8a8ab0', '#ff2ecb', {'success': '#2ee8a0'}),
    # Colours after the Darcula scheme.
    ('graphite', 'Graphite', 'dark', '#2b2b2b', '#313335', '#3c3f41', '#4e5254', '#a9b7c6', '#808080', '#6897bb',
     {'success': '#6a8759', 'warning': '#cc7832', 'danger': '#bc3f3c'}),
    # Colours after the Dracula scheme.
    ('nocturne', 'Nocturne', 'dark', '#282a36', '#21222c', '#343746', '#44475a', '#f8f8f2', '#8b93b8', '#bd93f9',
     {'success': '#50fa7b', 'danger': '#ff5555', 'warning': '#f1fa8c'}),
    ('starlit', 'Starlit', 'dark', '#0f1020', '#0b0c18', '#161830', '#262a4a', '#ece9f5', '#8c8aa6', '#7b77d8', {'warning': '#f2b48a'}),
    # Colours after the Everforest scheme.
    ('moss-garden', 'Moss Garden', 'dark', '#2d353b', '#272e33', '#343f44', '#475258', '#d3c6aa', '#9da9a0', '#83c092',
     {'success': '#a7c080', 'danger': '#e67e80', 'warning': '#dbbc7f'}),
    ('pine-desk', 'Pine Desk', 'dark', '#1d1f1d', '#171917', '#252825', '#353935', '#e4e6e2', '#8d928b', '#5c9a5c', {}),
    ('matcha', 'Matcha', 'dark', '#232323', '#1c1c1c', '#2b2b2b', '#3a3a3a', '#ededed', '#8e8e8e', '#4caf7d', {}),
    # Colours after the Flexoki Light scheme.
    ('washi', 'Washi', 'light', '#fffcf0', '#f2f0e5', '#fbf9ee', '#dad8ce', '#100f0f', '#6f6e69', '#205ea6',
     {'success': '#66800b', 'danger': '#af3029', 'warning': '#ad8301'}),
    # Colours after the Gruvbox scheme.
    ('autumn-lodge', 'Autumn Lodge', 'dark', '#282828', '#1d2021', '#32302f', '#504945', '#ebdbb2', '#a89984', '#83a598',
     {'success': '#b8bb26', 'danger': '#fb4934', 'warning': '#fabd2f'}),
    ('terminal', 'Terminal', 'dark', '#0c0f14', '#080a0e', '#131820', '#222a36', '#dff2ff', '#7d8a9a', '#7cf27c', {}),
    ('jade', 'Jade', 'dark', '#18201c', '#121815', '#1f2a25', '#2f3d36', '#e2ece6', '#8aa196', '#7fbf9f', {}),
    # Colours after the Kanagawa scheme.
    ('sumi-e', 'Sumi-e', 'dark', '#212124', '#1a1a1d', '#2a2a2e', '#3a3a40', '#dcd7ba', '#8a8980', '#7e9cd8',
     {'success': '#98bb6c', 'danger': '#e46876', 'warning': '#e6c384'}),
    # Colours after the Kanagawa Dragon scheme.
    ('ink-dragon', 'Ink Dragon', 'dark', '#181616', '#12120f', '#201d1d', '#393836', '#c5c9c5', '#8a8980', '#8ba4b0',
     {'success': '#87a987', 'danger': '#c4746e', 'warning': '#c4b28a'}),
    # Colours after the Kanagawa Lotus scheme.
    ('lotus-pond', 'Lotus Pond', 'light', '#f2ecbc', '#e5ddb0', '#f6f1cc', '#d5cea3', '#545464', '#8a8980', '#4d699b',
     {'success': '#6f894e', 'danger': '#c84053', 'warning': '#77713f'}),
    # Colours after the Kanagawa Wave scheme.
    ('great-wave', 'Great Wave', 'dark', '#1f1f28', '#16161d', '#2a2a37', '#363646', '#dcd7ba', '#727169', '#7e9cd8',
     {'success': '#98bb6c', 'danger': '#e46876', 'warning': '#e6c384'}),
    ('fox-fire', 'Fox Fire', 'dark', '#000000', '#050505', '#0e0e0e', '#222222', '#f0e6ec', '#8a8088', '#e897b8', {}),
    ('dusk-horizon', 'Dusk Horizon', 'dark', '#121212', '#0c0c0c', '#1a1a1a', '#333333', '#f2f2f2', '#8c8c8c', '#a88f8a', {}),
    ('bluebell', 'Bluebell', 'dark', '#16161f', '#111118', '#1c1c28', '#2b2b3c', '#e6e6f2', '#8a8aa3', '#5b74f2', {}),
    ('glacier', 'Glacier', 'dark', '#1a1f26', '#151a20', '#212832', '#303a48', '#e0eaf3', '#8796a8', '#8ec7e8', {}),
    ('ember', 'Ember', 'dark', '#121212', '#0e0e0e', '#1a1a1a', '#2a2a2a', '#e8e2d8', '#8a8478', '#e0882a', {}),
    ('clear-sky', 'Clear Sky', 'dark', '#17181c', '#111215', '#1e2026', '#2c2f38', '#eceef2', '#8c909c', '#5b8cf0', {}),
    # Colours after the Miasma scheme.
    ('olive-grove', 'Olive Grove', 'dark', '#222222', '#1c1c1c', '#2a2a28', '#3a3a35', '#d7c483', '#908c7a', '#78824b',
     {'success': '#5f875f', 'danger': '#b36d43', 'warning': '#c9a554'}),
    ('velvet', 'Velvet', 'dark', '#15131c', '#100e16', '#1d1b3d', '#2e2b52', '#ece8f5', '#8f8aa6', '#c2185b', {}),
    ('monochrome', 'Monochrome', 'dark', '#161616', '#111111', '#1e1e1e', '#2e2e2e', '#e8e8e8', '#8a8a8a', '#e0e0e0', {}),
    # Colours after the Monokai scheme.
    ('electric-plum', 'Electric Plum', 'dark', '#272822', '#1f201b', '#2f302a', '#3e3d32', '#f8f8f2', '#90908a', '#ae81ff',
     {'success': '#a6e22e', 'danger': '#f92672', 'warning': '#e6db74'}),
    ('night-shift', 'Night Shift', 'dark', '#2a2d36', '#23262e', '#31353f', '#434856', '#e3e6ee', '#9096a6', '#4f7cf0', {}),
    # Colours after the Nord scheme.
    ('fjord', 'Fjord', 'dark', '#2e3440', '#2a2f3a', '#3b4252', '#4c566a', '#eceff4', '#a3acbd', '#88c0d0',
     {'success': '#a3be8c', 'danger': '#bf616a', 'warning': '#ebcb8b'}),
    # Colours after the One Dark scheme.
    ('harbor', 'Harbor', 'dark', '#282c34', '#21252b', '#2f333d', '#3e4451', '#dcdfe4', '#8f96a3', '#61afef',
     {'success': '#98c379', 'danger': '#e06c75', 'warning': '#e5c07b'}),
    ('tea-house', 'Tea House', 'dark', '#111c18', '#0c1512', '#172420', '#24372f', '#c1c497', '#81927f', '#549e6a', {'warning': '#d7c995'}),
    # Colours after qui's Perpetuity theme: one cyan on deep teal, text included, in a monospace font.
    ('monotone', 'Monotone', 'dark', '#0a191f', '#0a191f', '#0d2a30', '#1e3b43', '#6adddf', '#50aaad', '#4ee7e7',
     {'header': '#0a191f', 'headerInk': '#6adddf', 'font': 'mono',
      'vars': {'primaryBackgroundColor': '#4ee7e7', 'primaryBorderColor': '#4ee7e7', 'primaryHoverBackgroundColor': '#7aeeee',
               'primaryHoverBorderColor': '#7aeeee', 'primaryButtonColor': '#0a191f',
               'sidebarActiveBackgroundColor': '#4ee7e7', 'sidebarActiveColor': '#0a191f',
               'sidebarActiveStatusBackgroundColor': '#0a191f'}}),
    ('tidewater', 'Tidewater', 'dark', '#141c22', '#10171c', '#1a252c', '#27353e', '#dff3f5', '#82a0a8', '#5ed6d8', {}),
    ('sunset-drive', 'Sunset Drive', 'dark', '#0b1422', '#08101b', '#102036', '#1d3250', '#f6e7c8', '#8c94a6', '#f0a35e', {}),
    # Colours after the Monokai Pro Ristretto scheme.
    ('espresso', 'Espresso', 'dark', '#2c2525', '#211c1c', '#403838', '#5b5353', '#fff1f3', '#948a8b', '#f38d70',
     {'success': '#adda78', 'danger': '#fd6883', 'warning': '#f9cc6c'}),
    # Colours after the Rosé Pine scheme.
    ('moonlit-pine', 'Moonlit Pine', 'dark', '#191724', '#13111e', '#1f1d2e', '#26233a', '#e0def4', '#908caa', '#9ccfd8',
     {'danger': '#eb6f92', 'warning': '#f6c177'}),
    ('silver-mist', 'Silver Mist', 'dark', '#151515', '#101010', '#1c1c1c', '#2e2e2e', '#d8d8d8', '#858585', '#8f8f8f', {}),
    ('ledger', 'Ledger', 'dark', '#161816', '#111311', '#1d201d', '#2d322d', '#e8ece8', '#8a938a', '#4c9a5e', {}),
    ('ledger-light', 'Ledger Light', 'light', '#f3f5f9', '#dde3ef', '#ffffff', '#c8cfdc', '#111827', '#5b6475', '#2f55b8', {}),
    ('vaporwave', 'Vaporwave', 'dark', '#1a1027', '#140b20', '#24153a', '#3a2656', '#f7eaff', '#9a86b3', '#ec5fa0',
     {'success': '#72f1b8', 'danger': '#fe4450', 'warning': '#fede5d'}),
    ('persimmon', 'Persimmon', 'dark', '#1b1d24', '#16181e', '#22252e', '#333743', '#e9e9ee', '#8a8e9a', '#e06a3a', {}),
    ('clay', 'Clay', 'dark', '#1d1c1a', '#171614', '#252422', '#3a3836', '#e8e2da', '#8f8a82', '#d0714f', {}),
    ('phosphor', 'Phosphor', 'dark', '#050a05', '#030603', '#0b140b', '#163016', '#c8ffc8', '#5f9a5f', '#48f03c', {'success': '#48f03c'}),
    # Colours after the Tokyo Night scheme.
    ('shinjuku-night', 'Shinjuku Night', 'dark', '#1a1b26', '#16161e', '#24283b', '#3b4261', '#c0caf5', '#9aa5ce', '#7aa2f7',
     {'success': '#9ece6a', 'danger': '#f7768e', 'warning': '#e0af68'}),
    ('void', 'Void', 'dark', '#000000', '#000000', '#0b0b0b', '#1f1f1f', '#f5f5f5', '#7d7d7d', '#9a9a9a', {}),
    ('snowfall', 'Snowfall', 'dark', '#18181b', '#131316', '#1f1f23', '#303036', '#f4f4f5', '#8f8f97', '#d4d4d8', {}),
]

DEFAULT_STATUS = {
    'dark': {'success': '#5fbf7f', 'danger': '#e0605a', 'warning': '#e8b45a'},
    'light': {'success': '#3f9d5c', 'danger': '#cf4b40', 'warning': '#c98a1b'},
}


def rgb(hex_color):
    value = hex_color.lstrip('#')
    return tuple(int(value[i:i + 2], 16) for i in (0, 2, 4))


def mix(a, b, amount):
    """`a` moved `amount` of the way towards `b`."""
    ra, rb = rgb(a), rgb(b)
    return '#' + ''.join(f'{round(x + (y - x) * amount):02x}' for x, y in zip(ra, rb))


def palette_vars(kind, bg, sidebar, card, border, ink, muted, accent, extras):
    status = {**DEFAULT_STATUS[kind], **{k: v for k, v in extras.items() if k in DEFAULT_STATUS[kind]}}
    dark = kind == 'dark'
    return {
        'bg': bg,
        'bg2': mix(bg, card, 0.5),
        'card': card,
        'hover': mix(card, ink, 0.08 if dark else 0.05),
        'border': border,
        'border2': mix(border, ink, 0.18),
        'sidebar': sidebar,
        'deep': mix(bg, '#000000', 0.35) if dark else ink,
        'ink': ink,
        'ink2': mix(ink, muted, 0.35),
        'muted': muted,
        'faint': mix(muted, bg, 0.35),
        'accent': accent,
        'accent2': mix(accent, bg, 0.2) if dark else mix(accent, ink, 0.25),
        'header': extras.get('header', mix(sidebar, accent, 0.22 if dark else 0.3)),
        'headerInk': extras.get('headerInk', ink),
        **status,
    }


def short(hex_color):
    """#aabbcc as #abc when it can be (the stylesheet linter asks for it)."""
    value = hex_color.lower()
    if len(value) == 7 and value[1] == value[2] and value[3] == value[4] and value[5] == value[6]:
        return '#' + value[1] + value[3] + value[5]
    return value


def cm(var, amount, other):
    other = {'black': 'oklch(0% 0 0)', 'white': 'oklch(100% 0 0)'}.get(other, other)
    return f'color-mix(in oklch, var(--t-{var}) {amount}%, {other})'


# Literal colours of Sonoko's dark theme, as palette expressions. Unlisted literals stay as they are.
DARK_LITERALS = {
    'oklch(18% 0.014 260)': 'var(--t-deep)',
    'oklch(20% 0.015 260)': 'var(--t-sidebar)',
    'oklch(20% 0.015 260 / 0.4)': cm('sidebar', 40, 'transparent'),
    'oklch(20% 0.015 260 / 0.55)': cm('sidebar', 55, 'transparent'),
    'oklch(24% 0.014 260)': 'var(--t-bg)',
    'oklch(27% 0.014 260)': 'var(--t-bg2)',
    'oklch(29% 0.015 260)': 'var(--t-card)',
    'oklch(32% 0.015 260)': 'var(--t-hover)',
    'oklch(33% 0.015 260)': 'var(--t-hover)',
    'oklch(36% 0.016 260)': 'var(--t-border)',
    'oklch(45% 0.017 260)': 'var(--t-border2)',
    'oklch(40% 0.022 260)': cm('accent', 30, 'var(--t-card)'),
    'oklch(46% 0.022 260)': cm('accent', 40, 'var(--t-card)'),
    'oklch(96% 0.006 260)': 'var(--t-ink)',
    'oklch(90% 0.007 260)': 'var(--t-ink)',
    'oklch(82% 0.009 260)': 'var(--t-ink2)',
    'oklch(76% 0.011 260)': 'var(--t-ink2)',
    'oklch(68% 0.011 260)': 'var(--t-muted)',
    'oklch(66% 0.011 260)': 'var(--t-muted)',
    'oklch(53% 0.011 260)': 'var(--t-faint)',
    'oklch(58% 0.008 260)': 'var(--t-faint)',
    'oklch(60% 0.008 260)': 'var(--t-faint)',
    'oklch(82% 0.115 215)': 'var(--t-accent)',
    'oklch(70% 0.130 215)': 'var(--t-accent2)',
    'oklch(85% 0.100 215)': cm('accent', 80, 'white'),
    'oklch(74% 0.125 215)': 'var(--t-accent)',
    'oklch(88% 0.095 215)': cm('accent', 70, 'var(--t-ink)'),
    'oklch(58% 0.105 218)': 'var(--t-accent2)',
    'oklch(42% 0.085 228)': 'var(--t-header)',
    'oklch(36% 0.075 228)': cm('header', 80, 'black'),
    'oklch(97% 0.005 228)': 'var(--t-headerInk)',
    'oklch(97% 0.005 228 / 0.85)': cm('headerInk', 85, 'transparent'),
    'oklch(66% 0.115 148)': 'var(--t-success)',
    'oklch(66% 0.115 148 / 0.10)': cm('success', 10, 'transparent'),
    'oklch(59% 0.100 148)': cm('success', 88, 'black'),
    'oklch(54% 0.090 148)': cm('success', 80, 'black'),
    'oklch(62% 0.150 28)': 'var(--t-danger)',
    'oklch(62% 0.150 28 / 0.10)': cm('danger', 10, 'transparent'),
    'oklch(62% 0.150 28 / 0.18)': cm('danger', 18, 'transparent'),
    'oklch(56% 0.135 28)': cm('danger', 88, 'black'),
    'oklch(52% 0.120 28)': cm('danger', 80, 'black'),
    'oklch(60% 0.165 22)': 'var(--t-danger)',
    'oklch(76% 0.120 65)': 'var(--t-warning)',
    'oklch(76% 0.120 65 / 0.10)': cm('warning', 10, 'transparent'),
    'oklch(76% 0.120 65 / 0.18)': cm('warning', 18, 'transparent'),
    'oklch(70% 0.115 65)': cm('warning', 90, 'black'),
    'oklch(64% 0.105 65)': cm('warning', 82, 'black'),
    'oklch(82% 0.150 80)': 'var(--t-warning)',
    'oklch(78% 0.135 86)': 'var(--t-warning)',
}

# Literal colours of Sonoko's light theme (the :root block), as palette expressions.
LIGHT_LITERALS = {
    'oklch(97% 0.010 260)': 'var(--t-bg)',
    'oklch(92% 0.012 260)': 'var(--t-bg2)',
    'oklch(91% 0.012 260)': 'var(--t-bg2)',
    'oklch(95% 0.010 260)': 'var(--t-card)',
    'oklch(95% 0.008 250)': 'var(--t-card)',
    'oklch(94% 0.006 240)': 'var(--t-bg2)',
    'oklch(84% 0.012 260)': 'var(--t-border)',
    'oklch(84% 0.013 260)': 'var(--t-hover)',
    'oklch(76% 0.014 260)': 'var(--t-border2)',
    'oklch(86% 0.013 260)': 'var(--t-sidebar)',
    'oklch(18% 0.014 260)': 'var(--t-ink)',
    'oklch(18% 0 0)': 'var(--t-ink)',
    'oklch(32% 0.012 260)': 'var(--t-ink2)',
    'oklch(44% 0.012 260)': 'var(--t-muted)',
    'oklch(52% 0.010 260)': 'var(--t-muted)',
    'oklch(56% 0.010 260)': 'var(--t-faint)',
    'oklch(58% 0.012 260)': 'var(--t-faint)',
    'oklch(72% 0.007 260)': 'var(--t-faint)',
    'oklch(58% 0.008 260)': 'var(--t-faint)',
    'oklch(60% 0.008 260)': 'var(--t-faint)',
    'oklch(78% 0.130 215)': 'var(--t-accent)',
    'oklch(50% 0.130 215)': 'var(--t-accent2)',
    'oklch(56% 0.130 215)': 'var(--t-accent2)',
    'oklch(44% 0.130 215)': 'var(--t-accent2)',
    'oklch(36% 0.130 215)': cm('accent2', 80, 'var(--t-ink)'),
    'oklch(85% 0.100 215)': cm('accent', 80, 'white'),
    'oklch(52% 0.125 220)': 'var(--t-accent2)',
    'oklch(64% 0.140 252)': 'var(--t-accent)',
    'oklch(61.5% 0.108 227)': 'var(--t-header)',
    'oklch(56% 0.105 227)': cm('header', 85, 'black'),
    'oklch(80% 0.055 245)': cm('accent', 35, 'var(--t-card)'),
    'oklch(74% 0.055 245)': cm('accent', 45, 'var(--t-card)'),
    'oklch(62% 0.115 148)': 'var(--t-success)',
    'oklch(62% 0.115 148 / 0.08)': cm('success', 8, 'transparent'),
    'oklch(55% 0.100 148)': cm('success', 88, 'black'),
    'oklch(51% 0.090 148)': cm('success', 80, 'black'),
    'oklch(47% 0.085 148)': cm('success', 70, 'var(--t-ink)'),
    'oklch(62% 0.170 148)': 'var(--t-success)',
    'oklch(64% 0.180 148)': 'var(--t-success)',
    'oklch(58% 0.165 28)': 'var(--t-danger)',
    'oklch(58% 0.165 28 / 0.08)': cm('danger', 8, 'transparent'),
    'oklch(58% 0.165 28 / 0.16)': cm('danger', 16, 'transparent'),
    'oklch(52% 0.150 28)': cm('danger', 88, 'black'),
    'oklch(48% 0.135 28)': cm('danger', 80, 'black'),
    'oklch(44% 0.130 28)': cm('danger', 70, 'var(--t-ink)'),
    'oklch(56% 0.170 22)': 'var(--t-danger)',
    'oklch(61% 0.195 25)': 'var(--t-danger)',
    'oklch(72% 0.130 65)': 'var(--t-warning)',
    'oklch(72% 0.130 65 / 0.08)': cm('warning', 8, 'transparent'),
    'oklch(72% 0.130 65 / 0.16)': cm('warning', 16, 'transparent'),
    'oklch(66% 0.125 65)': cm('warning', 90, 'black'),
    'oklch(60% 0.115 65)': cm('warning', 82, 'black'),
    'oklch(52% 0.095 65)': cm('warning', 65, 'var(--t-ink)'),
    'oklch(74% 0.145 75)': 'var(--t-warning)',
    'oklch(76% 0.140 84)': 'var(--t-warning)',
    'oklch(73% 0.170 69)': 'var(--t-warning)',
}

# In the light template, white means "text on the header" for these variables.
LIGHT_HEADER_WHITE = {
    '--pageHeaderBrandColor', '--pageHeaderColor', '--pageHeaderDonateColor', '--pageHeaderMutedColor',
}


def block(text, selector):
    start = text.index(selector + ' {')
    end = text.index('\n}\n', start)
    return text[start + len(selector) + 2:end]


def template(body, literals, header_white=()):
    out = []
    for line in body.splitlines():
        match = re.match(r'(\s*)(--[\w-]+):\s*(.*?);\s*$', line)
        if not match:
            # Comments, blank lines and multi-line values (shadows) are kept from the source.
            out.append(line)
            continue
        indent, name, value = match.groups()
        if name in header_white:
            value = value.replace('oklch(100% 0 0 / 0.85)', cm('headerInk', 85, 'transparent')).replace('oklch(100% 0 0)', 'var(--t-headerInk)')
        for literal in sorted(literals, key=len, reverse=True):
            value = value.replace(literal, literals[literal])
        out.append(f'{indent}{name}: {value};')
    return '\n'.join(out)


def main():
    css = open(CSS).read()
    if BEGIN in css:
        css = css[: css.index(BEGIN)].rstrip() + '\n'
    dark_body = block(css, '[data-theme=dark]')
    light_body = block(css, ':root')
    impaired_body = block(css, '[data-theme=dark][data-color-impaired]')
    palettes = sorted(PALETTES, key=lambda palette: palette[1].lower())
    ids = {kind: [p[0] for p in palettes if p[2] == kind] for kind in ('dark', 'light')}

    def selector(kind, suffix=''):
        return ',\n'.join(f'[data-theme={theme_id}]{suffix}' for theme_id in ids[kind])

    parts = [BEGIN, '', '/* Dark palette themes: Sonoko\'s dark theme, on each palette. */']
    parts.append(selector('dark') + ' {' + template(dark_body, DARK_LITERALS) + '\n}')
    parts.append('')
    parts.append(selector('dark', '[data-color-impaired]') + ' {' + impaired_body + '\n}')
    parts.append('')
    parts.append('/* Light palette themes: Sonoko\'s light theme, on each palette. */')
    parts.append(selector('light') + ' {' + template(light_body, LIGHT_LITERALS, LIGHT_HEADER_WHITE) + '\n}')
    parts.append('')
    parts.append('/* The palettes. */')
    previews = []
    for theme_id, name, kind, bg, sidebar, card, border, ink, muted, accent, extras in palettes:
        values = palette_vars(kind, bg, sidebar, card, border, ink, muted, accent, extras)
        lines = '\n'.join(f'  --t-{key}: {short(value)};' for key, value in values.items())
        if extras.get('font') == 'mono':
            lines += f'\n  --themeFontFamily: {MONO_FONT};\n  --defaultFontFamily: {MONO_FONT};'
        for key, value in extras.get('vars', {}).items():
            lines += f'\n  --{key}: {short(value) if value.startswith("#") else value};'
        parts.append(f'[data-theme={theme_id}] {{\n{lines}\n}}\n')
        colors = {'bg': bg, 'sidebar': sidebar, 'card': card, 'border': border, 'ink': ink, 'muted': muted, 'accent': accent}
        color_lines = ''.join(f"      {key}: '{value}',\n" for key, value in colors.items())
        quoted = '"' + name + '"' if "'" in name else "'" + name + "'"
        previews.append(
            f"  {{\n    id: '{theme_id}',\n    name: {quoted},\n    kind: '{kind}',\n    colors: {{\n{color_lines}    }},\n  }},"
        )
    parts.append(END)
    open(CSS, 'w').write(css + '\n' + '\n'.join(parts) + '\n')

    ts = f'''// Generated by ui/scripts/build-themes.py: edit the palettes there, then run it again.

export interface ThemePreviewColors {{
  bg: string;
  sidebar: string;
  card: string;
  border: string;
  ink: string;
  muted: string;
  accent: string;
}}

export interface PaletteTheme {{
  id: string;
  name: string;
  kind: 'dark' | 'light';
  colors: ThemePreviewColors;
}}

export const paletteThemes: PaletteTheme[] = [
{chr(10).join(previews)}
];
'''
    open(TS, 'w').write(ts)
    print(f'{len(PALETTES)} themes: {len(ids["dark"])} dark, {len(ids["light"])} light')


if __name__ == '__main__':
    main()
