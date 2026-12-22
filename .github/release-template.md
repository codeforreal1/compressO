## CompressO {{version}}

{{changelog}}

### Choose your download

Download one installer from **Assets** below. On Linux, run the matching command from the folder where you saved the file.

| Platform | File or install command |
| --- | --- |
| macOS · Apple Silicon | `CompressO_{{version}}_aarch64.dmg` |
| macOS · Intel | `CompressO_{{version}}_x64.dmg` |
| Windows · x64 | `CompressO_{{version}}_x64.exe` |
| Debian / Ubuntu · x86-64 | `sudo apt install ./CompressO_{{version}}_amd64.deb` |
| Fedora · x86-64 | `sudo dnf install ./CompressO_{{version}}_x86_64.rpm` |
| Arch Linux · x86-64 | `sudo pacman -U ./compresso-bin-{{archVersion}}-1-x86_64.pkg.tar.zst` |
| Linux AppImage · x86-64 | `chmod +x CompressO_{{version}}_amd64.AppImage && ./CompressO_{{version}}_amd64.AppImage` |

For DEB, RPM and Arch updates, download the newer package and run the corresponding command again. The Arch recipe archive, `compresso-bin-{{version}}-aur.tar.gz`, contains the build instructions and metadata. The installable package ends in `.pkg.tar.zst`.

If you installed via Homebrew, run `brew upgrade --cask codeforreal1/tap/compresso` once the cask has been updated.
