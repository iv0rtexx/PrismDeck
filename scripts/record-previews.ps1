# Reusable studio preview generator for PrismDeck (v1.4.0-beta.2+)
# Captures 100% real-app footage against a vibrant refraction studio backdrop:
#   - docs/preview-demo.gif   (~9.5s infinite loop, Median-Cut 256-color + LZW, < 9 MB)
#   - docs/preview-bottom.png (Bottom Acrylic dock + Zero-Idle Glass Tiles)
#   - docs/preview-menu.png   (Organized Dark Theme Settings — Obsidian Glass)
#   - docs/preview-light.png  (Organized Light Theme Settings — Alabaster Light)
#   - docs/preview-arabic.png (Arabic / RTL Settings — العربية)
#   - docs/preview-side.png   (Vertical Left Edge Morph + Organized Settings)
# Preserves games.json byte-for-byte via backup/restore.

param(
    [string]$ExePath = "f:\BitLab\PrismDeck-v1.4.0-beta.2-rc\PrismDeck.exe",
    [string]$GamesJson = "f:\BitLab\PrismDeck-v1.4.0-beta.2-rc\games.json",
    [string]$LogoPath = "f:\BitLab\game-island\assets\prismdeck-logo.png",
    [string]$OutDir = "f:\BitLab\game-island\docs"
)

$ErrorActionPreference = "Stop"
if (-not (Test-Path $ExePath)) { throw "Missing EXE: $ExePath" }
if (-not (Test-Path $GamesJson)) { throw "Missing games.json: $GamesJson" }
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

$workDir = Split-Path -Parent $ExePath
$backupPath = Join-Path $env:TEMP "prismdeck_preview_games_backup_v142.json"
Copy-Item $GamesJson $backupPath -Force
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)

Get-Process PrismDeck -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 350

function Set-JsonProp($obj, [string]$name, $val) {
    if ($null -eq $obj.PSObject.Properties[$name]) {
        $obj | Add-Member -NotePropertyName $name -NotePropertyValue $val -Force
    } else {
        $obj.$name = $val
    }
}

