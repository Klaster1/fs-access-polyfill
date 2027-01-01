# Signs the extension on addons.mozilla.org as unlisted, which publishes nothing, and opens the signed .xpi in
# Firefox to install it. GitHub Actions signs the releases; this is for a version of your own.
#
# AMO API credentials (https://addons.mozilla.org/developers/addon/api/key/), the first match wins:
#   1. $env:WEB_EXT_API_KEY and $env:WEB_EXT_API_SECRET
#   2. ~\.amo-credentials.xml, which Windows encrypts for your account. Save it once:
#        Get-Credential -Message 'AMO: user name = JWT issuer, password = JWT secret' | Export-Clixml ~\.amo-credentials.xml
# AMO signs each version once.

$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')

$credentialFile = Join-Path $HOME '.amo-credentials.xml'
if (-not ($env:WEB_EXT_API_KEY -and $env:WEB_EXT_API_SECRET)) {
    if (-not (Test-Path $credentialFile)) { throw 'No AMO credentials. See the top of scripts/sign.ps1.' }
    $credential = Import-Clixml $credentialFile
    $env:WEB_EXT_API_KEY = $credential.UserName
    $env:WEB_EXT_API_SECRET = $credential.GetNetworkCredential().Password
}

npm run build
if ($LASTEXITCODE) { throw 'The build failed.' }

$started = Get-Date
npx web-ext sign --channel unlisted --source-dir dist/extension --artifacts-dir dist/signed
if ($LASTEXITCODE) { throw 'AMO did not sign the extension.' }

$xpi = Get-ChildItem dist/signed -Filter *.xpi | Where-Object LastWriteTime -ge $started | Select-Object -First 1
Write-Host "Signed: $($xpi.FullName)"
& (Join-Path $env:ProgramFiles 'Mozilla Firefox\firefox.exe') $xpi.FullName
