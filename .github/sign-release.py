"""Checks a release before its list of packages gets signed, and signs it. Installed apps only take an update with this
signature.

For maintainers, on their own computer. Keep a copy of this file and of `maintainers` in a folder outside the
repository, and run that one. Whoever can change the repository can change the ones in it. Open a terminal there:

    python -I sign-release.py review 0.2.0 --repository D:/FerrisTube
        checks everything, and then gives GitHub the yes that it waits for. Never give it on the website, where a run
        that somebody else has made can look just the same.
    python -I sign-release.py sign 0.2.0 --repository D:/FerrisTube --key b.key
        signs by hand, for the day when the key at GitHub is lost or stolen.

It needs git, gpg and gh, and minisign for signing. minisign asks for the password itself, so this script never sees it.
It stops at every doubt. `check` and `sign-on-github` are for the workflow.
"""

import argparse
import base64
import difflib
import hashlib
import html
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path
from urllib.request import urlopen

# Otherwise Windows looks for programs in the current folder before all others. It counts for the programs that this
# starts, too.
os.environ['NoDefaultCurrentDirectoryInExePath'] = '1'
# Only this script gets to see them, and not the programs that it starts.
SECRET_KEY = os.environ.pop('UPDATE_KEY', '')
SECRET_PASSWORD = os.environ.pop('UPDATE_KEY_PASSWORD', '')

REPOSITORY = 'Deftu/FerrisTube'
WORKFLOW_FILE = '.github/workflows/release.yml'
WORKFLOW = f'{REPOSITORY}/{WORKFLOW_FILE}'
# Both wait for a maintainer's yes.
UPDATE_SIGNING, ANDROID_SIGNING = 'update-signing', 'android-signing'
# GitHub gives out everybody's public keys. Only those whose fingerprint is in `maintainers` count.
PUBLIC_KEYS = 'https://github.com/{}.gpg'
# The app takes a signature of either. The first one is at GitHub, the second one is the spare.
APP_KEYS = ['crates/ferristube-update/keys/a.pub', 'crates/ferristube-update/keys/b.pub']
APP_SOURCE = 'crates/ferristube-update/src/source.rs'
# Has the SHA-256 of the certificate for Android's packages. Signed with another one, they never look for updates.
ANDROID_SOURCE = 'crates/ferristube-phone-sys/src/android.rs'
# What decides how a release is made and signed.
OWN_FILES = ['.github/sign-release.py', '.github/maintainers']
RELEASE_FILES = ['.github']
# Beside this copy: every version that was looked at here, with its commit.
MEMORY = Path(__file__).with_name('checked-versions.txt')
# Everything up to this commit was looked at by hand. It's fixed here, as this release can still be changed on GitHub.
FIRST_CHECKED = '0.1.1'
FIRST_COMMIT = '3c3927f6cfb1fcec14f752749c499fdb89a60ef9'
# Older ones don't look for updates.
FIRST_WITH_UPDATES = '0.2.0'

LIST = 'update.json'
SIGNATURE = 'update.json.minisig'
SUMS = 'SHA256SUMS'
SOURCE = 'altstore.json'
# The app doesn't read longer ones.
LONGEST_LIST = 64 * 1024
LONGEST_SIGNATURE = 4096
ON_GITHUB = os.environ.get('GITHUB_ACTIONS') == 'true'


class Doubt(Exception):
    pass


# Told along with every doubt, so that nobody has to guess how far it got.
progress = 'Nothing was signed or changed.'


def note(text):
    print(f'  ok  {text}', flush=True)


def need(condition, text):
    if not condition:
        raise Doubt(text)


# Names and texts from elsewhere could hold signs that move the cursor and hide a line, or a command for GitHub's log.
def plain(text):
    text = ''.join(sign if sign.isprintable() or sign == '\n' else '?' for sign in text.replace('\t', '  '))
    return text.replace('::', ': :') if ON_GITHUB else text


def confirm(question, word):
    print()
    try:
        answer = input(f'{question} Type "{word}": ').strip()
    except EOFError:
        answer = ''
    need(answer == word, 'You said no.')


# What a person has to decide. On GitHub nobody can answer, so it goes to the page that the reviewer sees.
def decide(title, lines, advice, question):
    print(f'\n{title}\n')
    print('\n'.join(f'  {plain(line)}' for line in lines))
    print(f'\n{advice}')
    if not ON_GITHUB:
        confirm(question, 'yes')
        return
    print(f'::warning::{title}')
    text = html.escape('\n'.join(plain(line) for line in lines))
    summarize(f'### {title}\n\n<pre>\n{text}\n</pre>\n\n{advice}\n')


def summarize(text):
    page = os.environ.get('GITHUB_STEP_SUMMARY')
    if ON_GITHUB and page:
        with open(page, 'a', encoding='utf-8', newline='\n') as file:
            file.write(text + '\n')


def is_inside(path, folder):
    return path.resolve().is_relative_to(folder.resolve())


