#requires -Version 7.0
<#
Contrôle du MSI final, sans installation ni exécution de son contenu.
Fournir le SHA-256 de la fabrication et un répertoire neuf contenant les
sept fichiers extraits du même MSI par 7-Zip, avec leurs identifiants WiX.
Toute erreur ou preuve manquante interrompt le contrôle. Aucun réglage de
Microsoft Defender n'est modifié. Ses mesures de protection restent actives.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Msi,
    [Parameter(Mandatory)][ValidatePattern('\A[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,5}\z')][string]$Version,
    [Parameter(Mandatory)][ValidatePattern('\A[0-9a-fA-F]{64}\z')][string]$Sha256,
    [Parameter(Mandatory)][string]$Extracted
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$reference = Join-Path $root 'scripts\self-update.ps1'
& (Join-Path $root 'pilot\tools\Test-RustAppsPackage.ps1') @PSBoundParameters -ReferenceScript $reference
