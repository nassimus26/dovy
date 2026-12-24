# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Installs the `dovy` command on Windows from a GitHub Release of
# nassimus26/dovy. In PowerShell:
#
#   irm https://dovy.cc/install.ps1 | iex
#
# It picks the archive for this machine (x64 or Arm64), checks it against
# the release's SHA256SUMS, puts dovy.exe in %USERPROFILE%\.dovy\bin and
# adds that folder to the user's Path. Running it again updates dovy.
#
# Environment: DOVY_VERSION (a tag such as v0.1.1, default: the latest
# release), DOVY_INSTALL_DIR (default: %USERPROFILE%\.dovy\bin),
# DOVY_NO_MODIFY_PATH=1 to leave the Path alone.

& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

    $repo = 'nassimus26/dovy'
    $version = if ($env:DOVY_VERSION) { $env:DOVY_VERSION } else { 'latest' }
    if ($version -ne 'latest' -and -not $version.StartsWith('v')) { $version = "v$version" }
    $dir = if ($env:DOVY_INSTALL_DIR) { $env:DOVY_INSTALL_DIR } else { Join-Path $HOME '.dovy\bin' }

    $onWindows = ($PSVersionTable.PSEdition -ne 'Core') -or $IsWindows
    if (-not $onWindows) {
        throw 'install.ps1 is for Windows. On macOS and Linux run: curl -fsSL https://dovy.cc/install.sh | sh'
    }

    $cpu = $env:PROCESSOR_ARCHITEW6432
    if (-not $cpu) { $cpu = $env:PROCESSOR_ARCHITECTURE }
    switch ($cpu) {
        'AMD64' { $arch = 'x64' }
        'ARM64' { $arch = 'arm64' }
        default { throw "No prebuilt dovy for $cpu; build it from source: https://dovy.cc/docs/01-getting-started.html" }
    }

    $target = "windows-$arch"
    $asset = "dovy-$target.zip"
    $base = if ($version -eq 'latest') {
        "https://github.com/$repo/releases/latest/download"
    } else {
        "https://github.com/$repo/releases/download/$version"
    }

    $tmp = Join-Path ([IO.Path]::GetTempPath()) ("dovy-" + [Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $tmp | Out-Null
    try {
        Write-Host "Downloading $asset ($version)"
        Invoke-WebRequest -UseBasicParsing -Uri "$base/$asset" -OutFile (Join-Path $tmp $asset)
        Invoke-WebRequest -UseBasicParsing -Uri "$base/SHA256SUMS" -OutFile (Join-Path $tmp 'SHA256SUMS')

        $expected = $null
        foreach ($line in Get-Content (Join-Path $tmp 'SHA256SUMS')) {
            $parts = $line -split '\s+', 2
            if ($parts.Count -eq 2 -and $parts[1].TrimStart('*') -eq $asset) { $expected = $parts[0].ToLowerInvariant() }
        }
        if (-not $expected) { throw "SHA256SUMS of $version does not list $asset" }
        $actual = (Get-FileHash -Algorithm SHA256 -Path (Join-Path $tmp $asset)).Hash.ToLowerInvariant()
        if ($expected -ne $actual) { throw "Checksum mismatch for $asset (expected $expected, got $actual)" }

        # Count this installation in dovy.cc's download statistics. The request
        # names the file and the version; the site keeps counters per day, file,
        # version and country, and no address. $env:DOVY_NO_STATS = 1 skips it,
        # and a failure here never stops the installation.
        if (-not $env:DOVY_NO_STATS) {
            try {
                Invoke-WebRequest -UseBasicParsing -TimeoutSec 5 -Uri "https://dovy.cc/download.php?count=1&f=$asset&v=$version" | Out-Null
            } catch { }
        }

        Expand-Archive -Path (Join-Path $tmp $asset) -DestinationPath $tmp -Force
        $exe = Join-Path $tmp "dovy-$target\dovy.exe"
        if (-not (Test-Path $exe)) { throw "$asset does not contain dovy-$target\dovy.exe" }

        New-Item -ItemType Directory -Force -Path $dir | Out-Null
        $dest = Join-Path $dir 'dovy.exe'
        # A running dovy.exe cannot be overwritten, but it can be renamed.
        if (Test-Path $dest) {
            $old = Join-Path $dir 'dovy.old.exe'
            Remove-Item -Force -ErrorAction SilentlyContinue $old
            Move-Item -Force $dest $old
        }
        Copy-Item $exe $dest
        Remove-Item -Force -ErrorAction SilentlyContinue (Join-Path $dir 'dovy.old.exe')

        $installed = & $dest --version
        Write-Host "Installed $installed in $dir"
    } finally {
        Remove-Item -Recurse -Force -ErrorAction SilentlyContinue $tmp
    }

    if ($env:DOVY_NO_MODIFY_PATH -ne '1') {
        $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
        $entries = if ($userPath) { $userPath -split ';' | Where-Object { $_ } } else { @() }
        if ($entries -notcontains $dir) {
            [Environment]::SetEnvironmentVariable('Path', (@($dir) + $entries) -join ';', 'User')
            Write-Host "Added $dir to your Path; open a new terminal to use it."
        }
        if (($env:Path -split ';') -notcontains $dir) { $env:Path = "$dir;$env:Path" }
    }

    if (-not (Get-Command link.exe -ErrorAction SilentlyContinue) -and -not (Get-Command clang -ErrorAction SilentlyContinue)) {
        Write-Host ''
        Write-Host 'dovy links programs with the Visual Studio Build Tools ("Desktop development with C++") or LLVM:'
        Write-Host '  winget install Microsoft.VisualStudio.2022.BuildTools'
    }
    Write-Host ''
    Write-Host 'Next: dovy new hello; cd hello; dovy run'
}