class Tools:
    # `folder` is an empty one, where nobody can have put anything.
    def __init__(self, repository, folder):
        self.repository = repository
        self.folder = folder
        self.environment = self.clean_environment()
        self.maintainers = self.read_maintainers()
        if not ON_GITHUB:
            self.environment['GH_TOKEN'] = self.find_token()

    def program(self, name):
        found = shutil.which(name)
        need(found, f"{name} isn't installed, or this window doesn't find it.")
        path = Path(found)
        is_safe = path.is_absolute() and not is_inside(path, self.repository)
        need(is_safe, f"{name} would start {found}, which is in the repository. Nothing in there may be started.")
        return found

    def clean_environment(self):
        # Settings that would lead gh somewhere else, or make it print what it sends.
        left_out = {'GH_HOST', 'GH_REPO', 'GH_DEBUG', 'DEBUG', 'GITHUB_TOKEN', 'GH_ENTERPRISE_TOKEN'}
        if not ON_GITHUB:
            left_out.add('GH_TOKEN')
        clean = {name: value for name, value in os.environ.items() if name.upper() not in left_out}
        keys = self.folder / 'gpg'
        keys.mkdir(mode=0o700)
        return clean | {'GH_PROMPT_DISABLED': '1', 'GNUPGHOME': keys.as_posix()}

    # By the fingerprint of their key. The keys go into an empty list of GPG's own, so that no others count.
    def read_maintainers(self):
        lines = Path(__file__).with_name('maintainers').read_text(encoding='utf-8').splitlines()
        found = {}
        for line in lines:
            if not line.strip() or line.startswith('#'):
                continue
            parts = re.fullmatch(r'([A-Za-z0-9-]{1,39}) ([0-9A-F]{40})', line.strip())
            need(parts, f'maintainers has a line that is no name and fingerprint: {plain(line)}')
            name, key = parts.groups()
            path = self.folder / 'maintainer.gpg'
            with urlopen(PUBLIC_KEYS.format(name), timeout=60) as answer:
                path.write_bytes(answer.read(1 << 20))
            self.run('gpg', '--batch', '--quiet', '--import', str(path))
            has_key = self.run('gpg', '--batch', '--list-keys', key).returncode == 0
            need(has_key, f"{name} doesn't have the key {key} on GitHub. It has to be in their settings there.")
            found[key] = name
        need(found, 'maintainers names nobody.')
        return found

    # gh can know several accounts, and only a maintainer's sees the draft.
    def find_token(self):
        for name in self.maintainers.values():
            answer = self.run('gh', 'auth', 'token', '--user', name)
            if answer.returncode == 0:
                return answer.stdout.decode().strip()
        raise Doubt("gh isn't signed in as a maintainer. Run `gh auth login` first.")

    def run(self, name, *arguments):
        command = [self.program(name), *arguments]
        return subprocess.run(
            command, cwd=self.folder, env=self.environment, stdin=subprocess.DEVNULL, capture_output=True
        )

    def run_git(self, *arguments):
        return self.run('git', '-C', str(self.repository), '--no-replace-objects', *arguments)

    def ask(self, what, name, *arguments):
        answer = self.run(name, *arguments)
        if answer.returncode != 0:
            reason = answer.stderr.decode(errors='replace').strip()
            raise Doubt(f'{what} failed.\n{plain(reason)}')
        return answer.stdout

    def git(self, what, *arguments):
        answer = self.run_git(*arguments)
        need(answer.returncode == 0, f'{what} failed.\n{plain(answer.stderr.decode(errors="replace").strip())}')
        return answer.stdout.decode(errors='replace')

    # Nothing if the file wasn't there.
    def file_at(self, commit, path):
        answer = self.run_git('cat-file', 'blob', f'{commit}:{path}')
        return answer.stdout.decode(errors='replace') if answer.returncode == 0 else None

    def github(self, what, *arguments):
        return json.loads(self.ask(what, 'gh', 'api', *arguments))


def number(version):
    parts = re.fullmatch(r'(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)', version)
    need(parts, f'"{version}" isn\'t a version such as 0.2.0.')
    return tuple(map(int, parts.groups()))


# Returns the commit that a maintainer has signed as this version, and who it was.
def signed_commit(tools, version):
    tag = f'v{version}'
    name = f'refs/tags/{tag}'
    there = tools.run_git('cat-file', '-t', name)
    need(there.returncode == 0, f'This computer has no tag {tag}. Run `git fetch --tags` first.')
    need(there.stdout.strip() == b'tag', f"The tag {tag} isn't signed.")

    # A signed tag of another version could be here under a new name.
    header = tools.git('Reading the tag', 'cat-file', 'tag', name).split('\n\n')[0]
    fields = dict(line.split(' ', 1) for line in header.splitlines() if ' ' in line)
    need(fields.get('tag') == tag, f'The tag {tag} was signed under another name: {plain(str(fields.get("tag")))}.')
    need(fields.get('type') == 'commit', f"The tag {tag} doesn't name a commit.")

    checked = tools.run_git('verify-tag', '--raw', name)
    words = [line.split() for line in checked.stderr.decode(errors='replace').splitlines()]
    words = [line[1:] for line in words if len(line) > 1 and line[0] == '[GNUPG:]']
    valid = [line for line in words if line[0] == 'VALIDSIG']
    good = [line for line in words if line[0] == 'GOODSIG']
    who = tools.maintainers.get(valid[0][-1]) if len(valid) == 1 else None
    is_right = checked.returncode == 0 and len(good) == 1 and who
    need(is_right, f"The signature of the tag {tag} isn't from a maintainer, or it's broken. Don't publish this.")
    return fields['object'], who


