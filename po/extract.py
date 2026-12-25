#!/usr/bin/env python3
"""Writes po/pictogram.pot from the texts to translate: the tr(), trf(),
trn() and n_() calls in the Rust sources, and the translatable="yes"
properties of the .ui files.

Run from anywhere: python3 po/extract.py
"""
import html
import pathlib
import re

ROOT = pathlib.Path(__file__).resolve().parent.parent
CALL = re.compile(r'\b(tr|trf|trn|n_)\(\s*"((?:[^"\\]|\\.)*)"(?:\s*,\s*"((?:[^"\\]|\\.)*)")?')
# A "Translators:" comment on the lines just before a call goes along with it.
NOTE = re.compile(r'//\s*Translators:\s*(.*)$')
UI = re.compile(r'<(?:property|attribute) name="[\w-]+" translatable="yes"(?: comments="([^"]*)")?>([^<]*)</')


def unescape(s):
    return s.encode().decode('unicode_escape').encode('latin-1').decode('utf-8')


def po_string(s):
    s = s.replace('\\', '\\\\').replace('"', '\\"').replace('\n', '\\n')
    return f'"{s}"'


def main():
    found, notes, order = {}, {}, []

    def add(key, where, note=None):
        if key not in found:
            found[key] = []
            order.append(key)
        found[key].append(where)
        if note:
            notes.setdefault(key, note)

    for path in sorted(ROOT.glob('crates/*/src/**/*.rs')):
        if path.parts[-3] == 'pictogram-cli':
            continue  # The command line stays in English.
        text = path.read_text()
        cut = text.find('#[cfg(test)]')
        if cut >= 0:
            text = text[:cut]
        lines = text.split('\n')
        for m in CALL.finditer(text):
            kind, one, many = m.group(1), unescape(m.group(2)), m.group(3)
            if kind == 'trn' and many is None:
                continue
            line = text.count('\n', 0, m.start()) + 1
            note = None
            for before in (lines[line - 2], lines[line - 3]) if line > 2 else ():
                if n := NOTE.search(before):
                    note = n.group(1)
                    break
            add((one, unescape(many) if kind == 'trn' else None), f'{path.relative_to(ROOT)}:{line}', note)
    for path in sorted(ROOT.glob('crates/*/src/**/*.ui')):
        text = path.read_text()
        for m in UI.finditer(text):
            line = text.count('\n', 0, m.start()) + 1
            add((html.unescape(m.group(2)), None), f'{path.relative_to(ROOT)}:{line}', m.group(1) and html.unescape(m.group(1)))

    out = [
        '# Pictogram translations.',
        '# This file is distributed under the same license as Pictogram (GPL-3.0-or-later).',
        '#',
        '#, fuzzy',
        'msgid ""',
        'msgstr ""',
        '"Project-Id-Version: pictogram\\n"',
        '"Content-Type: text/plain; charset=UTF-8\\n"',
        '"Content-Transfer-Encoding: 8bit\\n"',
        '',
    ]
    for one, many in order:
        if (one, many) in notes:
            out.append('#. ' + notes[(one, many)])
        if '{0}' in one:
            out.append('#. {0}, {1} and so on are filled in by Pictogram. Keep them, in any order.')
        if any(re.fullmatch(r'[^\W_]*_[^\W_]+…?', w) for w in one.split()):
            out.append('#. The letter after _ is the keyboard shortcut.')
        out.append('#: ' + ' '.join(found[(one, many)]))
        out.append('msgid ' + po_string(one))
        if many is None:
            out.append('msgstr ""')
        else:
            out.append('msgid_plural ' + po_string(many))
            out.append('msgstr[0] ""')
            out.append('msgstr[1] ""')
        out.append('')
    (ROOT / 'po' / 'pictogram.pot').write_text('\n'.join(out))
    print(f'{len(order)} texts')


main()
