# Native Windows CPU decoder with synthetic speech. No microphone, user profile or AI provider.
$ErrorActionPreference = 'Stop'
$root = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid().ToString())
New-Item $root -ItemType Directory | Out-Null
try {
    $revision = 'c2e03f26442ab2e4b9e14c3919a85eede2f86d84'
    foreach ($name in @('en-ru-uk.tzf.gz','silero_vad.onnx.gz')) {
        Invoke-WebRequest -UseBasicParsing -MaximumRedirection 0 -TimeoutSec 120 -Uri "https://raw.githubusercontent.com/dkaraush/tinyasr/$revision/models/$name" -OutFile (Join-Path $root $name)
    }
    # Fixed synthetic fixture, no requirement for installed voices on Windows Server.
    $pcm = Join-Path $root 'synthetic.pcm'
    $source = [IO.File]::OpenRead((Resolve-Path 'tools/fixtures/tinyasr/hello.s16le.gz'))
    $decoder = [IO.Compression.GZipStream]::new($source, [IO.Compression.CompressionMode]::Decompress)
    $out = [IO.File]::Create($pcm)
    try { $decoder.CopyTo($out) } finally { $out.Dispose(); $decoder.Dispose(); $source.Dispose() }
    # The example calls the production hash/size/atomic installation code before decoding.
    $text = cargo run --release --locked --manifest-path src-tauri/Cargo.toml -p evalvium-local-asr --example offline_smoke -- $root en $pcm
    if ($LASTEXITCODE -ne 0 -or ($text -join ' ') -notmatch '(?i)local speech recognition') { throw "Local ASR mismatch: $text" }
    Write-Output "Windows local ASR: $text"
} finally { Remove-Item -Recurse -Force -LiteralPath $root }
