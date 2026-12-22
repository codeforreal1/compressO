<div align="center">
  <img width="100" height="100" src="https://github.com/codeforreal1/compressO/blob/main/public/logo.png?raw=true" alt="CompressO logo">
  <h1 align="center">CompressO</h1>
</div>

- `CompressO_{{version}}_aarch64.dmg` — Macs with Apple silicon
- `CompressO_{{version}}_x64.dmg` — Macs with Intel processors
- `CompressO_{{version}}_x64.exe` — Windows (x64)
- `CompressO_{{version}}_amd64.deb` — Debian and Ubuntu (x86-64)
- `CompressO_{{version}}_amd64.AppImage` — Portable Linux build (x86-64)
- `CompressO_{{version}}_x86_64.rpm` — Fedora (x86-64)
- `compresso-bin-{{archVersion}}-1-x86_64.pkg.tar.zst` — Arch Linux (x86-64)
- `compresso-bin-{{version}}-aur.tar.gz` — Arch Linux build recipe and metadata

### Upgrade

Download the latest build for your platform from the [website](https://compresso.codeforreal.com/#download) or the [GitHub releases page](https://github.com/codeforreal1/compressO/releases) and install it.

### Upgrade via Homebrew (macOS only)

If you installed CompressO via Homebrew, run the following command to upgrade.

```
brew upgrade --cask codeforreal1/tap/compresso
```

If you see the error `It seems the App source '/Applications/CompressO.app' is not there.`, reinstall the cask.

```
brew uninstall --cask --force compresso
brew install --cask codeforreal1/tap/compresso
```

# Changelog

<details>
<summary>View full changelog</summary>

{{changelog}}

</details>
