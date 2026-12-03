
function ParseLineloftWorkspace {
    $metadata = cargo metadata --no-deps --offline | ConvertFrom-Json
    $env:LINELOFT_WORKSPACE = $metadata.workspace_root
    $env:RELEASE_VERSION = $metadata.packages | Where-Object { $_.name -eq "lineloft" } | Select-Object -ExpandProperty version
}
