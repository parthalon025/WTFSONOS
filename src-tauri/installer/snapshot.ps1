# The part of an acceptance snapshot that only Windows can read. Changes nothing and needs no
# administrator. acceptance.mjs runs it and reads the JSON it prints.
param(
    # What the registry search looks for, in key names, value names and data. Not $Name: PowerShell
    # ignores case, and the loops below use $name.
    [string]$SearchFor = 'wtfsonos'
)
$ErrorActionPreference = 'Stop'
# Without this, Windows PowerShell mangles names that are not plain ASCII.
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)

$registry = @{}

function ConvertTo-Text($data) {
    if ($data -is [byte[]]) { return [BitConverter]::ToString($data) }
    return [string]$data
}

# Startup entries, value by value.
$run = 'Software\Microsoft\Windows\CurrentVersion'
foreach ($path in @(
        "HKCU:\$run\Run", "HKCU:\$run\RunOnce",
        "HKCU:\$run\Explorer\StartupApproved\Run", "HKCU:\$run\Explorer\StartupApproved\StartupFolder",
        "HKLM:\$run\Run", "HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run")) {
    if (-not (Test-Path $path)) { continue }
    $key = Get-Item $path
    foreach ($name in $key.GetValueNames()) {
        $registry["$path | $name"] = ConvertTo-Text $key.GetValue($name, $null, 'DoNotExpandEnvironmentNames')
    }
}

# Keys that an app adds one child to: installed programs and notification senders.
foreach ($path in @(
        'HKCU:\Software',
        "HKCU:\$run\Uninstall",
        'HKCU:\Software\Classes\AppUserModelId',
        "HKCU:\$run\Notifications\Settings",
        "HKCU:\$run\PushNotifications\Backup")) {
    if (-not (Test-Path $path)) { continue }
    foreach ($name in (Get-Item $path).GetSubKeyNames()) { $registry["$path\$name"] = 'key' }
}

# Windows keeps one key per tray icon, under a random name.
$icons = 'HKCU:\Control Panel\NotifyIconSettings'
if (Test-Path $icons) {
    foreach ($icon in Get-ChildItem $icons) {
        $program = $icon.GetValue('ExecutablePath')
        if ($program) { $registry["tray icon | $program"] = 'present' }
    }
}

$firewall = @{}
$rules = 'HKLM:\SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules'
$key = Get-Item $rules
foreach ($name in $key.GetValueNames()) {
    $rule = [string]$key.GetValue($name)
    if ($rule -match 'wtfsonos') { $firewall[$rule] = 'present' }
}

# The part of each output's name that a user, and WTFSONOS, can change.
$outputs = @{}
$render = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Render'
foreach ($device in Get-ChildItem $render) {
    $properties = Get-Item "$($device.PSPath)\Properties" -ErrorAction SilentlyContinue
    if ($properties) {
        $outputs[$device.PSChildName] = [string]$properties.GetValue('{a45c254e-df1c-4efd-8020-67d146a850e0},2')
    }
}

Add-Type -TypeDefinition @'
using System;
using System.Collections;
using System.Runtime.InteropServices;
using Microsoft.Win32;

// reg.exe can search too, but takes a minute for one user's registry.
public static class Search {
    public static void Under(RegistryKey key, string name, Hashtable found) {
        // Windows fails to list or read a few of its own keys. Nothing of ours is in those.
        foreach (string value in Try(key.GetValueNames)) {
            string text = Text(key, value);
            if (Names(value, name) || Names(text, name)) found["search | " + key.Name + " | " + value] = text;
        }
        foreach (string child in Try(key.GetSubKeyNames)) {
            try {
                using (RegistryKey below = key.OpenSubKey(child)) {
                    if (below == null) continue;
                    if (Names(child, name)) found["search | " + below.Name] = "key";
                    Under(below, name, found);
                }
            } catch (System.Security.SecurityException) {
            } catch (System.IO.IOException) {
            }
        }
    }

    static string[] Try(Func<string[]> list) {
        try {
            return list();
        } catch (System.IO.IOException) {
            return new string[0];
        } catch (UnauthorizedAccessException) {
            return new string[0];
        }
    }

    static string Text(RegistryKey key, string value) {
        try {
            object data = key.GetValue(value, null, RegistryValueOptions.DoNotExpandEnvironmentNames);
            string[] lines = data as string[];
            return lines != null ? string.Join(",", lines) : Convert.ToString(data);
        } catch (System.IO.IOException) {
            return "unreadable";
        }
    }

    static bool Names(string text, string name) {
        return text.IndexOf(name, StringComparison.OrdinalIgnoreCase) >= 0;
    }
}

[ComImport, Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IOutput {
    int Activate();
    int OpenPropertyStore();
    int GetId([MarshalAs(UnmanagedType.LPWStr)] out string id);
}

[ComImport, Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IOutputs {
    int EnumAudioEndpoints();
    [PreserveSig] int GetDefaultAudioEndpoint(int flow, int role, out IOutput output);
}

[ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")]
public class OutputsClass {}

public static class DefaultOutput {
    public static string Id(int role) {
        IOutput output;
        if (((IOutputs)new OutputsClass()).GetDefaultAudioEndpoint(0, role, out output) != 0) return "none";
        string id;
        output.GetId(out id);
        return id;
    }
}
'@
$defaults = @{}
foreach ($role in @{ console = 0; multimedia = 1; communications = 2 }.GetEnumerator()) {
    $defaults[$role.Key] = [DefaultOutput]::Id($role.Value)
}

# Anything else in this user's registry that names the app.
[Search]::Under([Microsoft.Win32.Registry]::CurrentUser, $SearchFor, $registry)

@{
    folders  = @{
        desktop       = [Environment]::GetFolderPath('Desktop')
        publicDesktop = [Environment]::GetFolderPath('CommonDesktopDirectory')
        startMenu     = [Environment]::GetFolderPath('Programs')
    }
    sections = @{ registry = $registry; firewall = $firewall; outputs = $outputs; defaultOutput = $defaults }
} | ConvertTo-Json -Depth 5 -Compress
