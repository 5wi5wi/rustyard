# Installs Rustyard, the app store for applications written in Rust, on Windows.
#
#   irm https://rustyard.store/install.ps1 | iex
#
# It downloads the newest release for this PC (x64 or ARM64) from GitHub,
# checks its SHA-256, and runs `rustyard self install`, which copies Rustyard
# to %LOCALAPPDATA%\Programs\Rustyard, adds it to the Start menu, Installed
# apps and your PATH. Everything stays in your user account: no administrator
# rights are needed.
#
# To remove it: run `rustyard self uninstall`, or uninstall Rustyard from
# Settings > Apps > Installed apps.
#
# Source: https://github.com/rustyardorg/rustyard/blob/main/site/install.ps1

# A script block, so that an error stops this script with a message but leaves
# your PowerShell window open (`exit` would close it when run through iex).
& {
    $ErrorActionPreference = 'Stop'
    # The progress bar makes downloads in Windows PowerShell 5.1 very slow.
    $oldProgress = $ProgressPreference
    $ProgressPreference = 'SilentlyContinue'
    $temp = $null
    try {
        if ([Environment]::OSVersion.Platform -ne 'Win32NT') {
            throw 'This installer is for Windows. On macOS and Linux, see https://rustyard.store/get/'
        }
        if (-not [Environment]::Is64BitOperatingSystem) {
            throw 'Rustyard needs 64-bit Windows (x64 or ARM64); this is 32-bit Windows.'
        }
        $arch = 'x86_64'
        if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64' -or $env:PROCESSOR_ARCHITEW6432 -eq 'ARM64') {
            $arch = 'aarch64'
        }

        # Windows PowerShell 5.1 may not offer TLS 1.2, which GitHub requires.
        [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

        Write-Host 'Finding the newest Rustyard release...'
        $release = Invoke-RestMethod -Uri 'https://api.github.com/repos/rustyardorg/rustyard/releases/latest'
        $pattern = '^rustyard-v.+-' + $arch + '-pc-windows-msvc\.zip$'
        $asset = $release.assets | Where-Object { $_.name -match $pattern } | Select-Object -First 1
        if (-not $asset) {
            throw "Release $($release.tag_name) has no Windows $arch zip. See https://github.com/rustyardorg/rustyard/releases/latest"
        }

        $temp = Join-Path $env:TEMP ('rustyard-install-' + [Guid]::NewGuid().ToString('N'))
        New-Item -ItemType Directory -Path $temp | Out-Null
        $zip = Join-Path $temp $asset.name
        Write-Host "Downloading $($asset.name)..."
        Invoke-WebRequest -Uri $asset.browser_download_url -OutFile $zip -UseBasicParsing

        # Check the download against the published checksum.
        $actual = (Get-FileHash -Path $zip -Algorithm SHA256).Hash
        $expected = $null
        $sums = $release.assets | Where-Object { $_.name -eq ($asset.name + '.sha256') } | Select-Object -First 1
        if ($sums) {
            $sumsFile = Join-Path $temp $sums.name
            Invoke-WebRequest -Uri $sums.browser_download_url -OutFile $sumsFile -UseBasicParsing
            # sha256sum format: the hash, spaces, the file name.
            $expected = ((Get-Content -Path $sumsFile -Raw).Trim() -split '\s+')[0]
        } elseif ($asset.digest -and $asset.digest.StartsWith('sha256:')) {
            # GitHub's own digest of the uploaded file.
            $expected = $asset.digest.Substring('sha256:'.Length)
        }
        if ($expected) {
            # -ne ignores case, as hex digests should.
            if ($actual -ne $expected) {
                throw "The download does not match its checksum (expected $expected, got $actual). Nothing was installed."
            }
            Write-Host 'Checksum OK.'
        } else {
            Write-Warning 'This release publishes no checksum for the zip, so the download could not be checked.'
        }

        Write-Host 'Unpacking...'
        $unpacked = Join-Path $temp 'unpacked'
        Expand-Archive -Path $zip -DestinationPath $unpacked
        $exe = Get-ChildItem -Path $unpacked -Recurse -Filter 'rustyard.exe' | Select-Object -First 1
        if (-not $exe) {
            throw "$($asset.name) holds no rustyard.exe."
        }

        Write-Host 'Installing...'
        & $exe.FullName self install
        if ($LASTEXITCODE -ne 0) {
            throw "rustyard self install failed (exit code $LASTEXITCODE)."
        }
    } finally {
        $ProgressPreference = $oldProgress
        if ($temp -and (Test-Path $temp)) {
            Remove-Item -Path $temp -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
}
