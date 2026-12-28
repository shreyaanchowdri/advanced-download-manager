param(
    [Parameter(Mandatory=$true)]
    [string]$HostExePath,
    [Parameter(Mandatory=$true)]
    [string]$ChromeExtensionId
)

$ErrorActionPreference = "Stop"

$ResolvedExe = (Resolve-Path $HostExePath).Path
$ManifestDir = Join-Path $env:LOCALAPPDATA "AdvancedDownloadManager\NativeMessaging"
New-Item -ItemType Directory -Force -Path $ManifestDir | Out-Null

$ChromiumManifest = @{
    name = "com.adm.native_host"
    description = "Advanced Download Manager Native Messaging Host"
    path = $ResolvedExe
    type = "stdio"
    allowed_origins = @("chrome-extension://$ChromeExtensionId/")
} | ConvertTo-Json

$FirefoxManifest = @{
    name = "com.adm.native_host"
    description = "Advanced Download Manager Native Messaging Host"
    path = $ResolvedExe
    type = "stdio"
    allowed_extensions = @("adm-extension@adm.local")
} | ConvertTo-Json

$ChromiumJsonPath = Join-Path $ManifestDir "com.adm.native_host.chromium.json"
$FirefoxJsonPath = Join-Path $ManifestDir "com.adm.native_host.firefox.json"

// Write without UTF-8 BOM (Set-Content -Encoding UTF8 writes BOM in PowerShell 5.1)
$utf8NoBom = New-Object System.Text.UTF8Encoding $false
[System.IO.File]::WriteAllText($ChromiumJsonPath, $ChromiumManifest, $utf8NoBom)
[System.IO.File]::WriteAllText($FirefoxJsonPath, $FirefoxManifest, $utf8NoBom)

# Register for Chrome, Edge, and Firefox under HKCU (no admin required)
$RegPaths = @(
    @{ Path = "HKCU:\Software\Google\Chrome\NativeMessagingHosts\com.adm.native_host"; Value = $ChromiumJsonPath },
    @{ Path = "HKCU:\Software\Microsoft\Edge\NativeMessagingHosts\com.adm.native_host"; Value = $ChromiumJsonPath },
    @{ Path = "HKCU:\Software\Mozilla\NativeMessagingHosts\com.adm.native_host"; Value = $FirefoxJsonPath }
)

foreach ($entry in $RegPaths) {
    New-Item -Path $entry.Path -Force | Out-Null
    Set-ItemProperty -Path $entry.Path -Name "(Default)" -Value $entry.Value
}

Write-Host "Registered ADM Native Messaging host for Chrome, Edge, and Firefox."
