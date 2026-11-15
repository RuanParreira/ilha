param(
    [ValidateSet('install', 'start', 'stop', 'uninstall')]
    [string] $Action = 'install',
    [switch] $StartOnLogin
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ($env:OS -ne 'Windows_NT') { throw 'Este script requer Windows.' }
if ($StartOnLogin -and $Action -ne 'install') { throw 'Use -StartOnLogin somente com install.' }

$projectRoot = Split-Path -Parent $PSScriptRoot
$installDirectory = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'Programs\Ilha'
$executable = Join-Path $installDirectory 'ilha-windows.exe'
$releaseBinary = Join-Path $projectRoot 'target\release\ilha-windows.exe'
$buildPaths = @($releaseBinary, (Join-Path $projectRoot 'target\debug\ilha-windows.exe'))
$menuShortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'Ilha.lnk'
$loginShortcut = Join-Path ([Environment]::GetFolderPath('Startup')) 'Ilha.lnk'

function Stop-Island([string[]] $Paths) {
    foreach ($process in @(Get-Process -Name 'ilha-windows' -ErrorAction SilentlyContinue)) {
        if ($Paths -contains $process.Path) {
            Stop-Process -Id $process.Id -ErrorAction Stop
            if (-not $process.WaitForExit(5000)) { throw 'A ilha anterior ainda esta encerrando.' }
        }
    }
}

function Write-Shortcut([string] $Path) {
    $shell = New-Object -ComObject WScript.Shell
    $shortcut = $shell.CreateShortcut($Path)
    $shortcut.TargetPath = $executable
    $shortcut.WorkingDirectory = $installDirectory
    $shortcut.Description = 'Ilha dinamica'
    $shortcut.Save()
}

switch ($Action) {
    'install' {
        # Binarios de desenvolvimento precisam parar antes da recompilacao;
        # a instalacao existente segue ativa ate o novo arquivo estar pronto.
        Stop-Island $buildPaths
        $cargoCommand = Get-Command cargo -ErrorAction SilentlyContinue
        $cargo = if ($cargoCommand) { $cargoCommand.Source } else { Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe' }
        if (-not (Test-Path -LiteralPath $cargo -PathType Leaf)) { throw 'Rust/Cargo nao encontrado. Instale Rust antes de atualizar a ilha.' }
        & $cargo build --release -p ilha-windows --locked --manifest-path (Join-Path $projectRoot 'Cargo.toml')
        if ($LASTEXITCODE -ne 0) { throw 'A compilacao falhou; a instalacao anterior foi preservada.' }
        New-Item -ItemType Directory -Path $installDirectory -Force | Out-Null
        $pendingBinary = Join-Path $installDirectory 'ilha-windows.exe.new'
        Copy-Item -LiteralPath $releaseBinary -Destination $pendingBinary -Force
        Stop-Island @($executable)
        Move-Item -LiteralPath $pendingBinary -Destination $executable -Force
        Write-Shortcut $menuShortcut
        if ($StartOnLogin) { Write-Shortcut $loginShortcut }
        Start-Process -FilePath $executable -WorkingDirectory $installDirectory -WindowStyle Hidden
        Write-Output "Ilha instalada/atualizada em $installDirectory. Abra pelo menu Iniciar."
    }
    'start' {
        if (-not (Test-Path -LiteralPath $executable -PathType Leaf)) { throw 'Instale primeiro: .\scripts\windows.ps1 install' }
        Start-Process -FilePath $executable -WorkingDirectory $installDirectory -WindowStyle Hidden
    }
    'stop' { Stop-Island ($buildPaths + @($executable)) }
    'uninstall' {
        Stop-Island @($executable)
        # Remover somente os arquivos conhecidos; dados e preferencias ficam.
        foreach ($path in @($executable, (Join-Path $installDirectory 'ilha-windows.exe.new'), $menuShortcut, $loginShortcut)) {
            if (Test-Path -LiteralPath $path -PathType Leaf) { Remove-Item -LiteralPath $path }
        }
    }
}
