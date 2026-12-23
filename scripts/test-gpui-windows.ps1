# Only run on the disposable Windows release runner. Installation changes HKCU.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:INSTALL_TEST_RUNNER -ne 'github-hosted') {
    throw 'Requires an isolated GitHub-hosted runner'
}
$version = node scripts/version.mjs
$installer = "target/release/bundle/nsis/CompressO_${version}_x64-setup.exe"
$dir = Join-Path $env:RUNNER_TEMP 'CompressO install test'
$target = 'x86_64-pc-windows-msvc'
$files = @{
    'CompressO.exe' = "target/$target/release/CompressO.exe"
    'compresso-cli.exe' = "binaries/compresso-cli-$target.exe"
    'bin/compresso.exe' = "binaries/compresso-cli-$target.exe"
    'tool-bundle/manifest.json' = 'tool-bundle/manifest.json'
    'tool-bundle/tools.tar.lrz' = 'tool-bundle/tools.tar.lrz'
    'tool-bundle/bootstrap/lrzip.exe' = 'tool-bundle/bootstrap/lrzip.exe'
    'THIRD_PARTY_NOTICES.md' = 'THIRD_PARTY_NOTICES.md'
}
foreach ($flags in @("/S /D=$dir", '/P /UPDATE')) {
    $process = Start-Process -FilePath $installer -ArgumentList $flags -Wait -PassThru
    if ($process.ExitCode -ne 0) { throw "Installer exited with $($process.ExitCode)" }
    foreach ($item in $files.GetEnumerator()) {
        $installed = Join-Path $dir $item.Key
        if ((Get-FileHash $installed).Hash -ne (Get-FileHash $item.Value).Hash) {
            throw "Installed file mismatch for $installed"
        }
    }
}
& "$dir/bin/compresso.exe" --help
if ($LASTEXITCODE -ne 0) { throw 'Installed CLI failed' }
$process = Start-Process -FilePath "$dir/uninstall.exe" -ArgumentList "/S _?=$dir" -Wait -PassThru
if ($process.ExitCode -ne 0 -or (Test-Path "$dir/CompressO.exe")) { throw 'Uninstall failed' }
