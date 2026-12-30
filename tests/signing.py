"""Exercise the real shell control flow with stand-ins for macOS services."""
from hashlib import sha1
from pathlib import Path
import os
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
A = sha1(b"leaf-a").hexdigest().upper()
B = sha1(b"leaf-b").hexdigest().upper()

CODESIGN = r'''#!/bin/bash
set -eu
target=${!#}
cert=leaf-a
if [[ -f "$target/leaf" ]]; then cert=$(cat "$target/leaf"); fi
if [[ "$1" == --force ]]; then
  echo "$3" >> "$HOME/signed"
  if [[ "$target" != *.dmg ]]; then
    if [[ "$3" == "$A" ]]; then echo leaf-a > "$target/leaf"; else echo leaf-b > "$target/leaf"; fi
  fi
  [[ "$scenario" != sign_error ]]
  exit
fi
if [[ "$1" == --verify ]]; then
  [[ "$scenario" != verify_error ]]
  exit
fi
if [[ "$1" == -dvv ]]; then
  if [[ "$cert" == adhoc ]]; then echo Signature=adhoc; else echo 'Authority=Local'; fi
  exit 0
fi
[[ "$1" == -d && "$2" == --arch ]]
case "$4" in
  --extract-certificates=*)
    if [[ "$scenario" == split && "$3" == x86_64 ]]; then cert=leaf-b; fi
    if [[ "$cert" != adhoc ]]; then printf '%s' "$cert" > "${4#*=}0"; fi ;;
  -r-)
    req='identifier "local.wheelkit.mouse"'
    if [[ "$scenario" == changed ]]; then req=changed; fi
    if [[ "$scenario" == split_req && "$3" == x86_64 ]]; then req=changed; fi
    echo "designated => $req" >&2 ;;
  *) exit 7 ;;
esac
'''


class Signing(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix='WheelKit signing ')
        self.addCleanup(tmp.cleanup)
        self.home = Path(tmp.name)
        self.pin = self.home / 'Library/Application Support/WheelKit/signing-2.0.1'
        self.log = self.home / 'signed'
        self.installed = self.home / 'Applications/WheelKit.app'
        self.app = self.home / 'Workspace/WheelKit.app'
        self.bundle(self.app)
        self.bin = self.home / 'bin'
        self.bin.mkdir()
        self.mock('uname', 'echo Darwin')
        self.mock('lipo', 'echo "arm64 x86_64"')
        self.mock('security', 'cat "$HOME/identities"')
        self.mock('PlistBuddy', 'case "$2" in *Identifier) echo local.wheelkit.mouse;; *) cat "$(dirname "$3")/version";; esac')
        self.mock('codesign', CODESIGN)
        self.keys(A)
        script = (ROOT / 'scripts/sign.sh').read_text()
        self.mock('sign', script.replace('export PATH=', 'export PATH="$HOME/bin":')
                  .replace('/usr/libexec/PlistBuddy', 'PlistBuddy')
                  .replace('installed=/Applications', 'installed=$HOME/Applications'))

    def mock(self, name, source):
        path = self.bin / name
        path.write_text(source if source.startswith('#!') else '#!/bin/bash\n' + source + '\n')
        path.chmod(0o755)

    def bundle(self, app, version='2.0.1', leaf='adhoc'):
        binary = app / 'Contents/MacOS/WheelKit'
        binary.parent.mkdir(parents=True, exist_ok=True)
        binary.touch(mode=0o755)
        seal = app / 'Contents/_CodeSignature/CodeResources'
        seal.parent.mkdir(exist_ok=True)
        seal.touch()
        (app / 'Contents/version').write_text(version)
        (app / 'leaf').write_text(leaf)

    def keys(self, *ids):
        (self.home / 'identities').write_text(''.join(
            f'  {n}) {key} "WheelKit Local Code Signing"\n'
            for n, key in enumerate(ids, 1)))

    def sign(self, *args, ok=True, scenario='', identity=''):
        env = dict(os.environ, HOME=str(self.home), TMPDIR=str(self.home),
                   A=A, scenario=scenario, WHEELKIT_SIGN_IDENTITY=identity)
        r = subprocess.run([self.bin / 'sign', *(args or [self.app])],
                           capture_output=True, text=True, env=env)
        self.assertEqual(r.returncode == 0, ok, r.stderr + r.stdout)

    def test_bootstrap_then_update_with_duplicate_name(self):
        self.sign()
        saved = self.pin.read_bytes()
        self.assertEqual(self.pin.stat().st_mode & 0o777, 0o600)
        self.keys(B, A)
        self.bundle(self.app, '2.1.0')
        self.sign()
        self.sign('--verify', self.app)
        self.assertEqual(self.log.read_text().splitlines(), [A, A])
        self.assertEqual(self.pin.read_bytes(), saved)

    def test_existing_release_selects_exact_key(self):
        self.bundle(self.installed, leaf='leaf-b')
        self.keys(A, B)
        self.bundle(self.app, '3.0.0')
        self.sign()
        self.assertEqual(self.log.read_text().strip(), B)

    def test_reject_temporary_wrong_version_and_rotation(self):
        self.sign('--pin', self.app, ok=False)
        self.bundle(self.app, '2.0.2', 'leaf-a')
        self.sign('--pin', self.app, ok=False)
        self.sign(ok=False)
        self.assertFalse(self.pin.exists())
        self.bundle(self.app, leaf='leaf-a')
        self.sign('--pin', self.app)
        self.bundle(self.app, leaf='leaf-b')
        self.sign('--pin', self.app, ok=False)
        self.sign('--verify', self.app, ok=False)
        self.assertTrue(self.pin.read_text().startswith(A))
        self.assertFalse(self.log.exists())

    def test_no_fallback_or_override(self):
        self.keys()
        self.sign(ok=False)
        self.keys(A, B)
        self.sign(ok=False)
        self.assertFalse(self.log.exists())
        self.bundle(self.app, leaf='leaf-a')
        self.sign('--pin', self.app)
        self.keys(B)
        self.sign(ok=False)
        self.keys(A, B)
        self.sign(ok=False, identity=B)
        self.sign(ok=False, identity='-')
        self.assertFalse(self.log.exists())

    def test_no_pin_on_failed_or_inconsistent_signature(self):
        for scenario in ('sign_error', 'verify_error', 'split', 'split_req'):
            self.bundle(self.app)
            self.sign(ok=False, scenario=scenario)
            self.assertFalse(self.pin.exists())

    def test_requirement_and_dmg(self):
        self.sign()
        self.sign('--verify', self.app, scenario='changed', ok=False)
        self.sign(scenario='changed', ok=False)
        image = self.home / 'WheelKit.dmg'
        image.touch()
        self.sign('--sign-dmg', image)
        self.assertEqual(self.log.read_text().splitlines(), [A, A, A])
        self.sign('--sign-dmg', image, scenario='verify_error', ok=False)


if __name__ == '__main__':
    unittest.main()