try {
    Add-Type -ReferencedAssemblies System.Windows.Forms, System.Drawing -TypeDefinition @"
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.Drawing.Text;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;

public static class PdStudioV142 {
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint dwFlags, int dx, int dy, int dwData, UIntPtr dwExtraInfo);
    [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [StructLayout(LayoutKind.Sequential)] public struct R { public int L, T, Ri, B; }

    public static void LeftClick(int x, int y) {
        SetCursorPos(x, y); Application.DoEvents(); Thread.Sleep(55);
        mouse_event(0x0002, 0, 0, 0, UIntPtr.Zero); Thread.Sleep(40);
        mouse_event(0x0004, 0, 0, 0, UIntPtr.Zero);
    }
    public static void RightClick(int x, int y) {
        SetCursorPos(x, y); Application.DoEvents(); Thread.Sleep(60);
        mouse_event(0x0008, 0, 0, 0, UIntPtr.Zero); Thread.Sleep(45);
        mouse_event(0x0010, 0, 0, 0, UIntPtr.Zero);
    }
    public static void Wheel(int x, int y, int delta) {
        SetCursorPos(x, y); Application.DoEvents(); Thread.Sleep(45);
        mouse_event(0x0800, 0, 0, delta, UIntPtr.Zero);
    }
    public static void PressEsc() {
        keybd_event(0x1B, 0, 0, UIntPtr.Zero); Thread.Sleep(35);
        keybd_event(0x1B, 0, 2, UIntPtr.Zero);
    }

    static GraphicsPath RoundedRect(RectangleF r, float rad) {
        var p = new GraphicsPath();
        float d = rad * 2f;
        p.AddArc(r.X, r.Y, d, d, 180, 90);
        p.AddArc(r.Right - d, r.Y, d, d, 270, 90);
        p.AddArc(r.Right - d, r.Bottom - d, d, d, 0, 90);
        p.AddArc(r.X, r.Bottom - d, d, d, 90, 90);
        p.CloseFigure();
        return p;
    }

    public static Form CreateBackdrop(string logoPath, int badgeX, int badgeY) {
        var f = new Form();
        f.FormBorderStyle = FormBorderStyle.None;
        f.StartPosition = FormStartPosition.Manual;
        f.Bounds = new Rectangle(0, 0, 1920, 1080);
        f.ShowInTaskbar = false;
        f.BackColor = Color.FromArgb(6, 9, 18);

        var bmp = new Bitmap(1920, 1080, PixelFormat.Format32bppArgb);
        using (var g = Graphics.FromImage(bmp)) {
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.InterpolationMode = InterpolationMode.HighQualityBicubic;
            g.TextRenderingHint = TextRenderingHint.AntiAliasGridFit;

            using (var bg = new LinearGradientBrush(new Rectangle(0, 0, 1920, 1080),
                Color.FromArgb(7, 11, 26), Color.FromArgb(20, 10, 36), 30f)) {
                g.FillRectangle(bg, 0, 0, 1920, 1080);
            }

            Action<float, float, float, float, Color, int> orb = (cx, cy, rx, ry, col, a) => {
                using (var path = new GraphicsPath()) {
                    path.AddEllipse(cx - rx, cy - ry, rx * 2, ry * 2);
                    using (var pgb = new PathGradientBrush(path)) {
                        pgb.CenterColor = Color.FromArgb(a, col);
                        pgb.SurroundColors = new Color[] { Color.FromArgb(0, col) };
                        g.FillPath(pgb, path);
                    }
                }
            };
            // Rich colorful aurora orbs behind bottom & left docks for vivid SDF refraction
            orb(620, 900, 460, 290, Color.FromArgb(6, 182, 212), 235);
            orb(980, 920, 450, 280, Color.FromArgb(124, 58, 237), 220);
            orb(1320, 880, 440, 290, Color.FromArgb(244, 63, 94), 210);
            orb(860, 560, 540, 320, Color.FromArgb(56, 189, 248), 95);
            orb(1220, 540, 420, 280, Color.FromArgb(168, 85, 247), 95);
            orb(600, 1015, 310, 160, Color.FromArgb(245, 158, 11), 145);
            orb(90, 470, 270, 360, Color.FromArgb(139, 92, 246), 205);
            orb(120, 750, 250, 260, Color.FromArgb(6, 182, 212), 190);

            // Crisp diagonal refraction lines
            for (int i = -6; i < 16; i++) {
                using (var pen = new Pen(Color.FromArgb(i % 3 == 0 ? 44 : 16, 210, 230, 255), i % 3 == 0 ? 2.0f : 1f)) {
                    int x0 = i * 112 + 140;
                    g.DrawLine(pen, x0, 1080, x0 + 480, 260);
                }
            }

            Action<float, float, float, float, Color, int> softPill = (x, y, w, h, col, a) => {
                using (var p = RoundedRect(new RectangleF(x, y, w, h), Math.Min(w, h) * 0.45f))
                using (var br = new LinearGradientBrush(new RectangleF(x, y, w, h),
                    Color.FromArgb(a, col), Color.FromArgb(a / 3, col), 90f)) {
                    g.FillPath(br, p);
                }
            };
            softPill(620, 880, 56, 165, Color.FromArgb(56, 189, 248), 132);
            softPill(870, 890, 48, 155, Color.FromArgb(250, 204, 21), 116);
            softPill(1100, 875, 58, 175, Color.FromArgb(244, 114, 182), 125);
            softPill(1225, 890, 46, 150, Color.FromArgb(52, 211, 153), 112);

            // Subtle ribbons behind left vertical dock
            softPill(18, 390, 120, 46, Color.FromArgb(56, 189, 248), 125);
            softPill(18, 520, 120, 46, Color.FromArgb(244, 114, 182), 120);
            softPill(18, 650, 120, 46, Color.FromArgb(250, 204, 21), 110);

            // Vignette
            using (var path = new GraphicsPath()) {
                path.AddEllipse(220, 120, 1480, 1160);
                using (var pgb = new PathGradientBrush(path)) {
                    pgb.CenterColor = Color.FromArgb(0, 4, 6, 14);
                    pgb.SurroundColors = new Color[] { Color.FromArgb(180, 4, 6, 14) };
                    g.FillRectangle(pgb, 0, 0, 1920, 1080);
                }
            }

            if (File.Exists(logoPath)) {
                using (var logo = Image.FromFile(logoPath)) {
                    g.DrawImage(logo, badgeX, badgeY, 28, 28);
                }
            }
            using (var tf = new Font("Segoe UI", 13.0f, FontStyle.Bold))
            using (var sf = new Font("Segoe UI", 9.0f, FontStyle.Regular))
            using (var wb = new SolidBrush(Color.FromArgb(232, 244, 248, 255)))
            using (var mb = new SolidBrush(Color.FromArgb(165, 195, 218, 248))) {
                g.DrawString("PRISMDECK  v1.4.0-beta.2", tf, wb, badgeX + 36, badgeY - 1);
                g.DrawString("Rust · GLSL 330 Liquid Glass · 0% Idle CPU/GPU · Offline", sf, mb, badgeX + 37, badgeY + 20);
            }
        }
        f.BackgroundImage = bmp;
        f.Show();
        f.TopMost = true; f.BringToFront(); f.Activate();
        Application.DoEvents();
        Thread.Sleep(200);
        f.TopMost = false;
        Application.DoEvents();
        return f;
    }

    public static Bitmap CaptureRaw(int cx, int cy, int cw, int ch, int curX, int curY, bool showRing, bool clicking, string caption) {
        var b = new Bitmap(cw, ch, PixelFormat.Format32bppArgb);
        using (var g = Graphics.FromImage(b)) {
            g.CopyFromScreen(cx, cy, 0, 0, new Size(cw, ch), CopyPixelOperation.SourceCopy);
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.TextRenderingHint = TextRenderingHint.AntiAliasGridFit;

            if (!string.IsNullOrEmpty(caption)) {
                using (var f = new Font("Segoe UI", 10.5f, FontStyle.Bold)) {
                    var sz = g.MeasureString(caption, f);
                    float px = cw - sz.Width - 24f;
                    float py = 14f;
                    using (var pr = RoundedRect(new RectangleF(px - 10f, py - 3f, sz.Width + 20f, sz.Height + 6f), 10f)) {
                        using (var br = new SolidBrush(Color.FromArgb(190, 12, 18, 34))) g.FillPath(br, pr);
                        using (var pen = new Pen(Color.FromArgb(145, 56, 189, 248), 1.2f)) g.DrawPath(pen, pr);
                    }
                    using (var tb = new SolidBrush(Color.FromArgb(245, 242, 248, 255)))
                        g.DrawString(caption, f, tb, px, py);
                }
            }

            if (showRing) {
                int lx = curX - cx; int ly = curY - cy;
                if (lx >= 0 && ly >= 0 && lx < cw && ly < ch) {
                    float r = clicking ? 7.5f : 10.5f;
                    using (var fill = new SolidBrush(Color.FromArgb(clicking ? 150 : 38, 255, 255, 255)))
                        g.FillEllipse(fill, lx - r, ly - r, r * 2, r * 2);
                    using (var pen = new Pen(Color.FromArgb(clicking ? 255 : 215, 240, 248, 255), clicking ? 2.2f : 1.5f))
                        g.DrawEllipse(pen, lx - r, ly - r, r * 2, r * 2);
                }
            }
        }
        return b;
    }

    struct Pix { public byte R, G, B; }
    struct Box { public int Start, End; }

    static byte[] BuildMedianCutPalette(List<Bitmap> frames, int step) {
        var samples = new List<Pix>(220000);
        int strideFrames = Math.Max(1, frames.Count / 30);
        for (int fi = 0; fi < frames.Count; fi += strideFrames) {
            var bmp = frames[fi];
            var bd = bmp.LockBits(new Rectangle(0, 0, bmp.Width, bmp.Height), ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
            try {
                int stride = bd.Stride; byte[] row = new byte[stride];
                for (int y = 0; y < bmp.Height; y += step) {
                    Marshal.Copy(bd.Scan0 + y * stride, row, 0, stride);
                    for (int x = 0; x < bmp.Width; x += step) {
                        int o = x * 4;
                        samples.Add(new Pix { B = row[o], G = row[o + 1], R = row[o + 2] });
                    }
                }
            } finally { bmp.UnlockBits(bd); }
        }
        var arr = samples.ToArray();
        var boxes = new List<Box> { new Box { Start = 0, End = arr.Length } };
        while (boxes.Count < 256) {
            int splitIdx = -1, bestRange = -1, bestChan = 0;
            for (int i = 0; i < boxes.Count; i++) {
                var bx = boxes[i]; if (bx.End - bx.Start < 2) continue;
                int rMin=255,rMax=0,gMin=255,gMax=0,bMin=255,bMax=0;
                for (int k = bx.Start; k < bx.End; k++) {
                    var p = arr[k];
                    if (p.R < rMin) rMin = p.R; if (p.R > rMax) rMax = p.R;
                    if (p.G < gMin) gMin = p.G; if (p.G > gMax) gMax = p.G;
                    if (p.B < bMin) bMin = p.B; if (p.B > bMax) bMax = p.B;
                }
                int rr = rMax - rMin, gr = gMax - gMin, br = bMax - bMin;
                int mx = Math.Max(rr, Math.Max(gr, br));
                if (mx > bestRange) { bestRange = mx; splitIdx = i; bestChan = (mx == rr) ? 0 : (mx == gr ? 1 : 2); }
            }
            if (splitIdx < 0 || bestRange == 0) break;
            var t = boxes[splitIdx];
            Array.Sort(arr, t.Start, t.End - t.Start, Comparer<Pix>.Create((a, b) =>
                bestChan == 0 ? a.R.CompareTo(b.R) : bestChan == 1 ? a.G.CompareTo(b.G) : a.B.CompareTo(b.B)));
            int mid = (t.Start + t.End) / 2;
            boxes[splitIdx] = new Box { Start = t.Start, End = mid };
            boxes.Add(new Box { Start = mid, End = t.End });
        }
        byte[] pal = new byte[256 * 3];
        for (int i = 0; i < boxes.Count && i < 256; i++) {
            var bx = boxes[i]; long sr = 0, sg = 0, sb = 0; int cnt = Math.Max(1, bx.End - bx.Start);
            for (int k = bx.Start; k < bx.End; k++) { sr += arr[k].R; sg += arr[k].G; sb += arr[k].B; }
            pal[i * 3] = (byte)(sr / cnt); pal[i * 3 + 1] = (byte)(sg / cnt); pal[i * 3 + 2] = (byte)(sb / cnt);
        }
        return pal;
    }

    static byte[] BuildRgbLut(byte[] pal) {
        byte[] lut = new byte[32768];
        for (int r5 = 0; r5 < 32; r5++) {
            int r = (r5 << 3) | (r5 >> 2);
            for (int g5 = 0; g5 < 32; g5++) {
                int g = (g5 << 3) | (g5 >> 2);
                for (int b5 = 0; b5 < 32; b5++) {
                    int b = (b5 << 3) | (b5 >> 2);
                    int best = 0, bestD = int.MaxValue;
                    for (int i = 0; i < 256; i++) {
                        int dr = r - pal[i * 3], dg = g - pal[i * 3 + 1], db = b - pal[i * 3 + 2];
                        int d = dr * dr * 3 + dg * dg * 4 + db * db * 2;
                        if (d < bestD) { bestD = d; best = i; if (d == 0) break; }
                    }
                    lut[(r5 << 10) | (g5 << 5) | b5] = (byte)best;
                }
            }
        }
        return lut;
    }

    static readonly int[,] Bayer4 = new int[4,4] {
        { -8,  0, -6,  2 }, {  4, -4,  6, -2 }, { -5,  3, -7,  1 }, {  7, -1,  5, -3 }
    };

    static byte[] QuantizeFrame(Bitmap bmp, byte[] lut) {
        int w = bmp.Width, h = bmp.Height; byte[] idx = new byte[w * h];
        var bd = bmp.LockBits(new Rectangle(0, 0, w, h), ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
        try {
            int stride = bd.Stride; byte[] row = new byte[stride];
            for (int y = 0; y < h; y++) {
                Marshal.Copy(bd.Scan0 + y * stride, row, 0, stride);
                int by = y & 3, ro = y * w;
                for (int x = 0; x < w; x++) {
                    int o = x * 4, d = Bayer4[by, x & 3] >> 1;
                    int r = row[o + 2] + d; if (r < 0) r = 0; else if (r > 255) r = 255;
                    int g = row[o + 1] + d; if (g < 0) g = 0; else if (g > 255) g = 255;
                    int b = row[o]     + d; if (b < 0) b = 0; else if (b > 255) b = 255;
                    idx[ro + x] = lut[((r >> 3) << 10) | ((g >> 3) << 5) | (b >> 3)];
                }
            }
        } finally { bmp.UnlockBits(bd); }
        return idx;
    }

    static void WriteLzw(Stream s, byte[] pixels) {
        s.WriteByte(8);
        var block = new byte[255]; int blockLen = 0, bitBuf = 0, bitCount = 0, codeSize = 9, nextCode = 258, maxCode = 511;
        var dict = new Dictionary<int, int>(4096);
        Action flush = () => { if (blockLen > 0) { s.WriteByte((byte)blockLen); s.Write(block, 0, blockLen); blockLen = 0; } };
        Action<int> emit = (code) => {
            bitBuf |= (code << bitCount); bitCount += codeSize;
            while (bitCount >= 8) { block[blockLen++] = (byte)(bitBuf & 0xFF); bitBuf >>= 8; bitCount -= 8; if (blockLen == 255) flush(); }
        };
        emit(256); int prefix = pixels[0];
        for (int i = 1; i < pixels.Length; i++) {
            int k = pixels[i], key = (prefix << 8) | k, found;
            if (dict.TryGetValue(key, out found)) prefix = found;
            else {
                emit(prefix);
                if (nextCode < 4096) {
                    dict[key] = nextCode++;
                    if (nextCode > maxCode + 1 && codeSize < 12) { codeSize++; maxCode = (1 << codeSize) - 1; }
                } else { emit(256); dict.Clear(); codeSize = 9; nextCode = 258; maxCode = 511; }
                prefix = k;
            }
        }
        emit(prefix); emit(257);
        if (bitCount > 0) { block[blockLen++] = (byte)(bitBuf & 0xFF); if (blockLen == 255) flush(); }
        flush(); s.WriteByte(0);
    }

    public static void SaveCleanGif(List<Bitmap> frames, int delayCs, string outPath) {
        int w = frames[0].Width, h = frames[0].Height;
        byte[] pal = BuildMedianCutPalette(frames, 2);
        byte[] lut = BuildRgbLut(pal);
        using (var fs = new FileStream(outPath, FileMode.Create, FileAccess.Write)) {
            fs.Write(new byte[] { (byte)'G',(byte)'I',(byte)'F',(byte)'8',(byte)'9',(byte)'a' }, 0, 6);
            fs.WriteByte((byte)(w & 0xFF)); fs.WriteByte((byte)(w >> 8));
            fs.WriteByte((byte)(h & 0xFF)); fs.WriteByte((byte)(h >> 8));
            fs.WriteByte(0xF7); fs.WriteByte(0); fs.WriteByte(0);
            fs.Write(pal, 0, 768);
            fs.Write(new byte[] { 0x21,0xFF,0x0B,(byte)'N',(byte)'E',(byte)'T',(byte)'S',(byte)'C',(byte)'A',(byte)'P',(byte)'E',(byte)'2',(byte)'.',(byte)'0',0x03,0x01,0x00,0x00,0x00 }, 0, 19);
            for (int i = 0; i < frames.Count; i++) {
                var idx = QuantizeFrame(frames[i], lut);
                int d = (i == frames.Count - 1) ? delayCs + 10 : delayCs;
                fs.Write(new byte[] { 0x21,0xF9,0x04,0x04,(byte)(d & 0xFF),(byte)(d >> 8),0x00,0x00 }, 0, 8);
                fs.WriteByte(0x2C); fs.WriteByte(0); fs.WriteByte(0); fs.WriteByte(0); fs.WriteByte(0);
                fs.WriteByte((byte)(w & 0xFF)); fs.WriteByte((byte)(w >> 8));
                fs.WriteByte((byte)(h & 0xFF)); fs.WriteByte((byte)(h >> 8));
                fs.WriteByte(0);
                WriteLzw(fs, idx);
            }
            fs.WriteByte(0x3B);
        }
    }
}
"@

    [PdStudioV142]::SetProcessDPIAware() | Out-Null

    $cw = 836; $ch = 570
    $cropX = 574; $cropY = 455
    $backdrop = [PdStudioV142]::CreateBackdrop($LogoPath, $cropX + 18, $cropY + 14)

    # 1. BOTTOM DOCK (Acrylic + Glass Tiles + Wave Magnify + Organized Settings)
    $cfg = Get-Content $backupPath -Raw | ConvertFrom-Json
    Set-JsonProp $cfg "dock_edge" "Bottom"
    Set-JsonProp $cfg "bottom_anchor" @{ center_x = 960; bottom_y = 1020 }
    Set-JsonProp $cfg "auto_hide_edge" $false
    Set-JsonProp $cfg "native_dwm_backdrop" $true
    Set-JsonProp $cfg "auto_game_mode" $true
    Set-JsonProp $cfg "glass_theme" "Adaptive"
    Set-JsonProp $cfg "glass_tint" 0.28
    Set-JsonProp $cfg "glass_frost" 0.78
    Set-JsonProp $cfg "show_in_streams" $true
    Set-JsonProp $cfg "language" "En"
    Set-JsonProp $cfg "tiles" ([PSCustomObject]@{
        show_clock = $true; show_cpu = $true; show_ram = $true; show_gpu = $false; show_net = $false
    })
    Set-JsonProp $cfg "appearance" ([PSCustomObject]@{
        scroll_anim = "WaveMagnify"; glass_tint_hex = ""; accent_hex = ""; label_color_hex = ""
    })
    [System.IO.File]::WriteAllText($GamesJson, ($cfg | ConvertTo-Json -Depth 12), $utf8NoBom)

    $proc = Start-Process -FilePath $ExePath -WorkingDirectory $workDir -PassThru
    Start-Sleep -Milliseconds 2200
    if ($proc.HasExited) { throw "PrismDeck exited early" }

    # Pin studio backdrop cleanly behind topmost PrismDeck
    $backdrop.TopMost = $true; [System.Windows.Forms.Application]::DoEvents()
    $backdrop.TopMost = $false; [System.Windows.Forms.Application]::DoEvents()
    Start-Sleep -Milliseconds 300

    $wr = New-Object PdStudioV142+R
    [PdStudioV142]::GetWindowRect($proc.MainWindowHandle, [ref]$wr) | Out-Null
    $cx = [int](($wr.L + $wr.Ri) / 2)
    $pillY = $wr.B - 50
    $divX = $cx + 152
    $cropX = $cx - 386
    $cropY = $wr.B - 565
    Write-Host "LIVE_RECT=$($wr.L),$($wr.T),$($wr.Ri),$($wr.B) CX=$cx PILLY=$pillY CROP=$cropX,$cropY"

    # Save crisp static preview-bottom.png (Bottom Acrylic dock + Clock/CPU/RAM Glass Tiles)
    [PdStudioV142]::SetCursorPos($cx - 260, $wr.B - 280) | Out-Null
    Start-Sleep -Milliseconds 250
    $botPng = [PdStudioV142]::CaptureRaw($cx - 390, $wr.B - 215, 780, 215, 0, 0, $false, $false, "")
    $botPng.Save((Join-Path $OutDir "preview-bottom.png"), [System.Drawing.Imaging.ImageFormat]::Png)
    $botPng.Dispose()

    # Choreographed ~9.5s showcase GIF (780x570 -> 702x513)
    $rawFrames = New-Object System.Collections.Generic.List[System.Drawing.Bitmap]
    function Grab([int]$x, [int]$y, [bool]$ring, [bool]$clk, [string]$cap) {
        $rawFrames.Add([PdStudioV142]::CaptureRaw($cropX, $cropY, $cw, $ch, $x, $y, $ring, $clk, $cap))
    }
    function Glide([int]$x0, [int]$y0, [int]$x1, [int]$y1, [int]$steps, [int]$ms, [string]$cap) {
        for ($s = 1; $s -le $steps; $s++) {
            $t = $s / [double]$steps; $e = $t * $t * (3.0 - 2.0 * $t)
            $x = [int][Math]::Round($x0 + ($x1 - $x0) * $e)
            $y = [int][Math]::Round($y0 + ($y1 - $y0) * $e)
            [PdStudioV142]::SetCursorPos($x, $y) | Out-Null
            [System.Windows.Forms.Application]::DoEvents()
            Start-Sleep -Milliseconds $ms
            Grab $x $y $true $false $cap
        }
    }

    # Act 1: Glass Tiles + Wave Magnify hover sweep
    for ($i = 0; $i -lt 5; $i++) { Start-Sleep -Milliseconds 42; Grab ($cx - 260) ($wr.B - 280) $false $false "ACRYLIC GLASS + ZERO-IDLE TILES" }
    Glide ($cx - 260) ($wr.B - 280) ($cx - 210) $pillY 5 30 "WAVE MAGNIFY MOTION"
    Glide ($cx - 210) $pillY ($cx + 80) $pillY 11 34 "WAVE MAGNIFY MOTION"
    Glide ($cx + 80) $pillY $divX $pillY 5 30 "ORGANIZED SETTINGS"

    # Act 2: Right-click empty divider -> open brand-new organized Settings
    [PdStudioV142]::RightClick($divX, $pillY)
    Grab $divX $pillY $true $true "ORGANIZED SETTINGS"
    for ($i = 0; $i -lt 8; $i++) { Start-Sleep -Milliseconds 45; Grab $divX $pillY $false $false "ORGANIZED SETTINGS" }

    # Capture crisp static docs/preview-menu.png (Dark Obsidian/Adaptive organized Settings, cursor parked cleanly)
    [PdStudioV142]::SetCursorPos($cx - 320, $wr.B - 300) | Out-Null
    Start-Sleep -Milliseconds 220
    $menuPng = [PdStudioV142]::CaptureRaw($cropX, $cropY, $cw, $ch, 0, 0, $false, $false, "")
    $menuPng.Save((Join-Path $OutDir "preview-menu.png"), [System.Drawing.Imaging.ImageFormat]::Png)
    $menuPng.Dispose()

    # Exact Curated Theme button centers inside Settings (anchored around cx + 145)
    # Row 1: Obsidian Glass (cx+138, r.B-362) | Alabaster Light (cx+295, r.B-362)
    # Row 2: Cyber Dusk     (cx+138, r.B-334) | Nordic Slate    (cx+295, r.B-334)
    $tObsX = $cx + 138; $tObsY = $wr.B - 362
    $tAlaX = $cx + 295; $tAlaY = $wr.B - 362
    $tCybX = $cx + 138; $tCybY = $wr.B - 334

    # Act 3: Instant Curated Themes (Cyber Dusk -> Alabaster Light -> Obsidian Glass)
    Glide $divX $pillY $tCybX $tCybY 6 30 "CURATED THEMES"
    [PdStudioV142]::LeftClick($tCybX, $tCybY)
    Start-Sleep -Milliseconds 90
    Grab $tCybX $tCybY $true $true "CYBER DUSK THEME"
    for ($h = 0; $h -lt 8; $h++) { Start-Sleep -Milliseconds 42; Grab $tCybX $tCybY $false $false "CYBER DUSK THEME" }

    Glide $tCybX $tCybY $tAlaX $tAlaY 6 30 "DARK <-> LIGHT GLASS"
    [PdStudioV142]::LeftClick($tAlaX, $tAlaY)
    Start-Sleep -Milliseconds 120
    Grab $tAlaX $tAlaY $true $true "ALABASTER LIGHT THEME"
    for ($h = 0; $h -lt 9; $h++) { Start-Sleep -Milliseconds 44; Grab $tAlaX $tAlaY $false $false "ALABASTER LIGHT THEME" }

    # Capture crisp static docs/preview-light.png while Alabaster Light is active!
    [PdStudioV142]::SetCursorPos($cx - 320, $wr.B - 300) | Out-Null
    Start-Sleep -Milliseconds 180
    $lightPng = [PdStudioV142]::CaptureRaw($cropX, $cropY, $cw, $ch, 0, 0, $false, $false, "")
    $lightPng.Save((Join-Path $OutDir "preview-light.png"), [System.Drawing.Imaging.ImageFormat]::Png)
    $lightPng.Dispose()

    Glide ($cx - 320) ($wr.B - 300) $tObsX $tObsY 6 28 "OBSIDIAN GLASS THEME"
    [PdStudioV142]::LeftClick($tObsX, $tObsY)
    Start-Sleep -Milliseconds 100
    Grab $tObsX $tObsY $true $true "OBSIDIAN GLASS THEME"
    for ($h = 0; $h -lt 6; $h++) { Start-Sleep -Milliseconds 40; Grab $tObsX $tObsY $false $false "OBSIDIAN GLASS THEME" }

    # Act 4: Sidebar Tour (Display -> scroll to Game Mode & Glass Tiles -> Library)
    $sideX = $cx - 40
    $dispY = $wr.B - 342
    $libY  = $wr.B - 278

    Glide $tObsX $tObsY $sideX $dispY 6 28 "DISPLAY & GAME MODE"
    [PdStudioV142]::LeftClick($sideX, $dispY)
    Start-Sleep -Milliseconds 100
    Grab $sideX $dispY $true $true "DISPLAY & AUTO-HIDE"
    for ($h = 0; $h -lt 7; $h++) { Start-Sleep -Milliseconds 42; Grab $sideX $dispY $false $false "DISPLAY & AUTO-HIDE" }

    # Smooth scroll inside Display to show Auto Game Mode + Glass Tiles
    [PdStudioV142]::Wheel($cx + 210, $wr.B - 280, -340)
    Start-Sleep -Milliseconds 80
    for ($h = 0; $h -lt 4; $h++) { Start-Sleep -Milliseconds 40; Grab ($cx + 210) ($wr.B - 280) $false $false "AUTO GAME MODE + TILES" }
    [PdStudioV142]::Wheel($cx + 210, $wr.B - 280, -340)
    Start-Sleep -Milliseconds 80
    for ($h = 0; $h -lt 6; $h++) { Start-Sleep -Milliseconds 42; Grab ($cx + 210) ($wr.B - 280) $false $false "AUTO GAME MODE + TILES" }

    Glide ($cx + 210) ($wr.B - 280) $sideX $libY 5 28 "GAMES, APPS & PROFILES"
    [PdStudioV142]::LeftClick($sideX, $libY)
    Start-Sleep -Milliseconds 100
    Grab $sideX $libY $true $true "GAMES, APPS & PROFILES"
    for ($h = 0; $h -lt 8; $h++) { Start-Sleep -Milliseconds 44; Grab $sideX $libY $false $false "GAMES, APPS & PROFILES" }

    # Act 5: Close cleanly with Esc -> calm dock outro
    [PdStudioV142]::PressEsc()
    for ($h = 0; $h -lt 7; $h++) { Start-Sleep -Milliseconds 45; Grab ($cx - 260) ($wr.B - 280) $false $false "PRISMDECK v1.4.0-BETA.2" }

    $proc | Stop-Process -Force; Start-Sleep -Milliseconds 250

    # Downscale to 720x491 & encode clean Median-Cut GIF
    $encFrames = New-Object System.Collections.Generic.List[System.Drawing.Bitmap]
    foreach ($rf in $rawFrames) {
        $sb = New-Object System.Drawing.Bitmap(720, 491, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
        $gg = [System.Drawing.Graphics]::FromImage($sb)
        $gg.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
        $gg.DrawImage($rf, 0, 0, 720, 491); $gg.Dispose()
        $encFrames.Add($sb); $rf.Dispose()
    }
    $gifPath = Join-Path $OutDir "preview-demo.gif"
    [PdStudioV142]::SaveCleanGif($encFrames, 8, $gifPath)
    foreach ($b in $encFrames) { $b.Dispose() }
    Write-Host "GIF saved: $gifPath ($((Get-Item $gifPath).Length) bytes, $($rawFrames.Count) frames)"

    # 2. ARABIC / RTL SETTINGS -> docs/preview-arabic.png
    Set-JsonProp $cfg "language" "Ar"
    Set-JsonProp $cfg "glass_theme" "Adaptive"
    Set-JsonProp $cfg "appearance" ([PSCustomObject]@{ scroll_anim = "WaveMagnify"; glass_tint_hex = ""; accent_hex = ""; label_color_hex = "" })
    [System.IO.File]::WriteAllText($GamesJson, ($cfg | ConvertTo-Json -Depth 12), $utf8NoBom)
    $proc = Start-Process -FilePath $ExePath -WorkingDirectory $workDir -PassThru
    Start-Sleep -Milliseconds 1800
    [PdStudioV142]::RightClick($divX, $pillY)
    Start-Sleep -Milliseconds 500
    [PdStudioV142]::SetCursorPos($cx - 320, $wr.B - 300) | Out-Null
    Start-Sleep -Milliseconds 150
    $arPng = [PdStudioV142]::CaptureRaw($cropX, $cropY, $cw, $ch, 0, 0, $false, $false, "")
    $arPng.Save((Join-Path $OutDir "preview-arabic.png"), [System.Drawing.Imaging.ImageFormat]::Png)
    $arPng.Dispose()
    $proc | Stop-Process -Force; Start-Sleep -Milliseconds 250

    # 3. LEFT VERTICAL COLUMN + ORGANIZED SETTINGS -> docs/preview-side.png
    Set-JsonProp $cfg "language" "En"
    Set-JsonProp $cfg "dock_edge" "Left"
    Set-JsonProp $cfg "bottom_anchor" @{ center_x = 14; bottom_y = 540 }
    Set-JsonProp $cfg "glass_theme" "Violet"
    Set-JsonProp $cfg "glass_tint" 0.36
    Set-JsonProp $cfg "glass_frost" 0.82
    [System.IO.File]::WriteAllText($GamesJson, ($cfg | ConvertTo-Json -Depth 12), $utf8NoBom)
    $proc = Start-Process -FilePath $ExePath -WorkingDirectory $workDir -PassThru
    Start-Sleep -Milliseconds 1900
    $wrSide = New-Object PdStudioV142+R
    [PdStudioV142]::GetWindowRect($proc.MainWindowHandle, [ref]$wrSide) | Out-Null
    $sideClickY = [int](($wrSide.T + $wrSide.B) / 2) + 150
    [PdStudioV142]::RightClick($wrSide.L + 50, $sideClickY)
    Start-Sleep -Milliseconds 550
    [PdStudioV142]::SetCursorPos(960, 200) | Out-Null
    Start-Sleep -Milliseconds 180
    $sidePng = [PdStudioV142]::CaptureRaw(0, 210, 420, 620, 0, 0, $false, $false, "")
    $sidePng.Save((Join-Path $OutDir "preview-side.png"), [System.Drawing.Imaging.ImageFormat]::Png)
    $sidePng.Dispose()
    $proc | Stop-Process -Force; Start-Sleep -Milliseconds 250

    $backdrop.Close(); $backdrop.Dispose()
    Write-Host "ALL 6 V1.4.0-BETA.2 PREVIEW ASSETS GENERATED CLEANLY"
}
finally {
    Get-Process PrismDeck -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep -Milliseconds 300
    Copy-Item $backupPath $GamesJson -Force
    Remove-Item $backupPath -Force -ErrorAction SilentlyContinue
    Start-Process -FilePath $ExePath -WorkingDirectory $workDir
}
