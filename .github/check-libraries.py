"""Looks for known security holes in the libraries of every Cargo.lock, with `cargo deny` and the settings in deny.toml.

    python .github/check-libraries.py

It needs cargo-deny 0.22.3, which you get with `cargo install --locked cargo-deny@0.22.3`.
"""

import json
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CRATES_IO = 'registry+https://github.com/rust-lang/crates.io-index'


def read(*command):
    return subprocess.run(command, cwd=ROOT, check=True, stdout=subprocess.PIPE, encoding='utf-8').stdout


# `cargo deny` only compares libraries from crates.io, and our changed copies in `vendor` come from a folder. So they get
# back the origin that they once had.
def with_origin(text):
    vendor = ROOT / 'vendor'
    copies = [
        package for package in json.loads(text)['packages'] if Path(package['manifest_path']).is_relative_to(vendor)
    ]
    for package in copies:
        origin = f'{CRATES_IO}#{package["name"]}@{package["version"]}'
        text = text.replace(json.dumps(package['id']), json.dumps(origin))
        package['id'] = origin
    metadata = json.loads(text)
    ids = {package['id'] for package in copies}
    for package in metadata['packages']:
        if package['id'] in ids:
            package['source'] = CRATES_IO
    return metadata, sorted(package['name'] for package in copies)


def check(lock, folder):
    manifest = (ROOT / lock).with_name('Cargo.toml')
    text = read('cargo', 'metadata', '--format-version', '1', '--locked', '--manifest-path', str(manifest))
    metadata, copies = with_origin(text)
    path = folder / 'metadata.json'
    path.write_text(json.dumps(metadata), encoding='utf-8')
    print(f'\n== {lock}: {len(metadata["packages"])} libraries', flush=True)
    if copies:
        print(f'   with our own copies of {", ".join(copies)}', flush=True)
    command = ['cargo', 'deny', '--config', str(ROOT / 'deny.toml'), '--metadata-path', str(path), 'check']
    # `cargo tree -i` shows who uses a library, much shorter. One of our copies has never been on crates.io.
    command += ['--hide-inclusion-graph', '--allow', 'index-failure']
    # An entry in deny.toml that nothing needs any more is only worth a word for the app itself.
    if lock != 'Cargo.lock':
        command += ['--allow', 'advisory-not-detected']
    return subprocess.run([*command, 'advisories'], cwd=ROOT).returncode == 0


def main():
    locks = read('git', 'ls-files', '--', 'Cargo.lock', '*/Cargo.lock').splitlines()
    with tempfile.TemporaryDirectory() as folder:
        results = {lock: check(lock, Path(folder)) for lock in locks}
    print()
    for lock, is_fine in results.items():
        print(f'{"fine" if is_fine else "PROBLEM"}: {lock}')
    if not all(results.values()):
        sys.exit('\nCONTRIBUTING.md says what to do, under "Known holes in libraries".')


if __name__ == '__main__':
    main()
