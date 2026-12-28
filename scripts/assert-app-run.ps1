function Assert-HkosAppRun {
    param([string]$Transcript, [string[]]$Commands, [bool]$Complete)
    $errors = [System.Collections.Generic.List[string]]::new()
    if (!$Complete) { $errors.Add('Incomplete command sequence or missing final prompt') }
    foreach ($fault in [regex]::Matches($Transcript,'(?m)^.*HKOS_(?:USER_FAULT|KERNEL_FAULT|PANIC|WIN(?:32)?_(?:IMPORT_REFUSED|EXEC_REFUSED|UNIMPLEMENTED))[^\r\n]*')) {
        $errors.Add($fault.Value.Trim())
    }
    $offset = 0
    foreach ($cmd in $Commands) {
        $path = ($cmd -split ' ')[0]
        $name = [IO.Path]::GetFileName($path)
        $launch = [regex]::Match($Transcript.Substring($offset),'(?m)^HKOS_(?:WIN|LINUX)_EXEC pid=(\d+) path='+[regex]::Escape($path)+'(?=\s|$)')
        if (!$launch.Success) { $errors.Add("Missing launch for $name"); continue }
        $offset += $launch.Index + $launch.Length
        $exit = [regex]::Match($Transcript.Substring($offset),'(?m)^HKOS_PROCESS_EXIT pid='+$launch.Groups[1].Value+' name='+[regex]::Escape($name)+' code=(-?\d+)\s*$')
        if (!$exit.Success) { $errors.Add("Missing exit for $name"); continue }
        $offset += $exit.Index + $exit.Length
        if ($exit.Groups[1].Value -ne '0') { $errors.Add("$name exited with code "+$exit.Groups[1].Value) }
    }
    if ($errors.Count) { throw ($errors -join [Environment]::NewLine) }
}