def check_tag(tools, version):
    tag = f'v{version}'
    commit, who = signed_commit(tools, version)
    here = tools.git('Reading the tag', 'rev-parse', f'refs/tags/{tag}').strip()
    online = tools.github('Asking GitHub for the tag', f'repos/{REPOSITORY}/git/ref/tags/{tag}')['object']['sha']
    need(here == online, f'GitHub has another tag {tag} than this computer. Somebody may have moved it.')
    cargo = tomllib.loads(tools.file_at(commit, 'Cargo.toml') or '')
    written = cargo['workspace']['package']['version']
    need(written == version, f'Cargo.toml says {written} at this tag, not {version}.')
    note(f'{who} signed the tag {tag}, and GitHub has the same one. It names the commit {commit[:7]}.')
    return commit


# The newest earlier version whose commits were looked at. Only what this computer remembers counts: whoever has the
# GitHub account can publish a draft that you refused, and a commit that you refused can bring along other keys.
def last_checked(version):
    lines = MEMORY.read_text(encoding='utf-8').split('\n') if MEMORY.is_file() else []
    checked = [line.split() for line in lines if line.strip()]
    earlier = [(number(name), name, commit) for name, commit in checked if number(name) < number(version)]
    if earlier:
        _, name, commit = max(earlier)
        return name, commit
    return FIRST_CHECKED, FIRST_COMMIT


def remember(version, commit):
    with MEMORY.open('a', encoding='utf-8', newline='\n') as file:
        file.write(f'{version} {commit}\n')


# GitHub remembers nothing of its own, so there it's the last version that is out.
def last_published(tools, published):
    newer = [version for version in published if number(version) > number(FIRST_CHECKED)]
    return (newer[-1], signed_commit(tools, newer[-1])[0]) if newer else (FIRST_CHECKED, FIRST_COMMIT)


# A tag only says that somebody signed the last commit, not that they know all the others below it.
def check_commits(tools, commit, newest, before):
    # Whether the signature is good, the fingerprint of its key, and who and what. None of them can hold a zero byte.
    form = '--format=%H%x00%G?%x00%GP%x00%an%x00%s'
    log = tools.git('Reading the commits', 'log', '-z', form, f'{before}..{commit}')
    # Git on Windows puts a line end of its own behind the fingerprint.
    parts = [part.strip() for part in log.split('\0')[:-1]]
    need(len(parts) % 5 == 0, "Git's list of commits can't be read.")
    commits = [parts[start : start + 5] for start in range(0, len(parts), 5)]
    strange = [entry for entry in commits if entry[1] not in ('G', 'U') or entry[2] not in tools.maintainers]
    if not strange:
        note(f'Maintainers signed all {len(commits)} commits since {newest}.')
        return
    lines = []
    for name, state, _, author, subject in strange:
        why = {'N': 'not signed', 'B': 'broken signature'}.get(state, "somebody else's signature")
        lines.append(f'{name[:10]}  {why}, by {author}: {subject}')
    decide(
        f"{len(strange)} of {len(commits)} commits since {newest} aren't signed by a maintainer",
        lines,
        'Look at each one with `git show` before you go on. Somebody could have slipped one in.',
        'Do you know all of these commits?',
    )


# Whoever changes these can change what the workflow does with the key.
def check_release_files(tools, commit, newest, before):
    changed = tools.git('Comparing', 'diff', '--name-status', '--no-renames', before, commit, '--', *RELEASE_FILES)
    if not changed.strip():
        note(f'Nothing in .github has changed since {newest}.')
        return
    lines = []
    for line in changed.strip().splitlines():
        text = tools.file_at(commit, line.split('\t', 1)[1]) or ''
        # A terminal can hide what stands between control signs, and other letters can look like ours.
        is_plain = re.fullmatch(r'[\t\n -~]*', text.replace('\r\n', '\n'))
        lines.append(line if is_plain else f'{line}  (has letters or signs that may not show in the diff)')
    decide(
        f'Files in .github have changed since {newest}',
        lines,
        f'They decide what happens to the key. Read `git diff {before[:10]} {commit[:10]} -- .github` first.',
        'Do you know all of these changes?',
    )


