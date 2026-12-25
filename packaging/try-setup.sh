#!/bin/bash
# Makes the setup program again, from the update, and fails unless it is the same as the one in
# FILES, whether Microsoft signed that or not. In Git Bash.   packaging/try-setup.sh FILES
set -euo pipefail
cd "$(dirname "$0")/.."
name="BridgeCraft-$(python packaging/release.py version)-windows-x64"
mkdir -p target/BridgeCraft
tar -xzf "$1/$name.update.tar.gz" -C target/BridgeCraft
packaging/setup.sh again
python packaging/check.py setup "again/$name-setup.exe" "$1/$name-setup.exe"
echo "ok: the setup program is what its script makes"
# One byte of its steps, or another step, is noticed.
cp packaging/windows.nsi kept.nsi
sed -i 's/^SetDateSave off/SetDateSave off\nBrandingText "other"/' packaging/windows.nsi
packaging/setup.sh other
mv kept.nsi packaging/windows.nsi
if python packaging/check.py setup "other/$name-setup.exe" "$1/$name-setup.exe"; then echo "not so: another script is noticed"; exit 1; fi
