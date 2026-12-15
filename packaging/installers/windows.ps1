<# Install pkmgr from a published GitHub release. #>
[CmdletBinding()]
param(
    [Parameter(ValueFromRemainingArguments = $true)]
    [string[]]$Arguments
)

$ErrorActionPreference = 'Stop'
$BinaryName = 'pkmgr'
$Repository = 'pkmgr/pkmgr'
$globalInstall = $false
$version = 'latest'
$showHelp = $false

for ($index = 0; $index -lt $Arguments.Count; $index++) {
    switch ($Arguments[$index]) {
        '--global' { $globalInstall = $true }
        '--user' { $globalInstall = $false }
        '--version' {
            $index++
            if ($index -ge $Arguments.Count) {
                [Console]::Error.WriteLine('Error: --version requires a value')
                exit 2
            }
            $version = $Arguments[$index]
        }
        '--help' { $showHelp = $true }
        '-h' { $showHelp = $true }
        default {
            [Console]::Error.WriteLine("Error: unknown option: $($Arguments[$index])")
            exit 2
        }
    }
}

function Write-Failure {
    param([string]$Message)
    [Console]::Error.WriteLine("Error: $Message")
    exit 1
}

if ($showHelp) {
    @'
Usage: windows.ps1 [--global] [--version VERSION] [--help]

Install pkmgr from a published release. User scope is the default.
--global requires an explicit request and an already elevated process.
'@ | Write-Output
    exit 0
}

if ($version -notmatch '^[A-Za-z0-9][A-Za-z0-9._-]*$') {
    Write-Failure 'invalid release version'
}

$architectureName = if ($env:PROCESSOR_ARCHITEW6432) {
    $env:PROCESSOR_ARCHITEW6432
} else {
    $env:PROCESSOR_ARCHITECTURE
}
$architecture = switch -Regex ($architectureName) {
    '^(AMD64|x86_64)$' { 'amd64'; break }
    '^(ARM64|AArch64)$' { 'arm64'; break }
    default { Write-Failure "unsupported architecture: $architectureName" }
}

if ($globalInstall) {
    $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
    $principal = [Security.Principal.WindowsPrincipal]::new($identity)
    if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
        Write-Failure 'global install requires an already elevated process; automatic elevation is disabled'
    }
    $installDirectory = Join-Path $env:ProgramFiles $BinaryName
    $pathScope = 'Machine'
} else {
    $installDirectory = Join-Path $env:LOCALAPPDATA "Programs\$BinaryName"
    $pathScope = 'User'
}

$tempRoot = Join-Path $env:LOCALAPPDATA 'Temp\pkmgr\pkmgr\runs'
$null = New-Item -ItemType Directory -Path $tempRoot -Force
$runDirectory = Join-Path $tempRoot ("pkmgr-{0}" -f [Guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $runDirectory

try {
    if ($version -eq 'latest') {
        $releaseUrl = "https://github.com/$Repository/releases/latest/download"
    } else {
        $releaseUrl = "https://github.com/$Repository/releases/download/$version"
    }
    $artifact = "$BinaryName-windows-$architecture.exe"
    $manifestPath = Join-Path $runDirectory 'sha256.txt'
    $binaryPath = Join-Path $runDirectory $artifact

    Add-Type -AssemblyName System.Net.Http
    $handler = [System.Net.Http.HttpClientHandler]::new()
    $handler.AllowAutoRedirect = $false
    $client = [System.Net.Http.HttpClient]::new($handler)
    try {
        foreach ($download in @(
            @{ Url = "$releaseUrl/sha256.txt"; Path = $manifestPath },
            @{ Url = "$releaseUrl/$artifact"; Path = $binaryPath }
        )) {
            $uri = [Uri]$download.Url
            if ($uri.Scheme -ne 'https') {
                Write-Failure 'refusing non-HTTPS download URL'
            }
            $redirects = 0
            while ($true) {
                $response = $client.GetAsync($uri).GetAwaiter().GetResult()
                if ($response.StatusCode -in @(
                    [Net.HttpStatusCode]::MovedPermanently,
                    [Net.HttpStatusCode]::Found,
                    [Net.HttpStatusCode]::SeeOther,
                    [Net.HttpStatusCode]::TemporaryRedirect,
                    [Net.HttpStatusCode]::PermanentRedirect
                )) {
                    $location = $response.Headers.Location
                    $response.Dispose()
                    $redirects++
                    if (-not $location -or $redirects -gt 10) {
                        Write-Failure 'invalid or excessive release redirect'
                    }
                    $uri = [Uri]::new($uri, $location)
                    if ($uri.Scheme -ne 'https') {
                        Write-Failure 'release redirect used a non-HTTPS URL'
                    }
                    continue
                }
                if (-not $response.IsSuccessStatusCode) {
                    $status = [int]$response.StatusCode
                    $response.Dispose()
                    Write-Failure "release download failed with HTTP status $status"
                }
                $bytes = $response.Content.ReadAsByteArrayAsync().GetAwaiter().GetResult()
                $response.Dispose()
                [IO.File]::WriteAllBytes($download.Path, $bytes)
                break
            }
        }
    } finally {
        $client.Dispose()
        $handler.Dispose()
    }

    $manifestMatches = @(Get-Content -LiteralPath $manifestPath | Where-Object {
        $_ -match '^([0-9A-Fa-f]{64})\s+\*?(.+)$' -and $Matches[2] -ceq $artifact
    })
    if ($manifestMatches.Count -ne 1) {
        Write-Failure "SHA-256 manifest has no unique entry for $artifact"
    }
    $manifestMatches[0] -match '^([0-9A-Fa-f]{64})\s+\*?(.+)$' | Out-Null
    $expectedHash = $Matches[1].ToLowerInvariant()
    $actualHash = (Get-FileHash -LiteralPath $binaryPath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actualHash -cne $expectedHash) {
        Write-Failure "SHA-256 verification failed for $artifact"
    }

    $null = New-Item -ItemType Directory -Path $installDirectory -Force
    $installedPath = Join-Path $installDirectory "$BinaryName.exe"
    Copy-Item -LiteralPath $binaryPath -Destination $installedPath -Force
    $currentPath = [Environment]::GetEnvironmentVariable('Path', $pathScope)
    $pathEntries = @($currentPath -split ';' | Where-Object { $_.TrimEnd('\') -ieq $installDirectory.TrimEnd('\') })
    if ($pathEntries.Count -eq 0) {
        $newPath = if ([string]::IsNullOrWhiteSpace($currentPath)) { $installDirectory } else { "$currentPath;$installDirectory" }
        [Environment]::SetEnvironmentVariable('Path', $newPath, $pathScope)
    }
    & $installedPath --version
    if ($LASTEXITCODE -ne 0) {
        Write-Failure 'installed binary did not pass its version check'
    }
    Write-Output "Installed $BinaryName to $installedPath"
} finally {
    if (Test-Path -LiteralPath $runDirectory) {
        Remove-Item -LiteralPath $runDirectory -Recurse
    }
}
