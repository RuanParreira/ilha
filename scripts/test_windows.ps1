$ErrorActionPreference = 'Stop'
$installer = Join-Path $PSScriptRoot 'windows.ps1'
$tokens = $null
$errors = $null
[System.Management.Automation.Language.Parser]::ParseFile($installer, [ref]$tokens, [ref]$errors) | Out-Null
if ($errors.Count) { throw ($errors | Out-String) }

# Simular processos, sem encerrar programas reais nem modificar a instalacao.
$stopped = New-Object 'System.Collections.Generic.List[int]'
$owned = [pscustomobject]@{ Id = 101; Path = (Join-Path (Split-Path $PSScriptRoot -Parent) 'target\release\ilha-windows.exe') }
$owned | Add-Member -MemberType ScriptMethod -Name WaitForExit -Value { param($timeout) return $true }
$unrelated = [pscustomobject]@{ Id = 202; Path = 'C:\OutraAplicacao\ilha-windows.exe' }
function Get-Process {
    [CmdletBinding()]
    param([string] $Name)
    return @($owned, $unrelated)
}
function Stop-Process {
    [CmdletBinding()]
    param([int] $Id)
    $stopped.Add($Id)
}
& $installer stop
if ($stopped.Count -ne 1 -or $stopped[0] -ne 101) { throw 'O script tentou encerrar um processo fora da instalacao/projeto.' }
Write-Output 'OK: sintaxe PowerShell e encerramento limitado aos caminhos conhecidos.'
