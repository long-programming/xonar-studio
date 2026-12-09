#!/usr/bin/env python3
"""Offline, read-only ASUS/UNi Xonar driver comparison (never executes .exe/.sys)."""
from __future__ import annotations
import argparse, hashlib, json, os, re, shutil, subprocess, sys
from collections import defaultdict
from pathlib import Path

ARCHIVE_EXTENSIONS = {'.zip', '.7z', '.rar', '.cab', '.exe'}
SIGNALS = [b'cmudaxp', b'CMI8788', b'Xonar', b'KeDelayExecutionThread',
           b'KeStallExecutionProcessor', b'WRITE_PORT', b'WRITE_REGISTER']

def digest(p: Path) -> str:
    h = hashlib.sha256()
    with p.open('rb') as f:
        for data in iter(lambda: f.read(1024 * 1024), b''):
            h.update(data)
    return h.hexdigest()

def choose_extractor():
    for candidate in ('7zz', '7z', '7za'):
        p = shutil.which(candidate)
        if p:
            return p
    raise RuntimeError('No 7z extractor: sudo apt install 7zip (or p7zip-full).')

def extract(path: Path, dest: Path, extractor: str):
    if path.is_dir():
        return path
    if not path.is_file():
        raise FileNotFoundError(path)
    dest.mkdir(parents=True, exist_ok=True)
    proc = subprocess.run([extractor, 'x', '-y', '-bd', f'-o{dest}', str(path)],
                          stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                          text=True, timeout=240)
    if proc.returncode:
        print(f'WARNING: cannot fully extract {path}: {proc.stdout[-800:]}', file=sys.stderr)
    return dest

def collect(path: Path, output: Path, extractor: str, nested_depth=2):
    original = extract(path, output / 'outer', extractor)
    roots = [original]
    checked = set()
    for depth in range(nested_depth):
        extra = []
        for root in roots:
            for candidate in root.rglob('*'):
                if not candidate.is_file() or candidate.suffix.lower() not in ARCHIVE_EXTENSIONS:
                    continue
                if candidate in checked or candidate.stat().st_size > 150 * 1024 * 1024:
                    continue
                checked.add(candidate)
                # Avoid recursive extraction of all EXEs in deep software bundles;
                # only attempt archives that could contain a .sys or .inf.
                next_dest = output / f'nested_{depth}' / hashlib.md5(str(candidate).encode()).hexdigest()[:12]
                run = subprocess.run([extractor, 'l', '-slt', str(candidate)],
                                     stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                     text=True, timeout=60)
                if run.returncode or ('.sys' not in run.stdout.lower() and '.inf' not in run.stdout.lower()):
                    continue
                extra.append(extract(candidate, next_dest, extractor))
        roots = extra
    return output if not path.is_dir() else path

def pe_info(path: Path):
    try:
        import pefile
    except ImportError:
        return {'note': 'Optional PE metadata: uv pip install pefile'}
    try:
        pe = pefile.PE(str(path), fast_load=True)
        pe.parse_data_directories(directories=[pefile.DIRECTORY_ENTRY['IMAGE_DIRECTORY_ENTRY_IMPORT']])
        imports = []
        for entry in getattr(pe, 'DIRECTORY_ENTRY_IMPORT', []):
            for it in entry.imports:
                name = it.name.decode('utf-8', 'replace') if it.name else f'ordinal_{it.ordinal}'
                imports.append(name)
        return {'machine': hex(pe.FILE_HEADER.Machine),
                'time_date_stamp': int(pe.FILE_HEADER.TimeDateStamp),
                'entry_point_rva': hex(pe.OPTIONAL_HEADER.AddressOfEntryPoint),
                'delay_related_imports': sorted(set(x for x in imports if re.search('delay|stall|sleep|wait|timer', x, re.I))),
                'io_related_imports': sorted(set(x for x in imports if re.search('port|register|write', x, re.I))),
                'import_count': len(imports)}
    except Exception as e:
        return {'PE_parse_error': str(e)}

def scan_sample(path: Path):
    with path.open('rb') as f:
        data = f.read(min(path.stat().st_size, 32 * 1024 * 1024))
    return [s.decode() for s in SIGNALS if s.lower() in data.lower()]

def extract_c_function(code: str, name: str) -> str | None:
    i = code.find(name + '(')
    if i == -1: return None
    start = code.rfind('static ', 0, i)
    if start == -1: start = i
    brace = code.find('{', i)
    if brace == -1: return None
    dep = 0
    for pos in range(brace, len(code)):
        if code[pos] == '{': dep += 1
        elif code[pos] == '}':
            dep -= 1
            if dep == 0:
                return code[start:pos + 1]
    return None

