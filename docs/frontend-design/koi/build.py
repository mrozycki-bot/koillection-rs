#!/usr/bin/env python3
"""Puts the styles, scripts and the title font into the pages, so that each page is one file in out/."""
import base64, pathlib
d = pathlib.Path(__file__).parent
font = pathlib.Path('/Users/mariuszrozycki/Workspace/koillection/assets/fonts/CooperHewitt-Bold.otf')
cooper = 'data:font/otf;base64,' + base64.b64encode(font.read_bytes()).decode()
script = '\n'.join((d / f).read_text() for f in ('art.js', 'core.js', 'pages1.js', 'pages2.js', 'pages3.js', 'pages4.js')) + '\ngo();'
out = d / 'out'; out.mkdir(exist_ok=True)
for f in d.glob('*.src.html'):
    t = f.read_text().replace('/*THEME*/', (d / 'theme.css').read_text()).replace('/*COOPER*/', cooper).replace('/*SCRIPT*/', script)
    (out / f.name.replace('.src', '')).write_text(t)