# This copy is the one that counts. The other one only shows whether there is a newer one, or a changed one.
def compare_copy(tools, commit):
    for path in OWN_FILES:
        name = Path(path).name
        theirs = tools.file_at(commit, path)
        need(theirs is not None, f'There is no {path} at this tag.')
        ours = Path(__file__).with_name(name).read_text(encoding='utf-8')
        if ours.splitlines() == theirs.splitlines():
            continue
        decide(
            f'Your copy of {name} differs from the one at the tag. Lines with + are only in the one at the tag',
            list(difflib.unified_diff(ours.splitlines(), theirs.splitlines(), 'yours', 'at the tag', lineterm='', n=2)),
            'If you know these changes, copy the new one over yours and start again. Yours still works, too.',
            'Go on with yours?',
        )
    note('The copy that you run was compared with the one at the tag.')


def find_published(tools):
    address = f'repos/{REPOSITORY}/releases?per_page=100'
    pages = tools.github('Asking GitHub for the releases', '--paginate', '--slurp', address)
    releases = [release for page in pages for release in page]
    published = [
        release['tag_name'][1:]
        for release in releases
        if not release['draft'] and not release['prerelease'] and re.fullmatch(r'v\d+\.\d+\.\d+', release['tag_name'])
    ]
    return releases, sorted(published, key=number)


def check_number(version, published):
    need(version not in published, f'{version} is published already.')
    if published:
        is_higher = number(version) > number(published[-1])
        need(is_higher, f"{version} isn't higher than {published[-1]}, which is out. Apps would ignore it.")
        note(f'{version} is higher than {published[-1]}, which is out.')


def find_draft(releases, version):
    found = [release for release in releases if release['tag_name'] == f'v{version}']
    need(found, f'GitHub has no draft for {version}. Did the "Release" workflow get that far?')
    need(all(release['draft'] for release in found), f'{version} is published already.')
    need(len(found) == 1, f'GitHub has {len(found)} drafts for {version}. Delete the wrong ones.')
    need(not found[0]['prerelease'], 'The draft is marked as a pre-release. Apps never hear of those.')
    return found[0]


def files_of(draft):
    files = {file['name']: file for file in draft['assets']}
    for name, file in files.items():
        need(file['state'] == 'uploaded', f'{name} was only uploaded in part. Run the failed job again.')
    return files


# What has to stay the same from the first look to the last.
def state_of(files):
    return {name: (file['id'], file['size'], file['digest']) for name, file in files.items() if name != SIGNATURE}


def load(tools, file):
    address = f'repos/{REPOSITORY}/releases/assets/{file["id"]}'
    need(file['size'] <= LONGEST_LIST, f'{file["name"]} is much too large.')
    data = tools.ask(f'Downloading {file["name"]}', 'gh', 'api', '-H', 'Accept: application/octet-stream', address)
    need(len(data) == file['size'], f"{file['name']} didn't arrive whole. Try again.")
    return data


def sum_of(tools, file):
    digest = file['digest']
    if digest:
        kind, _, value = digest.partition(':')
        need(kind == 'sha256', f'GitHub has another kind of checksum for {file["name"]}: {kind}.')
        return value
    # GitHub doesn't promise to have one.
    print(f'      GitHub has no checksum for {file["name"]}, so this downloads it.', flush=True)
    command = [tools.program('gh'), 'api', '-H', 'Accept: application/octet-stream']
    command.append(f'repos/{REPOSITORY}/releases/assets/{file["id"]}')
    pipes = {'stdin': subprocess.DEVNULL, 'stdout': subprocess.PIPE}
    with subprocess.Popen(command, cwd=tools.folder, env=tools.environment, **pipes) as download:
        value = hashlib.file_digest(download.stdout, 'sha256').hexdigest()
    need(download.returncode == 0, f'Downloading {file["name"]} failed.')
    return value


# For the three files that say what the others are. Returns the address of the run that made them.
def check_origin(tools, version, commit, files):
    runs = None
    for name in (LIST, SOURCE, SUMS):
        need(name in files, f'The draft has no {name}.')
        path = tools.folder / name
        path.write_bytes(load(tools, files[name]))
        question = [
            'attestation', 'verify', str(path), '--repo', REPOSITORY, '--signer-workflow', WORKFLOW,
            '--source-ref', f'refs/tags/v{version}', '--source-digest', commit, '--signer-digest', commit,
            '--deny-self-hosted-runners', '--format', 'json',
        ]  # fmt: skip
        # A bad connection gives the same exit code as a wrong file.
        for _ in range(2):
            answer = tools.run('gh', *question)
            if answer.returncode == 0:
                break
        need(
            answer.returncode == 0,
            f"GitHub doesn't prove that {name} comes from the release workflow at {commit[:7]}. The reason is below. "
            "If it's only the connection, try again later. Otherwise somebody may have changed the file, so don't "
            f"publish this.\n{plain(answer.stderr.decode(errors='replace').strip())}",
        )
        made = {
            entry['verificationResult']['signature']['certificate']['runInvocationURI'].split('/attempts/')[0]
            for entry in json.loads(answer.stdout)
        }
        runs = made if runs is None else runs & made
    need(len(runs) == 1, "The three lists don't come from one run of the workflow.")
    run = runs.pop()
    need(re.fullmatch(rf'https://github\.com/{REPOSITORY}/actions/runs/\d+', run), 'The run has an odd address.')
    note(f'{LIST}, {SOURCE} and {SUMS} come from the release workflow, run on that commit.')
    return run