def inspect_linux(source: Path | None, target: Path):
    if not source:
        return {'status': 'not_supplied', 'instruction':
                'Save exact running kernel sound/pci/oxygen/xonar_pcm179x.c and pass --linux-source FILE.'}
    code = source.read_text(errors='replace')
    fn = extract_c_function(code, 'st_output_switch_put')
    if not fn:
        return {'status': 'function_not_found', 'file': str(source)}
    (target / 'linux_st_output_switch_put.c.txt').write_text(fn + '\n')
    gating = re.findall(r'oxygen_(?:set|clear)_bits16\s*\([^;]+?GPIO_ST_OUTPUT_ENABLE|xonar_(?:enable|disable)_output\s*\(', fn, re.S)
    return {'status': 'analyzed', 'file': str(source),
            'has_msleep': 'msleep(' in fn, 'has_udelay': 'udelay(' in fn,
            'gating_calls': len(gating),
            'writes_gpio': 'oxygen_write16(chip, OXYGEN_GPIO_DATA, gpio)' in fn,
            'writes_dac_volume': 'update_pcm1796_volume(chip)' in fn,
            'note': 'Syntax checks only: source sequencing must still be reviewed manually.'}

def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--asus', type=Path, required=True, help='official ASUS ZIP or extracted directory')
    p.add_argument('--uni180', type=Path, required=True, help='UNi Xonar v1.80a r3 installer')
    p.add_argument('--uni181', type=Path, required=True, help='UNi Xonar v1.81a r2 installer')
    p.add_argument('--linux-source', type=Path, help='file xonar_pcm179x.c from YOUR running kernel')
    p.add_argument('--output', type=Path, default=Path('comparison_results'))
    args = p.parse_args()
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    extractor = choose_extractor()
    manifest = {'warning': 'Static evidence only. Never executes driver/installer. Import existence does NOT prove route-switch behavior.',
                'packages': {}, 'linux': inspect_linux(args.linux_source, output)}
    all_drivers = defaultdict(list)
    for name, inp in [('ASUS_1823', args.asus), ('UNi_180a_1823', args.uni180), ('UNi_181a_1825', args.uni181)]:
        print(f'[{name}] extracting and hashing...')
        root = collect(inp.resolve(), output / name, extractor)
        files = list(root.rglob('*'))
        interesting = []
        for f in sorted(files):
            if not f.is_file() or f.suffix.lower() not in {'.sys', '.inf', '.cat'}: continue
            rec = {'file': str(f.relative_to(root)), 'size': f.stat().st_size, 'sha256': digest(f)}
            if f.suffix.lower() == '.sys':
                rec['PE'] = pe_info(f)
                rec['strings_present'] = scan_sample(f)
                all_drivers[f.name.lower()].append((name, rec))
            interesting.append(rec)
        manifest['packages'][name] = {'source': str(inp), 'sha256_source': digest(inp) if inp.is_file() else None,
                                      'file_count_extracted': len(files), 'driver_files': interesting}
    cross = {}
    for filename, group in all_drivers.items():
        unique = {x[1]['sha256'] for x in group}
        cross[filename] = {'drivers': [{'package': pkg, 'sha256': rec['sha256'], 'size': rec['size']}
                                       for pkg, rec in group], 'all_byte_identical': len(unique) == 1}
    manifest['identical_binaries'] = cross
    (output / 'driver_manifest.json').write_text(json.dumps(manifest, indent=2))
    md = ['# STX driver package comparison', '', 'Static analysis only. A binary hash mismatch is NOT evidence of changed switching.',
          '', '| Driver filename | Packages | Byte-identical? |', '|---|---|---|']
    for name, group in sorted(cross.items()):
        md.append(f"| {name} | {', '.join(r['package'] for r in group['drivers'])} | {group['all_byte_identical']} |")
    md.extend(['', '## Timing/delay-related PE imports (presence only, not proof of use during switching)', ''])
    for pkg, info in manifest['packages'].items():
        md.append('### ' + pkg)
        for file in info['driver_files']:
            if file['file'].lower().endswith('.sys'):
                md.append(f"- `{file['file']}` SHA256 `{file['sha256']}`, delay imports {file['PE'].get('delay_related_imports', [])}")
    md.extend(['', '## Linux routing function', '', '```json', json.dumps(manifest['linux'], indent=2), '```',
               '', '## Interpretation', '',
               '- If ASUS 1823 and UNi 180a 1823 kernel driver binaries are byte-identical, their kernel-level output-switching code is identical; configuration/UI differences may still affect behavior.',
               '- If they differ, use Ghidra to trace the three-way STX control to its GPIO and I2C writes. The mismatch alone does not demonstrate an anti-pop sequence.',
               '- The presence of a KeDelayExecutionThread import does not prove it is called by the switching routine.',
               '- Do not install or run any downloaded Windows driver on Linux.', ''])
    (output / 'comparison_report.md').write_text('\n'.join(md))
    print('Report:', output / 'comparison_report.md')
    print('Manifest:', output / 'driver_manifest.json')
    return 0
if __name__ == '__main__':
    sys.exit(main())
