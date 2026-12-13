param(
    [ValidateSet('install', 'start', 'stop', 'uninstall', 'release')]
    [string] $Action = 'install',
    [switch] $StartOnLogin,
    [string] $Version
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ($env:OS -ne 'Windows_NT') { throw 'Este script requer Windows.' }
if ($StartOnLogin -and $Action -ne 'install') { throw 'Use -StartOnLogin somente com install.' }
if ($Version -and $Action -ne 'release') { throw 'Use -Version somente com release.' }
if ($Version -and $Version -notmatch '^\d+\.\d+\.\d+$') { throw 'Versao no formato MAIOR.MENOR.CORRECAO, por exemplo 0.2.0.' }

$projectRoot = Split-Path -Parent $PSScriptRoot
$installDirectory = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'Programs\Ilha'
$executable = Join-Path $installDirectory 'ilha-windows.exe'
$releaseBinary = Join-Path $projectRoot 'target\release\ilha-windows.exe'
$buildPaths = @($releaseBinary, (Join-Path $projectRoot 'target\debug\ilha-windows.exe'))
$menuShortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'Ilha.lnk'
$loginShortcut = Join-Path ([Environment]::GetFolderPath('Startup')) 'Ilha.lnk'

function Stop-Island([string[]] $Paths) {
    # Pede para a ilha encerrar sozinha (ela tira o icone da bandeja); Stop-Process fica de reserva.
    # O pedido vai a todas as ilhas: so quando todas as abertas sao destes caminhos.
    $running = @(Get-Process -Name 'ilha-windows' -ErrorAction SilentlyContinue)
    if ($running.Count -gt 0 -and -not ($running | Where-Object { $Paths -notcontains $_.Path })) {
        if (-not ('Ilha.Win32' -as [type])) {
            Add-Type -Namespace Ilha -Name Win32 -MemberDefinition @'
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern uint RegisterWindowMessage(string name);
[DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hwnd, uint msg, IntPtr wparam, IntPtr lparam);
'@
        }
        [void][Ilha.Win32]::PostMessage([IntPtr]0xFFFF, [Ilha.Win32]::RegisterWindowMessage('IlhaEncerrar'), [IntPtr]::Zero, [IntPtr]::Zero)
        $running | Wait-Process -Timeout 3 -ErrorAction SilentlyContinue
    }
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

function Get-Cargo {
    $command = Get-Command cargo -ErrorAction SilentlyContinue
    $path = if ($command) { $command.Source } else { Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe' }
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw 'Rust/Cargo nao encontrado. Instale Rust antes de compilar a ilha.' }
    $path
}

switch ($Action) {
    'install' {
        # Binarios de desenvolvimento precisam parar antes da recompilacao;
        # a instalacao existente segue ativa ate o novo arquivo estar pronto.
        Stop-Island $buildPaths
        & (Get-Cargo) build --release --locked --manifest-path (Join-Path $projectRoot 'Cargo.toml')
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
    'release' {
        # A versao fica so em Cargo.toml; o instalador a le do .exe.
        $cargo = Get-Cargo
        $manifest = Join-Path $projectRoot 'Cargo.toml'
        if ($Version) {
            $text = [IO.File]::ReadAllText($manifest)
            $text = ([regex] '(?m)^version = "[^"]*"').Replace($text, "version = `"$Version`"", 1)
            [IO.File]::WriteAllText($manifest, $text)
            # Atualiza so a versao do proprio pacote no Cargo.lock.
            & $cargo update --workspace --offline --manifest-path (Join-Path $projectRoot 'Cargo.toml')
            if ($LASTEXITCODE -ne 0) { throw 'Nao foi possivel atualizar o Cargo.lock.' }
        }
        Stop-Island $buildPaths
        & $cargo build --release --locked --manifest-path (Join-Path $projectRoot 'Cargo.toml')
        if ($LASTEXITCODE -ne 0) { throw 'A compilacao falhou.' }
        $iscc = @((Get-Command iscc -ErrorAction SilentlyContinue | ForEach-Object Source),
            (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe'),
            (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe')) |
            Where-Object { $_ -and (Test-Path -LiteralPath $_ -PathType Leaf) } | Select-Object -First 1
        if (-not $iscc) { throw 'Inno Setup 6 nao encontrado: winget install JRSoftware.InnoSetup' }
        & $iscc /Q (Join-Path $projectRoot 'installer.iss')
        if ($LASTEXITCODE -ne 0) { throw 'O instalador nao foi gerado.' }
        $current = (Get-Item -LiteralPath $releaseBinary).VersionInfo.ProductVersion
        $installer = Join-Path $projectRoot "target\installer\IlhaSetup-$current.exe"
        Write-Output "Instalador: $installer"
        Write-Output "Depois de testar, commitar e criar a tag windows-v$current, publique:"
        Write-Output "  gh release create windows-v$current `"$installer`" --title `"Ilha para Windows $current`" --notes `"...`""
    }
    'uninstall' {
        Stop-Island @($executable)
        # Remover somente os arquivos conhecidos; dados e preferencias ficam.
        foreach ($path in @($executable, (Join-Path $installDirectory 'ilha-windows.exe.new'), $menuShortcut, $loginShortcut)) {
            if (Test-Path -LiteralPath $path -PathType Leaf) { Remove-Item -LiteralPath $path }
        }
    }
}
