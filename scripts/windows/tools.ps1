# Builds the programs Dive hears with, from the source of one release each, into native\windows: whisper, crispasr or listen.
param([Parameter(Mandatory)][ValidateSet('whisper', 'crispasr', 'listen')][string]$what)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-Location "$PSScriptRoot\..\.."
$out = "$PWD\native\windows"
$src = "$env:TEMP\dive-$what"
Remove-Item $src, "$out\$what" -Recurse -Force -ErrorAction SilentlyContinue
New-Item $src, "$out\$what" -ItemType Directory -Force | Out-Null

function Get-Sure($url, $file, $sha) {
    curl.exe -sSfL --retry 5 -o $file $url
    if ((Get-FileHash $file).Hash -ne $sha) { throw "$url is not the file it was" }
}

if ($what -eq 'listen') {
    $lib = 'sherpa-onnx-v2.0.4-win-x64-static-MT-Release-lib.tar.bz2'
    Get-Sure "https://github.com/k2-fsa/sherpa-onnx/releases/download/v2.0.4/$lib" "$src\$lib" 'E20324F24F74EFD6977B7B17BD21F0304E019C49F57F03FC81B40302C29A2BE3'
    $env:SHERPA_ONNX_ARCHIVE_DIR = $src
    $env:CARGO_TARGET_DIR = "$src\target"
    Push-Location native\listen-windows
    cargo build --release --locked
    Pop-Location
    Copy-Item "$src\target\release\listen.exe" "$out\listen"
    return
}

$repo, $tag, $commit, $more, $target = @{
    whisper  = 'ggml-org/whisper.cpp', 'v1.9.5', 'd1be6fde11ac6e0407606b4e42fe72d34add8037', @('-DWHISPER_BUILD_TESTS=OFF'), @('whisper-server', 'whisper-cli')
    crispasr = 'CrispStrobe/CrispASR', 'v0.8.61', '1c8cfaab997d4bec962faa0079798219f3af62b8', @('-DCRISPASR_BUILD_TESTS=OFF', '-DCRISPASR_OPUS=OFF', '-DCRISPASR_AMR=OFF'), @('crispasr-cli')
}[$what]
git -c advice.detachedHead=false clone -q --depth 1 --branch $tag "https://github.com/$repo.git" "$src\src"
if ((git -C "$src\src" rev-parse HEAD) -ne $commit) { throw "$tag is not the commit it was" }
git -C "$src\src" submodule -q update --init --depth 1

$sdk = 'C:\VulkanSDK\1.4.370.0'
if (-not (Test-Path "$sdk\Bin\glslc.exe")) {
    Get-Sure 'https://sdk.lunarg.com/sdk/download/1.4.370.0/windows/vulkan_sdk.exe' "$src\sdk.exe" '05B984F7279C82B5E4CEE9DB326ADE1F759230FA07A37F5F1F486F158F3A4102'
    Start-Process "$src\sdk.exe" -ArgumentList '--accept-licenses', '--default-answer', '--confirm-command', 'install' -Wait
}
$env:VULKAN_SDK = $sdk
$vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -property installationPath
cmd /c "`"$vs\VC\Auxiliary\Build\vcvars64.bat`" >nul && set" | Where-Object { $_ -match '^[^=]+=' } | ForEach-Object { $k, $v = $_ -split '=', 2; Set-Item "env:$k" $v }

# Each kind of processor and the graphics card are parts of their own, picked when it starts: it works on every PC, and as fast as that one can.
cmake -S "$src\src" -B "$src\build" -G Ninja -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=ON -DGGML_BACKEND_DL=ON -DGGML_NATIVE=OFF -DGGML_CPU_ALL_VARIANTS=ON -DGGML_VULKAN=ON -DGGML_OPENMP=OFF @more
cmake --build "$src\build" --target @target
Get-ChildItem "$src\build\bin" -Include *.exe, *.dll -Recurse | Copy-Item -Destination "$out\$what"
Get-ChildItem "$env:VCToolsRedistDir\x64\Microsoft.VC*.CRT\*" -Include msvcp140.dll, vcruntime140.dll, vcruntime140_1.dll | Copy-Item -Destination "$out\$what"
Get-Content "$src\src\LICENSE", "$src\src\THIRD_PARTY_NOTICES.txt" -ErrorAction SilentlyContinue | Set-Content "$out\$what\license.txt"
Get-ChildItem "$out\$what" | Format-Table Name, Length
