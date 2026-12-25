"""Writes licences/Rust-crates.txt: every crate that is built into MeshZ.exe, with the licence texts that come with it.
python data-tools/make_licences.py  (in the folder "source")"""
import json, subprocess, pathlib, hashlib, re
m = json.loads(subprocess.run(['cargo', 'metadata', '--format-version', '1', '--filter-platform', 'x86_64-pc-windows-msvc', '--locked'], capture_output=True, encoding='utf-8', check=True).stdout)
nodes = {n['id']: n for n in m['resolve']['nodes']}; todo = [m['resolve']['root'] or next(p['id'] for p in m['packages'] if p['name'] == 'meshz')]; seen = set()
while todo:  # what is only for building or testing is not in the program
    i = todo.pop()
    if i in seen: continue
    seen.add(i); todo += [d['pkg'] for d in nodes[i]['deps'] if any(k['kind'] is None for k in d['dep_kinds'])]
rows, texts, lacking = [], {}, []
for p in sorted((p for p in m['packages'] if p['id'] in seen and p['name'] != 'meshz'), key=lambda p: p['name']):
    f = [x for x in pathlib.Path(p['manifest_path']).parent.iterdir() if x.is_file() and re.match(r'(licen[cs]e|copying|notice|unlicense)', x.name, re.I)]
    rows.append(f"{p['name']} {p['version']}   {p['license'] or 'see its file'}   {p['repository'] or ''}")
    if not f: lacking.append(p['name'])
    for x in f: t = x.read_text('utf-8', 'replace').strip().replace('\r\n', '\n'); texts.setdefault(hashlib.sha256(re.sub(r'\s+', ' ', t).encode()).hexdigest(), [t, []])[1].append(p['name'])
o = 'These Rust crates are built into MeshZ.exe:\n\n' + '\n'.join(rows) + (('\n\nWithout a licence file of their own (the licence is named above): ' + ', '.join(lacking)) if lacking else '') + '\n'
for t, who in texts.values(): o += '\n' + '=' * 78 + '\nFor: ' + ', '.join(sorted(set(who))) + '\n\n' + t + '\n'
pathlib.Path('licences/Rust-crates.txt').write_text(o, 'utf-8', newline='\r\n'); print(len(rows), 'crates', len(texts), 'texts', len(lacking), 'without')
