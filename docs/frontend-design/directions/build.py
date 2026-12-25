#!/usr/bin/env python3
"""Puts shared.js, base.css and the title font into each direction, so that every page is one file."""
import base64, pathlib
d = pathlib.Path(__file__).parent
font = pathlib.Path('/Users/mariuszrozycki/Workspace/koillection/assets/fonts/CooperHewitt-Bold.otf')
cooper = 'data:font/otf;base64,' + base64.b64encode(font.read_bytes()).decode()
out = d / 'out'; out.mkdir(exist_ok=True)
for f in d.glob('*.src.html'):
    t = f.read_text().replace('/*BASE*/', (d/'base.css').read_text()).replace('/*SHARED*/', (d/'shared.js').read_text()).replace('/*COOPER*/', cooper)
    (out / f.name.replace('.src', '')).write_text(t)
