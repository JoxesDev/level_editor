param(
    [string]$ProjectPath = (Join-Path $env:USERPROFILE 'MusicGame2Ds'),
    [string]$OutputPath = (Join-Path $PSScriptRoot 'unity-preview\MusicGamePreview.exe')
)
$ErrorActionPreference = 'Stop'
if (-not (Test-Path -LiteralPath (Join-Path $ProjectPath 'Assets\Scenes\Game.unity'))) {
    throw "No se encontró el proyecto del juego en $ProjectPath. Usa -ProjectPath."
}
if (-not (Get-Command unity -ErrorAction SilentlyContinue)) {
    throw 'La CLI unity no está en PATH. Abre el proyecto en Unity y agrega su CLI al PATH.'
}
Write-Host 'Compilando scripts del juego en el Unity Editor abierto...'
$compile = (& unity recompile --project-path $ProjectPath --format json | Out-String | ConvertFrom-Json)
if ($LASTEXITCODE -ne 0 -or -not $compile.success) { throw ($compile | ConvertTo-Json -Depth 10) }
# Domain reload can briefly remove Pipeline's registration after compilation.
for ($attempt = 0; $attempt -lt 8; $attempt++) {
    $ready = (& unity status --project-path $ProjectPath --until-ready --timeout 20 --format json | Out-String | ConvertFrom-Json)
    if ($LASTEXITCODE -eq 0 -and $ready.success) { break }
    # "Reloading Domain" is Unity's temporary progress dialog, not a question.
    $transientReload = $ready.errors.code -contains 'STATUS_NO_INSTANCES' -or
        ($ready.data.instances.blockedBy.dialogs.title -match '^Compiling Scripts(?:\s|\(|\.|$)') -or
        ($ready.data.instances.blockedBy.dialogs.title -match '^Reloading Domain(?:\s|\(|\.|$)') -or
        ($ready.data.instances.blockedBy.dialogs.title -match '^Hold on(?:\s|\.|$)')
    if (-not $transientReload) { throw ($ready | ConvertTo-Json -Depth 10) }
    Start-Sleep -Seconds 1
}
if (-not $ready.success) { throw ($ready | ConvertTo-Json -Depth 10) }
$syncFolder = Join-Path $PSScriptRoot '.sync'
New-Item -ItemType Directory -Path $syncFolder -Force | Out-Null
$evalPath = Join-Path $syncFolder 'build-native-preview.cs'
$literalOutput = $OutputPath.Replace('"', '""')
Set-Content -LiteralPath $evalPath -Encoding utf8 -Value ('LevelEditorPreviewBuild.BuildAt(@"' + $literalOutput + '"); return "Preview compilada";')
Write-Host 'Generando Player con la escena Game, sus recursos y efectos...'
$build = (& unity command script eval_file --caller plugin --skill unity-cli --project-path $ProjectPath $evalPath --timeout 600 --format json | Out-String | ConvertFrom-Json)
if ($LASTEXITCODE -ne 0 -or -not $build.success -or -not $build.data.result.success) {
    throw ($build | ConvertTo-Json -Depth 12)
}
Write-Host "Player listo: $OutputPath"
Write-Host 'Abre el editor Rust > Previsualización > Iniciar Unity.'