def read_list(data, version):
    release = json.loads(data)
    need(release['version'] == version, f'{LIST} is for {release["version"]}, not for {version}.')
    packages = release['packages']
    need(packages, f'{LIST} has no packages.')
    names = [package['file'] for package in packages.values()]
    need(len(set(names)) == len(names), f'{LIST} names one file twice.')
    for kind, package in packages.items():
        name = package['file']
        # The app takes no other names. It doesn't install Flatpaks, whose file is named after the app's ID.
        is_ours = name.startswith('FerrisTube-') or kind == 'linux-flatpak'
        is_plain = re.fullmatch(r'[A-Za-z0-9._-]{1,120}', name)
        need(is_ours and is_plain, f'{LIST} has an odd file name for {kind}.')
        need(re.fullmatch(r'\d+(\.\d+)*', package.get('system', '0')), f'{LIST} has an odd system for {kind}.')
        need(re.fullmatch(r'[0-9a-f]{64}', package['sha256']), f'{LIST} has an odd checksum for {kind}.')
        need(type(package['size']) is int and package['size'] > 0, f'{LIST} has an odd size for {kind}.')
    return packages


def check_files(tools, version, files, packages):
    for kind, package in packages.items():
        name = package['file']
        need(name in files, f'{name} is in {LIST}, but not in the draft.')
        file = files[name]
        is_same = file['size'] == package['size'] and sum_of(tools, file) == package['sha256']
        need(is_same, f"{name} isn't the file that was built. Somebody may have replaced it. Don't publish this.")
    known = {package['file'] for package in packages.values()} | {LIST, SIGNATURE, SUMS, SOURCE}
    unknown = sorted(set(files) - known)
    need(not unknown, f"The draft has files that weren't built with it: {plain(', '.join(unknown))}.")

    lines = [line.split('  ', 1) for line in load(tools, files[SUMS]).decode().splitlines()]
    sums = {name: value for value, name in lines}
    expected = {package['file']: package['sha256'] for package in packages.values()}
    expected |= {name: sum_of(tools, files[name]) for name in (LIST, SOURCE)}
    need(sums == expected, f"{SUMS} doesn't fit the files in the draft.")

    offer = json.loads(load(tools, files[SOURCE]))['apps'][0]['versions'][0]
    iphone = packages['ios-arm64']
    address = f'https://github.com/{REPOSITORY}/releases/download/v{version}/{iphone["file"]}'
    fits = (offer['version'], offer['size'], offer['downloadURL']) == (version, iphone['size'], address)
    need(fits, f"{SOURCE} doesn't fit the iPhone app in the draft.")
    note(f'All {len(packages)} packages are the ones that were built, and nothing else is in the draft.')


# The keys that the app at this commit really uses, by the bytes that each of their signatures has too.
def read_keys(tools, commit):
    source = re.sub(r'//.*', '', tools.file_at(commit, APP_SOURCE) or '')
    lists = re.findall(r'\bKEYS\s*:[^=;]*=\s*&?\[(.*?)\]\s*;', source, re.DOTALL)
    need(len(lists) == 1, f"{APP_SOURCE} doesn't have one list of keys.")
    parts = [part.strip() for part in lists[0].split(',') if part.strip()]
    keys = {}
    for part in parts:
        named = re.fullmatch(r'include_str!\s*\(\s*"\.\./(keys/[a-z]+\.pub)"\s*\)', part)
        need(named, f"{APP_SOURCE} has a key that isn't one of the files in keys: {plain(part)}")
        path = f'crates/ferristube-update/{named[1]}'
        text = tools.file_at(commit, path)
        need(text is not None, f'There is no {path}, but the app wants it.')
        line = text.strip().splitlines()[-1].strip()
        need(line.startswith('RW'), f"{path} isn't a public key that `minisign -G -E` makes.")
        keys[base64.b64decode(line, validate=True)[2:10]] = (path, line)
    need(len(keys) == len(parts), 'The app has the same key twice, so there is no spare one.')
    return keys


def check_keys(tools, commit):
    keys = read_keys(tools, commit)
    paths = sorted(path for path, _ in keys.values())
    has = ', '.join(paths) or 'none'
    need(paths == APP_KEYS, f"The app at this tag doesn't use both keys, so it couldn't update. It has {has}.")
    note('The app has both public keys.')
    return keys


