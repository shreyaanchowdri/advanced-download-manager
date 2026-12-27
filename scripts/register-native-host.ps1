param(
    [Parameter(Mandatory=$true)]
    [string]$HostExePath,
    [Parameter(Mandatory=$false)]
    [string]$ChromeExtensionId = "REPLACE_WITH_EXTENSION_ID"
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

Set-Content -Path $ChromiumJsonPath -Value $ChromiumManifest -Encoding UTF8
Set-Content -Path $FirefoxJsonPath -Value $FirefoxManifest -Encoding UTF8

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
