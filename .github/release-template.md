<div align="center">
  <img width="100" height="100" src="https://github.com/codeforreal1/compressO/blob/{{revision}}/assets/images/logo.png?raw=true" alt="CompressO logo">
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

Download the file for your platform from **Assets** below. For a beta, install it manually. The in-app updater and Homebrew follow stable releases.

If you’re upgrading from 4.x, keep your app data in place. On first launch, let CompressO import your settings, presets and watched folders and verify its bundled tools.

For the latest stable version, visit the [website](https://compresso.codeforreal.com/#download) or [GitHub Releases](https://github.com/codeforreal1/compressO/releases/latest).

### Upgrade via Homebrew (macOS only)

To upgrade the stable Homebrew installation, run the following command.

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