def read_certificate(tools, commit):
    source = re.sub(r'//.*', '', tools.file_at(commit, ANDROID_SOURCE) or '')
    found = re.findall(r'\bCERTIFICATE\s*:\s*\[u8;\s*32\]\s*=\s*\[(.*?)\]\s*;', source, re.DOTALL)
    need(len(found) == 1, f"{ANDROID_SOURCE} doesn't have one CERTIFICATE.")
    parts = [part.strip() for part in found[0].split(',') if part.strip()]
    is_right = len(parts) == 32 and all(re.fullmatch(r'0x[0-9a-fA-F]{2}', part) for part in parts)
    need(is_right, f'CERTIFICATE in {ANDROID_SOURCE} has to be 32 numbers such as 0x3f.')
    return ''.join(part[2:].lower() for part in parts)


def check_signature(tools, data_path, signature_path, comment, keys):
    lines = signature_path.read_text().splitlines()
    need(len(lines) == 4, 'minisign made another kind of signature than the app takes. Was the key made with `-G -E`?')
    signature = base64.b64decode(lines[1], validate=True)
    need(signature[:2] == b'ED', 'minisign made another kind of signature than the app takes.')
    identity = signature[2:10]
    names = ' or '.join(sorted(name for name, _ in keys.values()))
    need(identity in keys, f'This is another key than {names} in the source code.')
    path, key = keys[identity]
    question = ['-V', '-H', '-Q', '-P', key, '-m', str(data_path), '-x', str(signature_path)]
    answer = tools.ask('Checking the signature', 'minisign', *question)
    need(answer.decode().strip() == comment, 'The signature is for something else.')
    note(f'The signature is right. It fits {path}.')
    return identity


def sign_list(tools, secret, comment, password=None):
    path = tools.folder / f'{len(list(tools.folder.glob("*.minisig")))}.minisig'
    command = [tools.program('minisign'), '-S', '-s', str(secret), '-m', str(tools.folder / LIST), '-x', str(path)]
    # Without a password from GitHub, minisign asks the person.
    answer = {} if password is None else {'input': password + '\n', 'text': True, 'capture_output': True}
    done = subprocess.run([*command, '-t', comment], cwd=tools.folder, env=tools.environment, **answer)
    need(done.returncode == 0, "minisign didn't sign it. Was the password right?")
    need(path.is_file(), "minisign didn't write a signature.")
    return path


# Returns a file that the app reads: one whole signature after the other.
def make_signatures(tools, version, commit, keys, secrets, password=None):
    comment = f'FerrisTube {version}, commit {commit}'
    made = {}
    for secret in secrets:
        path = sign_list(tools, secret, comment, password)
        identity = check_signature(tools, tools.folder / LIST, path, comment, keys)
        need(identity not in made, 'You named the same key twice.')
        made[identity] = path.read_text().strip() + '\n'
    # The one of the first key goes first, as minisign itself only looks at that.
    ordered = [made[identity] for identity in sorted(made, key=lambda identity: keys[identity][0])]
    joined = ''.join(ordered).encode()
    need(len(joined) <= LONGEST_SIGNATURE, 'These are more signatures than the app reads.')
    path = tools.folder / SIGNATURE
    path.write_bytes(joined)
    return path, set(made)


# minisign only takes a key from a file. This one is in memory where the system has that, and gone right after.
def sign_with_secret(tools, make):
    is_there = SECRET_KEY.strip() and SECRET_PASSWORD
    need(is_there, 'The environment update-signing needs UPDATE_KEY and UPDATE_KEY_PASSWORD.')
    memory = Path('/dev/shm')
    handle, name = tempfile.mkstemp(dir=memory if memory.is_dir() else tools.folder)
    try:
        with os.fdopen(handle, 'w', encoding='utf-8', newline='\n') as file:
            file.write(SECRET_KEY.strip() + '\n')
        return make(Path(name))
    finally:
        Path(name).unlink()


# An app only knows the keys that it came with.
def check_older_apps(tools, published, signers):
    left_behind = []
    for version in published:
        if number(version) < number(FIRST_WITH_UPDATES):
            continue
        if not signers & set(read_keys(tools, signed_commit(tools, version)[0])):
            left_behind.append(version)
    if not left_behind:
        note('Every version that can update knows a key of this signature.')
        return
    decide(
        'Some versions know no key of this signature',
        left_behind,
        'Whoever still has one of them gets no update any more and has to install it by hand.',
        'Leave them behind?',
    )


def look_again(tools, draft, files):
    now = tools.github('Asking GitHub for the draft again', f'repos/{REPOSITORY}/releases/{draft["id"]}')
    need(now['draft'], 'Somebody has published the release in the meantime.')
    there = files_of(now)
    need(state_of(there) == state_of(files), "Somebody has changed the draft in the meantime. Don't publish this.")
    return now, there


def upload(tools, version, draft, files, signature):
    global progress
    look_again(tools, draft, files)
    progress = 'The signature may be in the draft already. Nothing is published.'
    command = ['release', 'upload', f'v{version}', str(signature), '--clobber', '-R', REPOSITORY]
    tools.ask('Uploading the signature', 'gh', *command)
    _, there = look_again(tools, draft, files)
    need(SIGNATURE in there, "The signature isn't in the draft.")
    is_same = load(tools, there[SIGNATURE]) == signature.read_bytes()
    need(is_same, 'GitHub has another signature than the one just made.')
    progress = 'The draft is signed, but not published.'
    note('The signature is in the draft.')


