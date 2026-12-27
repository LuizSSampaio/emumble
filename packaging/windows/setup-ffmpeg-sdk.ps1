$ErrorActionPreference = "Stop"

if (-not $env:FFMPEG_URL) { throw "FFMPEG_URL is required" }
if (-not $env:FFMPEG_CACHE_DIR) { throw "FFMPEG_CACHE_DIR is required" }
$cacheHit = $env:FFMPEG_CACHE_HIT -eq "true"

if (-not $cacheHit) {
    $archive = Join-Path ([System.IO.Path]::GetTempPath()) "ffmpeg-win64.zip"
    & curl.exe -fsSL --retry 3 --retry-delay 2 --retry-connrefused -o $archive $env:FFMPEG_URL
    if ($LASTEXITCODE -ne 0) {
        throw "failed to download FFmpeg Windows SDK from $env:FFMPEG_URL"
    }
    if (Test-Path $env:FFMPEG_CACHE_DIR) {
        Remove-Item -Recurse -Force $env:FFMPEG_CACHE_DIR
    }
    New-Item -ItemType Directory -Force -Path $env:FFMPEG_CACHE_DIR | Out-Null
    Expand-Archive -Path $archive -DestinationPath $env:FFMPEG_CACHE_DIR -Force
    Remove-Item -Force $archive
}

$ffmpegDir = Get-ChildItem -Path $env:FFMPEG_CACHE_DIR -Directory -Recurse | Where-Object {
    (Test-Path (Join-Path $_.FullName "include\libavutil")) -and
    (Test-Path (Join-Path $_.FullName "lib"))
} | Select-Object -First 1

if (-not $ffmpegDir) {
    throw "could not locate FFmpeg include/libavutil and lib/ under $env:FFMPEG_CACHE_DIR"
}

"FFMPEG_DIR=$($ffmpegDir.FullName)" | Out-File -FilePath $env:GITHUB_ENV -Append -Encoding utf8
Write-Host "FFMPEG_DIR=$($ffmpegDir.FullName)"
