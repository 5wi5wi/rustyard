# Installs Rustyard, the app store for applications written in Rust, on Windows.
#
#   irm https://rustyard.store/install.ps1 | iex
#
# It downloads the newest Rustyard setup for this PC (x64 or ARM64) from
# GitHub, checks its SHA-256 and runs it with --silent. The setup does the
# installing: Rustyard goes to %LOCALAPPDATA%\Programs\Rustyard, the Start
# menu, Installed apps and your PATH. Everything stays in your user account:
# no administrator rights are needed.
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

        $temp = Join-Path $env:TEMP ('rustyard-install-' + [Guid]::NewGuid().ToString('N'))
        New-Item -ItemType Directory -Path $temp | Out-Null
        # The name must keep its "setup" word: that is what makes rustyard.exe install itself.
        $setup = Join-Path $temp "rustyard-$arch-pc-windows-msvc-setup.exe"
        $url = "https://github.com/rustyardorg/rustyard/releases/latest/download/rustyard-$arch-pc-windows-msvc-setup.exe"
        Write-Host "Downloading the newest Rustyard setup ($arch)..."
        Invoke-WebRequest -Uri $url -OutFile $setup -UseBasicParsing
        Invoke-WebRequest -Uri "$url.sha256" -OutFile "$setup.sha256" -UseBasicParsing

        # sha256sum format: the hash, spaces, the file name. -ne ignores case.
        # An empty file reads as $null; the quotes make it ''.
        $expected = ("$(Get-Content -Path "$setup.sha256" -Raw)".Trim() -split '\s+')[0]
        if (-not $expected) {
            throw 'The checksum file for the download is empty, so the setup cannot be checked. Nothing was installed. If a new version came out just now, try again.'
        }
        $actual = (Get-FileHash -Path $setup -Algorithm SHA256).Hash
        if ($actual -ne $expected) {
            throw "The download does not match its checksum (expected $expected, got $actual). Nothing was installed. If a new version came out just now, try again."
        }
        Write-Host 'Checksum OK. Installing...'

        & $setup --silent
        if ($LASTEXITCODE -ne 0) {
            throw "The Rustyard setup failed (exit code $LASTEXITCODE). See https://github.com/rustyardorg/rustyard/releases/latest"
        }
        Write-Host 'Rustyard is installed. Open it from the Start menu, or run `rustyard` in a new terminal.'
    } finally {
        $ProgressPreference = $oldProgress
        if ($temp -and (Test-Path $temp)) {
            Remove-Item -Path $temp -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
}