class Release:
    def __init__(self, tools, version):
        self.tools = tools
        self.version = version
        self.commit = check_tag(tools, version)
        self.releases, self.published = find_published(tools)
        check_number(version, self.published)

    # What the source code alone can tell.
    def check_source(self, newest, before):
        check_commits(self.tools, self.commit, newest, before)
        check_release_files(self.tools, self.commit, newest, before)
        if not ON_GITHUB:
            compare_copy(self.tools, self.commit)
        self.keys = check_keys(self.tools, self.commit)

    def check_draft(self):
        self.draft = find_draft(self.releases, self.version)
        self.files = files_of(self.draft)
        self.run = check_origin(self.tools, self.version, self.commit, self.files)
        packages = read_list((self.tools.folder / LIST).read_bytes(), self.version)
        check_files(self.tools, self.version, self.files, packages)

    # The key that is at GitHub.
    def first_key(self):
        return {identity: key for identity, key in self.keys.items() if key[0] == APP_KEYS[0]}


# The run that the tag has started, and what it waits for.
class Run:
    def __init__(self, tools, version, commit):
        self.tools = tools
        runs = self.find(f'head_sha={commit}')
        wanted = {'path': WORKFLOW_FILE, 'event': 'push', 'head_branch': f'v{version}', 'head_sha': commit}
        runs = [run for run in runs if all(run[name] == value for name, value in wanted.items())]
        need(runs, "GitHub has no run of the release workflow for this tag. It can take a minute until it's there.")
        # Pushing a tag once more starts another one, which takes the place of the one before.
        self.id = max(int(run['id']) for run in runs)
        self.page = f'https://github.com/{REPOSITORY}/actions/runs/{self.id}'
        address = f'repos/{REPOSITORY}/actions/runs/{self.id}/pending_deployments'
        waiting = tools.github('Asking what the run waits for', address)
        self.waiting = {entry['environment']['name']: entry for entry in waiting}

    def find(self, which):
        address = f'repos/{REPOSITORY}/actions/runs?{which}'
        pages = self.tools.github('Asking GitHub for the runs', '--paginate', '--slurp', address)
        return [run for page in pages for run in page['workflow_runs']]

    # A yes somewhere else could give the key to somebody else's workflow.
    def name_others(self):
        others = [run for run in self.find('status=waiting') if run['id'] != self.id]
        if others:
            print('\nOther runs wait for a yes, too. This is not about them, so leave them alone or reject them:')
        for run in others:
            what = f'{run["display_title"]}, from {run["head_branch"]} by {run["actor"]["login"]}'
            print(f'  {plain(what)}\n    https://github.com/{REPOSITORY}/actions/runs/{int(run["id"])}')

    def approve(self, name, version):
        entry = self.waiting[name]
        need(entry['current_user_can_approve'], f"You aren't a reviewer of {name}, so somebody else has to do this.")
        answer = json.dumps({
            'environment_ids': [entry['environment']['id']],
            'state': 'approved',
            'comment': f'Reviewed FerrisTube {version} with sign-release.py',
        })  # fmt: skip
        path = self.tools.folder / 'yes.json'
        path.write_text(answer, encoding='utf-8')
        address = f'repos/{REPOSITORY}/actions/runs/{self.id}/pending_deployments'
        self.tools.github('Giving the yes', '--method', 'POST', address, '--input', str(path))


def review(tools, version):
    global progress
    release = Release(tools, version)
    release.check_source(*last_checked(version))
    check_older_apps(tools, release.published, set(release.first_key()))
    run = Run(tools, version, release.commit)
    # Android's key is used before there is a draft. Until then, only the source code can be looked at.
    name = ANDROID_SIGNING if ANDROID_SIGNING in run.waiting else UPDATE_SIGNING
    if name == UPDATE_SIGNING:
        release.check_draft()
        need(release.run == run.page, 'The draft was made by another run of the workflow.')
        if name not in run.waiting and SIGNATURE in release.files:
            check_signed(tools, release)
            remember(version, release.commit)
            print('\nIt is signed already. Look at the notes of the draft and publish it on GitHub.')
            return
    need(name in run.waiting, f'The run waits for no yes at the moment. Look at it, and come back later:\n  {run.page}')
    run.name_others()
    print(f'\nEverything is right. This run waits for a yes to use {name}:\n  {run.page}')
    confirm(f'Let GitHub sign FerrisTube {version}?', version)
    if name == UPDATE_SIGNING:
        look_again(tools, release.draft, release.files)
    progress = 'The yes may be given already. Look at the run on GitHub.'
    run.approve(name, version)
    if name == ANDROID_SIGNING:
        print("\nGitHub signs Android's app now. Start this again when the run waits for the next yes.")
        return
    remember(version, release.commit)
    print(f'\nGitHub signs it now. When {SIGNATURE} is in the draft, look at the notes and publish it there.')


