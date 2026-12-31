# 准备发版：改版本号 → 更新 Cargo.lock → 提交 → 打标签。不会推送，推送后 GitHub Actions 自动打包发布。
# 用法：powershell -NoProfile -File scripts/release.ps1 0.2.0

param([Parameter(Mandatory = $true)][string]$Version)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$Version = $Version -replace '^v', ''
if ($Version -notmatch '^\d+\.\d+\.\d+(-[0-9A-Za-z.]+)?$') {
    Write-Host "版本号格式不对：$Version（例如 0.2.0 或 0.2.0-beta.1）" -ForegroundColor Red
    exit 1
}
$changes = git status --porcelain
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
if ($changes) {
    Write-Host '工作区有未提交的改动，请先提交或暂存' -ForegroundColor Red
    exit 1
}

$tag = "v$Version"
$existing = git tag --list $tag
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
if ($existing) {
    Write-Host "标签 $tag 已存在" -ForegroundColor Red
    exit 1
}

# 只替换 [workspace.package] 里的 version
$path = Join-Path $root 'Cargo.toml'
$lines = [System.IO.File]::ReadAllLines($path)
$inSection = $false
for ($i = 0; $i -lt $lines.Length; $i++) {
    $t = $lines[$i].Trim()
    if ($t -match '^\[.*\]$') { $inSection = ($t -eq '[workspace.package]'); continue }
    if ($inSection -and $t -match '^version\s*=') { $lines[$i] = "version = `"$Version`""; break }
}
[System.IO.File]::WriteAllLines($path, $lines, (New-Object System.Text.UTF8Encoding $false))

& cargo update --workspace --offline
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

git add Cargo.toml Cargo.lock
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
git commit -m "chore(release): $tag"
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
# 显式传入说明，启用 tag.gpgSign 时沿用用户的签名设置，无需交互式编辑器。
git tag -m "Echo $Version" $tag
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host ''
Write-Host "已提交并打好标签 v$Version。确认无误后推送：" -ForegroundColor Green
Write-Host "    git push origin main v$Version"
