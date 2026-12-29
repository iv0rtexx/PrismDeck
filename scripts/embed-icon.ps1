param(
    [Parameter(Mandatory = $true)][string]$ExePath,
    [Parameter(Mandatory = $true)][string]$IcoPath
)

$ErrorActionPreference = "Stop"

if (-not (Test-Path $ExePath)) { throw "Executable not found: $ExePath" }
if (-not (Test-Path $IcoPath)) { throw "Icon file not found: $IcoPath" }

Add-Type -TypeDefinition @"
using System;
using System.IO;
using System.Runtime.InteropServices;

public static class WinResIcon {
    const ushort RT_ICON = 3;
    const ushort RT_GROUP_ICON = 14;
    const ushort LANG_NEUTRAL = 0;

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern IntPtr BeginUpdateResourceW(string pFileName, bool bDeleteExistingResources);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool UpdateResourceW(IntPtr hUpdate, IntPtr lpType, IntPtr lpName, ushort wLanguage, byte[] lpData, uint cbData);

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool EndUpdateResourceW(IntPtr hUpdate, bool fDiscard);

    public static void Embed(string exePath, string icoPath) {
        byte[] ico = File.ReadAllBytes(icoPath);
        if (ico.Length < 6) throw new Exception("Invalid ICO header");
        ushort reserved = BitConverter.ToUInt16(ico, 0);
        ushort type = BitConverter.ToUInt16(ico, 2);
        ushort count = BitConverter.ToUInt16(ico, 4);
        if (reserved != 0 || type != 1 || count == 0) throw new Exception("Not a valid ICO file");

        IntPtr hUpdate = BeginUpdateResourceW(exePath, false);
        if (hUpdate == IntPtr.Zero) throw new Exception("BeginUpdateResourceW failed: " + Marshal.GetLastWin32Error());

        try {
            // Build RT_GROUP_ICON (6-byte header + 14 bytes per icon entry)
            byte[] grp = new byte[6 + 14 * count];
            Array.Copy(ico, 0, grp, 0, 6);

            for (ushort i = 0; i < count; i++) {
                int srcOff = 6 + 16 * i;
                int dstOff = 6 + 14 * i;
                uint bytesInRes = BitConverter.ToUInt32(ico, srcOff + 8);
                uint imgOffset = BitConverter.ToUInt32(ico, srcOff + 12);

                byte[] imgData = new byte[bytesInRes];
                Array.Copy(ico, imgOffset, imgData, 0, bytesInRes);

                ushort iconId = (ushort)(i + 1);
                if (!UpdateResourceW(hUpdate, (IntPtr)RT_ICON, (IntPtr)iconId, LANG_NEUTRAL, imgData, bytesInRes)) {
                    throw new Exception("UpdateResourceW(RT_ICON) failed: " + Marshal.GetLastWin32Error());
                }

                // Copy first 12 bytes of ICONDIRENTRY into GRPICONDIRENTRY + append 2-byte resource ID
                Array.Copy(ico, srcOff, grp, dstOff, 12);
                grp[dstOff + 12] = (byte)(iconId & 0xFF);
                grp[dstOff + 13] = (byte)((iconId >> 8) & 0xFF);
            }

            if (!UpdateResourceW(hUpdate, (IntPtr)RT_GROUP_ICON, (IntPtr)1, LANG_NEUTRAL, grp, (uint)grp.Length)) {
                throw new Exception("UpdateResourceW(RT_GROUP_ICON) failed: " + Marshal.GetLastWin32Error());
            }

            if (!EndUpdateResourceW(hUpdate, false)) {
                throw new Exception("EndUpdateResourceW failed: " + Marshal.GetLastWin32Error());
            }
        } catch {
            EndUpdateResourceW(hUpdate, true);
            throw;
        }
    }
}
"@

[WinResIcon]::Embed((Resolve-Path $ExePath).Path, (Resolve-Path $IcoPath).Path)
Write-Host "Embedded $IcoPath into $ExePath successfully."