# What the app would do with the signature that is in the draft.
def check_signed(tools, release):
    path = tools.folder / SIGNATURE
    data = load(tools, release.files[SIGNATURE])
    need(len(data) <= LONGEST_SIGNATURE, 'The signature is longer than the app reads.')
    comment = f'FerrisTube {release.version}, commit {release.commit}'
    parts = re.split(r'(?m)^(?=untrusted comment:)', data.decode())[1:]
    need(parts, f"{SIGNATURE} in the draft holds no signature. Somebody may have put it there. Don't publish this.")
    for index, part in enumerate(parts):
        one = path.with_name(f'there-{index}.minisig')
        one.write_bytes(part.encode())
        check_signature(tools, tools.folder / LIST, one, comment, release.keys)


def sign_by_hand(tools, version, secrets):
    release = Release(tools, version)
    release.check_source(*last_checked(version))
    release.check_draft()
    confirm(f'Sign FerrisTube {version}?', version)
    signature, signers = make_signatures(tools, version, release.commit, release.keys, secrets)
    remember(version, release.commit)
    check_older_apps(tools, release.published, signers)
    upload(tools, version, release.draft, release.files, signature)
    print('\nNow look at the notes of the draft and publish it on GitHub.')


def check_on_github(tools, version):
    summarize(f'## FerrisTube {version}\n')
    release = Release(tools, version)
    need(release.commit == os.environ['GITHUB_SHA'], 'This run was started for another commit than the one of the tag.')
    release.check_source(*last_published(tools, release.published))
    check_older_apps(tools, release.published, set(release.first_key()))
    # The next job compares it with the key.
    with open(os.environ['GITHUB_OUTPUT'], 'a', encoding='utf-8', newline='\n') as file:
        file.write(f'certificate={read_certificate(tools, release.commit)}\n')
    summarize(
        'Never approve this on the website. A change to the workflow could make this page say anything. '
        'Run `sign-release.py review` on your own computer, which gives the yes. CONTRIBUTING.md says how.'
    )


def sign_on_github(tools, version):
    release = Release(tools, version)
    need(release.commit == os.environ['GITHUB_SHA'], 'This run was started for another commit than the one of the tag.')
    release.keys = check_keys(tools, release.commit)
    release.check_draft()
    here = f'https://github.com/{REPOSITORY}/actions/runs/{os.environ["GITHUB_RUN_ID"]}'
    need(release.run == here, 'The draft was made by another run of the workflow.')
    signature, _ = sign_with_secret(
        tools,
        lambda secret: make_signatures(tools, version, release.commit, release.first_key(), [secret], SECRET_PASSWORD),
    )
    upload(tools, version, release.draft, release.files, signature)
    summarize(f'FerrisTube {version} is signed. Look at the notes of the draft and publish it.')


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('command', choices=['review', 'sign', 'check', 'sign-on-github'])
    parser.add_argument('version', nargs='?', help='such as 0.2.0')
    parser.add_argument('--repository', type=Path, required=True, help='the folder with the source code')
    parser.add_argument('--key', type=Path, action='append', default=[], help='a secret key of minisign, for `sign`')
    choices = parser.parse_args()
    # Older ones look for programs in the current folder, whatever the variable above says.
    need(sys.version_info >= (3, 12), 'This needs Python 3.12 or later.')
    command, repository = choices.command, choices.repository.resolve()
    need((repository / '.git').exists(), f"{repository} isn't a repository.")
    version = (choices.version or '').removeprefix('v')
    number(version)
    secrets = [key.resolve() for key in choices.key]
    need(bool(secrets) == (command == 'sign'), '`sign` needs a --key, and nothing else does.')
    for key in secrets:
        need(key.is_file(), f'There is no file {key}.')
        need(not is_inside(key, repository), 'The key is inside the repository. Move it somewhere else first.')
    need(ON_GITHUB == (command not in ('review', 'sign')), f'`{command}` is not for here.')
    is_copy = ON_GITHUB or not is_inside(Path(__file__), repository)
    need(is_copy, 'This is the script from the repository. Copy it into a folder of your own and run that one.')

    with tempfile.TemporaryDirectory() as folder:
        tools = Tools(repository, Path(folder).resolve())
        if command == 'review':
            review(tools, version)
        elif command == 'sign':
            sign_by_hand(tools, version, secrets)
        elif command == 'check':
            check_on_github(tools, version)
        else:
            sign_on_github(tools, version)


if __name__ == '__main__':
    try:
        main()
    except Doubt as doubt:
        sys.exit(f'\nSTOPPED: {doubt}\n{progress}')
    except (KeyError, TypeError, ValueError, IndexError) as error:
        sys.exit(f'\nSTOPPED: An answer looks different than expected ({type(error).__name__}: {error}).\n{progress}')
    except OSError as error:
        sys.exit(f'\nSTOPPED: {error}\n{progress}')
    except KeyboardInterrupt:
        sys.exit(f'\nSTOPPED: You ended it.\n{progress}')
